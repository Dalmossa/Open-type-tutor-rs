//! Unidade de trabalho transacional (F3) — exposta à aplicação somente pelos
//! ports de `application::ports::transaction` (ADR-026: nenhum tipo `rusqlite`
//! cruza a fronteira).
//!
//! Uma `Transaction<'_>` do `rusqlite` mantém o lock do `SharedConnection`
//! durante todo o trabalho e faz rollback automático no `Drop` se `commit`
//! não for chamado. O mutex serializa as transações intra-processo; nem todo
//! repositório participa ainda, apenas os necessários aos casos de uso de
//! autenticação/senha agrupados em `AuthTransactionalRepositories` (D1).

use application::error::UseCaseError;
use application::ports::transaction::{
    AuthTransactionalRepositories, PasswordResetTokenRepositoryTx, RefreshTokenRepositoryTx,
    TransactionManager, UserRepositoryTx,
};
use domain::entities::RefreshToken;
use domain::errors::RepoError;
use domain::value_objects::SessionId;

use crate::repositories::{
    SharedConnection, lock_conn, password_reset_token::SqlitePasswordResetTokenRepository,
    refresh_token::SqliteRefreshTokenRepository, user::SqliteUserRepository,
};

/// Gerente de transações sobre a conexão SQLite compartilhada.
#[derive(Clone)]
pub struct SqliteTransactionManager {
    conn: SharedConnection,
}

impl SqliteTransactionManager {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl TransactionManager for SqliteTransactionManager {
    fn run_in_transaction<T, F>(&self, work: F) -> Result<T, UseCaseError>
    where
        F: FnOnce(&AuthTransactionalRepositories) -> Result<T, UseCaseError>,
    {
        // `MutexGuard<Connection>` implementa `DerefMut`, então
        // `guard.transaction()` chama `Connection::transaction(&mut self)`.
        // O guard é mantido vivo até o fim da função, garantindo que a
        // transação (que empresta da conexão) não seja invalidada.
        let mut guard = lock_conn(&self.conn);
        let tx = guard.transaction().map_err(|e| {
            UseCaseError::Storage(RepoError::new(format!("transação: iniciar ({e})")))
        })?;

        let repos = AuthTransactionalRepositories {
            users: &SqliteUserRepositoryTx { tx: &tx } as &dyn UserRepositoryTx,
            refresh_tokens: &SqliteRefreshTokenRepositoryTx { tx: &tx }
                as &dyn RefreshTokenRepositoryTx,
            password_reset_tokens: &SqlitePasswordResetTokenRepositoryTx { tx: &tx }
                as &dyn PasswordResetTokenRepositoryTx,
        };

        let result = work(&repos);
        match result {
            Ok(value) => {
                // Falha no COMMIT é erro: nunca devolver sucesso se o disco
                // não confirmou a transação (o rollback acontece no Drop).
                tx.commit().map_err(|e| {
                    UseCaseError::Storage(RepoError::new(format!("transação: commit ({e})")))
                })?;
                Ok(value)
            }
            Err(error) => {
                let _ = tx.rollback();
                Err(error)
            }
        }
    }
}

/// Implementação transacional de `UserRepositoryTx` — delega os SQL exatos
/// ao repositório SQLite existente, trocando apenas a conexão pela transação.
struct SqliteUserRepositoryTx<'tx> {
    tx: &'tx rusqlite::Connection,
}

impl UserRepositoryTx for SqliteUserRepositoryTx<'_> {
    fn find_by_id(&self, id: &SessionId) -> Result<Option<domain::entities::User>, UseCaseError> {
        SqliteUserRepository::find_by_id_on(self.tx, id).map_err(UseCaseError::Storage)
    }

    fn update_password(&self, user_id: &SessionId, hash: &str) -> Result<(), UseCaseError> {
        SqliteUserRepository::update_password_on(self.tx, user_id, hash)
            .map_err(UseCaseError::Storage)
    }
}

/// Implementação transacional de `RefreshTokenRepositoryTx`.
struct SqliteRefreshTokenRepositoryTx<'tx> {
    tx: &'tx rusqlite::Connection,
}

impl RefreshTokenRepositoryTx for SqliteRefreshTokenRepositoryTx<'_> {
    fn save(&self, token: &RefreshToken) -> Result<(), UseCaseError> {
        SqliteRefreshTokenRepository::save_on(self.tx, token).map_err(UseCaseError::Storage)
    }

    fn revoke_cas(&self, user_id: &str, jti: &str, now_iso: &str) -> Result<bool, UseCaseError> {
        SqliteRefreshTokenRepository::revoke_cas_on(self.tx, user_id, jti, now_iso)
            .map_err(UseCaseError::Storage)
    }

    fn revoke_all_for_user(&self, user_id: &str) -> Result<usize, UseCaseError> {
        SqliteRefreshTokenRepository::revoke_all_for_user_on(self.tx, user_id)
            .map_err(UseCaseError::Storage)
    }
}

/// Implementação transacional de `PasswordResetTokenRepositoryTx`.
struct SqlitePasswordResetTokenRepositoryTx<'tx> {
    tx: &'tx rusqlite::Connection,
}

impl PasswordResetTokenRepositoryTx for SqlitePasswordResetTokenRepositoryTx<'_> {
    fn find_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<domain::entities::PasswordResetToken>, UseCaseError> {
        SqlitePasswordResetTokenRepository::find_by_token_hash_on(self.tx, token_hash)
            .map_err(UseCaseError::Storage)
    }

    fn save(&self, token: &domain::entities::PasswordResetToken) -> Result<(), UseCaseError> {
        SqlitePasswordResetTokenRepository::save_on(self.tx, token).map_err(UseCaseError::Storage)
    }
}

// ---------------------------------------------------------------------------
// Testes de rollback (D1) — SQLite real, foreign_keys ativo.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use application::error::{PortError, UseCaseError};
    use application::ports::transaction::RefreshTokenRepositoryTx;
    use application::ports::{PasswordHasher, TokenService, TransactionalTokenService};
    use chrono::{Duration, Utc};
    use domain::entities::{RefreshToken, UserRole};
    use domain::value_objects::SessionId;
    use domain::wire::to_iso_string;
    use rusqlite::params;
    use std::sync::Arc;

    // -----------------------------------------------------------------------
    // Dobros para os testes de rollback
    // -----------------------------------------------------------------------

    #[allow(dead_code)]
    struct FakeTokenService;

    impl TokenService for FakeTokenService {
        fn sign_access_token(&self, user_id: &str, role: UserRole) -> Result<String, PortError> {
            Ok(format!("access:{user_id}:{role:?}"))
        }
        fn sign_refresh_token(&self, user_id: &str) -> Result<String, PortError> {
            Ok(format!("refresh:{user_id}:fake-jti"))
        }
        fn verify_access_token(
            &self,
            _token: &str,
        ) -> Result<
            application::ports::token::AccessTokenClaims,
            application::ports::token::TokenVerifyError,
        > {
            Err(application::ports::token::TokenVerifyError::Invalid)
        }
        fn verify_refresh_token(
            &self,
            token: &str,
        ) -> Result<
            application::ports::token::RefreshTokenClaims,
            application::ports::token::TokenVerifyError,
        > {
            let rest = token
                .strip_prefix("refresh:")
                .ok_or(application::ports::token::TokenVerifyError::Invalid)?;
            let (user_id, jti) = rest
                .rsplit_once(':')
                .ok_or(application::ports::token::TokenVerifyError::Invalid)?;
            Ok(application::ports::token::RefreshTokenClaims {
                user_id: user_id.to_string(),
                jti: jti.to_string(),
            })
        }
        fn revoke_refresh_token(&self, _jti: &str) -> Result<(), PortError> {
            Ok(())
        }
        fn revoke_all_refresh_tokens_for_user(&self, _user_id: &str) -> Result<usize, PortError> {
            Ok(0)
        }
    }

    #[allow(dead_code)]
    struct FakeTransactionalTokenService;

    impl TransactionalTokenService for FakeTransactionalTokenService {
        fn sign_access_token(&self, user_id: &str, role: UserRole) -> Result<String, PortError> {
            Ok(format!("access:{user_id}:{role:?}"))
        }
        fn sign_refresh_token_in(
            &self,
            user_id: &str,
            _refresh_tokens: &dyn RefreshTokenRepositoryTx,
        ) -> Result<String, PortError> {
            Ok(format!("refresh:{user_id}:new-jti"))
        }
        fn revoke_refresh_cas_in(
            &self,
            _user_id: &str,
            _jti: &str,
            _now_iso: &str,
            _refresh_tokens: &dyn RefreshTokenRepositoryTx,
        ) -> Result<bool, PortError> {
            Ok(true)
        }
    }

    #[allow(dead_code)]
    struct FakePasswordHasher;

    impl PasswordHasher for FakePasswordHasher {
        fn hash(&self, password: &str) -> Result<String, PortError> {
            Ok(format!("hashed:{password}"))
        }
        fn compare(&self, _password: &str, _hash: &str) -> Result<bool, PortError> {
            Ok(true)
        }
    }

    // -----------------------------------------------------------------------
    // Helpers de banco e snapshot
    // -----------------------------------------------------------------------

    fn setup_db_with_foreign_keys() -> (SqliteTransactionManager, std::path::PathBuf) {
        use std::env;
        use std::process;

        let path = env::temp_dir().join(format!(
            "opentype_rollback_{}_{}.sqlite",
            process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", path.display(), suffix));
        }

        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        conn.execute_batch(
            r"
            CREATE TABLE IF NOT EXISTS users (
                id text PRIMARY KEY NOT NULL,
                name text NOT NULL,
                email text NOT NULL,
                passwordHash text NOT NULL,
                createdAt text NOT NULL,
                role text NOT NULL DEFAULT 'user'
            );
            CREATE TABLE IF NOT EXISTS refresh_tokens (
                id text PRIMARY KEY NOT NULL,
                userId text NOT NULL REFERENCES users(id) DEFERRABLE INITIALLY DEFERRED,
                jti text NOT NULL,
                expiresAt text NOT NULL,
                revoked integer NOT NULL DEFAULT 0,
                createdAt text NOT NULL,
                CONSTRAINT UQ_refresh_tokens_user_jti UNIQUE (userId, jti)
            );
            CREATE TABLE IF NOT EXISTS password_reset_tokens (
                id text PRIMARY KEY NOT NULL,
                userId text NOT NULL,
                tokenHash text NOT NULL,
                expiresAt text NOT NULL,
                usedAt text,
                createdAt text NOT NULL
            );
        ",
        )
        .unwrap();

        // Insere usuário de teste
        conn.execute(
            "INSERT INTO users (id, name, email, passwordHash, createdAt, role)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                "550e8400-e29b-41d4-a716-446655440000",
                "Usuário Teste",
                "teste@exemplo.com",
                "hashed:senha-antiga",
                to_iso_string(Utc::now()),
                "user",
            ],
        )
        .unwrap();
        drop(conn);

        let conn_for_tm = rusqlite::Connection::open(&path).unwrap();
        let tm = SqliteTransactionManager::new(Arc::new(std::sync::Mutex::new(conn_for_tm)));
        (tm, path)
    }

    fn snapshot_users(path: &std::path::Path) -> Vec<(String, String, String)> {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let rows = {
            let mut stmt = conn
                .prepare("SELECT id, email, passwordHash FROM users ORDER BY id")
                .unwrap();
            stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0).unwrap(),
                    row.get::<_, String>(1).unwrap(),
                    row.get::<_, String>(2).unwrap(),
                ))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
        };
        drop(conn);
        rows
    }

    fn snapshot_refresh_tokens(path: &std::path::Path) -> Vec<(String, String, i64)> {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let rows = {
            let mut stmt = conn
                .prepare("SELECT jti, userId, revoked FROM refresh_tokens ORDER BY jti")
                .unwrap();
            stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0).unwrap(),
                    row.get::<_, String>(1).unwrap(),
                    row.get::<_, i64>(2).unwrap(),
                ))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
        };
        drop(conn);
        rows
    }

    fn snapshot_password_reset_tokens(
        path: &std::path::Path,
    ) -> Vec<(String, String, Option<String>)> {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let rows = {
            let mut stmt = conn
                .prepare("SELECT tokenHash, userId, usedAt FROM password_reset_tokens ORDER BY tokenHash")
                .unwrap();
            stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0).unwrap(),
                    row.get::<_, String>(1).unwrap(),
                    row.get::<_, Option<String>>(2).unwrap(),
                ))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
        };
        drop(conn);
        rows
    }

    // -----------------------------------------------------------------------
    // D1 — RefreshToken rotation: falha antes do COMMIT
    // -----------------------------------------------------------------------

    #[test]
    fn d1_rollback_refresh_failure_before_commit() {
        let (tm, path) = setup_db_with_foreign_keys();
        let now_iso = to_iso_string(Utc::now());

        // Snapshot pré
        let users_pre = snapshot_users(&path);
        let _rt_pre = snapshot_refresh_tokens(&path);
        let prt_pre = snapshot_password_reset_tokens(&path);

        // Insere um refresh token ativo para ser revogado
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute(
                "INSERT INTO refresh_tokens (id, userId, jti, expiresAt, revoked, createdAt)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    "old-rt-id",
                    "550e8400-e29b-41d4-a716-446655440000",
                    "old-jti",
                    to_iso_string(Utc::now() + Duration::days(30)),
                    0,
                    to_iso_string(Utc::now()),
                ],
            )
            .unwrap();
            drop(conn);
        }

        let result: Result<(), _> = tm.run_in_transaction(move |tx| {
            // CAS revoga o token antigo
            let revoked = tx
                .refresh_tokens
                .revoke_cas("550e8400-e29b-41d4-a716-446655440000", "old-jti", &now_iso)
                .unwrap();
            assert!(revoked);
            // Insere novo refresh token
            tx.refresh_tokens
                .save(
                    &RefreshToken::create(
                        "550e8400-e29b-41d4-a716-446655440000",
                        "new-jti".to_string(),
                        Utc::now() + Duration::days(30),
                        Utc::now(),
                    )
                    .unwrap(),
                )
                .unwrap();
            // Falha antes do commit
            Err(UseCaseError::Storage(RepoError::new(
                "falha forçada antes do commit",
            )))
        });

        assert!(result.is_err());

        // Snapshot pós — deve ser igual ao pré (exceto o RT que foi inserido fora da tx)
        let users_post = snapshot_users(&path);
        let rt_post = snapshot_refresh_tokens(&path);
        let prt_post = snapshot_password_reset_tokens(&path);

        // O refresh token old-jti deve continuar revoked=0 (rollback desfez o CAS)
        let old_rt = rt_post.iter().find(|r| r.0 == "old-jti").unwrap();
        assert_eq!(old_rt.2, 0, "CAS deve ser desfeito por rollback");

        // Não deve haver new-jti (rollback desfez o save)
        assert!(
            !rt_post.iter().any(|r| r.0 == "new-jti"),
            "novo RT não deve persistir após rollback"
        );

        assert_eq!(users_pre, users_post);
        assert_eq!(prt_pre, prt_post);
    }

    // -----------------------------------------------------------------------
    // D1 — RefreshToken rotation: falha na persistência (trigger RAISE(ABORT))
    // -----------------------------------------------------------------------

    #[test]
    fn d1_rollback_refresh_failure_persistence() {
        let (tm, path) = setup_db_with_foreign_keys();
        let now_iso = to_iso_string(Utc::now());

        // Insere refresh token ativo para ser revogado
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute(
                "INSERT INTO refresh_tokens (id, userId, jti, expiresAt, revoked, createdAt)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    "old-rt-id",
                    "550e8400-e29b-41d4-a716-446655440000",
                    "old-jti",
                    to_iso_string(Utc::now() + Duration::days(30)),
                    0,
                    to_iso_string(Utc::now()),
                ],
            )
            .unwrap();
            drop(conn);
        }

        // Cria trigger que falha em qualquer INSERT em refresh_tokens (depois do insert inicial)
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute_batch(
                "CREATE TRIGGER fail_on_persist BEFORE INSERT ON refresh_tokens
                 BEGIN
                     SELECT RAISE(ABORT, 'falha forçada na persistência');
                 END;",
            )
            .unwrap();
            drop(conn);
        }

        let users_pre = snapshot_users(&path);
        let _rt_pre = snapshot_refresh_tokens(&path);
        let prt_pre = snapshot_password_reset_tokens(&path);

        let result: Result<(), _> = tm.run_in_transaction(move |tx| {
            let revoked = tx
                .refresh_tokens
                .revoke_cas("550e8400-e29b-41d4-a716-446655440000", "old-jti", &now_iso)
                .unwrap();
            assert!(revoked);
            // O save deve disparar o trigger RAISE(ABORT)
            tx.refresh_tokens.save(
                &RefreshToken::create(
                    "550e8400-e29b-41d4-a716-446655440000",
                    "new-jti".to_string(),
                    Utc::now() + Duration::days(30),
                    Utc::now(),
                )
                .unwrap(),
            )
        });

        assert!(result.is_err());

        let users_post = snapshot_users(&path);
        let rt_post = snapshot_refresh_tokens(&path);
        let prt_post = snapshot_password_reset_tokens(&path);

        // CAS deve ser desfeito (rollback)
        let old_rt = rt_post.iter().find(|r| r.0 == "old-jti").unwrap();
        assert_eq!(old_rt.2, 0);
        assert_eq!(users_pre, users_post);
        assert_eq!(prt_pre, prt_post);
    }

    // -----------------------------------------------------------------------
    // D1 — RefreshToken rotation: falha no COMMIT (foreign key DEFERRABLE)
    // -----------------------------------------------------------------------

    #[test]
    fn d1_rollback_refresh_failure_commit() {
        let (tm, path) = setup_db_with_foreign_keys();
        let now_iso = to_iso_string(Utc::now());

        // Insere refresh token ativo para ser revogado
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute(
                "INSERT INTO refresh_tokens (id, userId, jti, expiresAt, revoked, createdAt)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    "old-rt-id",
                    "550e8400-e29b-41d4-a716-446655440000",
                    "old-jti",
                    to_iso_string(Utc::now() + Duration::days(30)),
                    0,
                    to_iso_string(Utc::now()),
                ],
            )
            .unwrap();
            drop(conn);
        }

        let users_pre = snapshot_users(&path);
        let _rt_pre = snapshot_refresh_tokens(&path);
        let prt_pre = snapshot_password_reset_tokens(&path);

        // Insere um novo refresh token com userId que NÃO existe em users.
        // A FK é DEFERRABLE INITIALLY DEFERRED, então o INSERT passa, mas o COMMIT falha.
        let result: Result<(), _> = tm.run_in_transaction(move |tx| {
            let revoked = tx
                .refresh_tokens
                .revoke_cas("550e8400-e29b-41d4-a716-446655440000", "old-jti", &now_iso)
                .unwrap();
            assert!(revoked);
            // Insere com userId inexistente ⇒ FK violada no COMMIT
            tx.refresh_tokens.save(
                &RefreshToken::create(
                    "user-inexistente",
                    "new-jti".to_string(),
                    Utc::now() + Duration::days(30),
                    Utc::now(),
                )
                .unwrap(),
            )
        });

        assert!(result.is_err());

        let users_post = snapshot_users(&path);
        let rt_post = snapshot_refresh_tokens(&path);
        let prt_post = snapshot_password_reset_tokens(&path);

        // Rollback desfez o CAS
        let old_rt = rt_post.iter().find(|r| r.0 == "old-jti").unwrap();
        assert_eq!(old_rt.2, 0);
        assert!(
            !rt_post.iter().any(|r| r.0 == "new-jti"),
            "novo RT com FK inválida não deve persistir"
        );
        assert_eq!(users_pre, users_post);
        assert_eq!(prt_pre, prt_post);
    }

    // -----------------------------------------------------------------------
    // D1 — ConfirmPasswordReset: falha antes do COMMIT
    // -----------------------------------------------------------------------

    #[test]
    fn d1_rollback_confirm_reset_failure_before_commit() {
        let (tm, path) = setup_db_with_foreign_keys();
        let now = Utc::now();
        let _now_iso = to_iso_string(now);

        // Insere um password reset token válido
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute(
                "INSERT INTO password_reset_tokens (id, userId, tokenHash, expiresAt, usedAt, createdAt)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    "prt-id",
                    "550e8400-e29b-41d4-a716-446655440000",
                    "hash-token-abc",
                    to_iso_string(now + Duration::hours(1)),
                    None::<String>,
                    to_iso_string(now),
                ],
            )
            .unwrap();
            drop(conn);
        }

        let _users_pre = snapshot_users(&path);
        let rt_pre = snapshot_refresh_tokens(&path);
        let prt_pre = snapshot_password_reset_tokens(&path);

        let result: Result<(), _> = tm.run_in_transaction(move |tx| {
            let token = tx
                .password_reset_tokens
                .find_by_token_hash("hash-token-abc")
                .unwrap()
                .unwrap();
            assert!(!token.is_expired(now));
            assert!(!token.is_used());

            // Atualiza senha do usuário
            tx.users
                .update_password(
                    &SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap(),
                    "hashed:senha-nova",
                )
                .unwrap();

            // Revoga todos os refresh tokens do usuário
            tx.refresh_tokens
                .revoke_all_for_user("550e8400-e29b-41d4-a716-446655440000")
                .unwrap();

            // Marca token como usado
            let used_token = token.mark_as_used(now).unwrap();
            tx.password_reset_tokens.save(&used_token).unwrap();

            // Falha antes do commit
            Err(UseCaseError::Storage(RepoError::new(
                "falha forçada antes do commit",
            )))
        });

        assert!(result.is_err());

        let users_post = snapshot_users(&path);
        let rt_post = snapshot_refresh_tokens(&path);
        let prt_post = snapshot_password_reset_tokens(&path);

        // Senha não deve ter sido alterada
        let user_row = users_post
            .iter()
            .find(|r| r.0 == "550e8400-e29b-41d4-a716-446655440000")
            .unwrap();
        assert_eq!(
            user_row.2, "hashed:senha-antiga",
            "senha não deve mudar após rollback"
        );

        // Refresh tokens não devem ter sido revogados
        let rt_count = rt_post
            .iter()
            .filter(|r| r.1 == "550e8400-e29b-41d4-a716-446655440000")
            .count();
        assert_eq!(
            rt_count,
            rt_pre
                .iter()
                .filter(|r| r.1 == "550e8400-e29b-41d4-a716-446655440000")
                .count()
        );

        // Token de reset não deve estar marcado como usado
        assert_eq!(prt_pre, prt_post);
    }

    // -----------------------------------------------------------------------
    // D1 — ConfirmPasswordReset: falha na persistência (trigger)
    // -----------------------------------------------------------------------

    #[test]
    fn d1_rollback_confirm_reset_failure_persistence() {
        let (tm, path) = setup_db_with_foreign_keys();
        let now = Utc::now();

        // Trigger que falha em UPDATE de users (alteração de senha)
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute_batch(
                "CREATE TRIGGER fail_on_user_update BEFORE UPDATE ON users
                 BEGIN
                     SELECT RAISE(ABORT, 'falha forçada na persistência de users');
                 END;",
            )
            .unwrap();
            drop(conn);
        }

        // Insere password reset token
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute(
                "INSERT INTO password_reset_tokens (id, userId, tokenHash, expiresAt, usedAt, createdAt)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    "prt-id",
                    "550e8400-e29b-41d4-a716-446655440000",
                    "hash-token-abc",
                    to_iso_string(now + Duration::hours(1)),
                    None::<String>,
                    to_iso_string(now),
                ],
            )
            .unwrap();
            drop(conn);
        }

        let users_pre = snapshot_users(&path);
        let rt_pre = snapshot_refresh_tokens(&path);
        let prt_pre = snapshot_password_reset_tokens(&path);

        let result: Result<(), _> = tm.run_in_transaction(move |tx| {
            let _token = tx
                .password_reset_tokens
                .find_by_token_hash("hash-token-abc")
                .unwrap()
                .unwrap();
            // UPDATE de users dispara trigger RAISE(ABORT)
            tx.users.update_password(
                &SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap(),
                "hashed:senha-nova",
            )
        });

        assert!(result.is_err());

        let users_post = snapshot_users(&path);
        let rt_post = snapshot_refresh_tokens(&path);
        let prt_post = snapshot_password_reset_tokens(&path);

        // Rollback: nada deve ter mudado
        assert_eq!(users_pre, users_post);
        assert_eq!(rt_pre, rt_post);
        assert_eq!(prt_pre, prt_post);
    }

    // -----------------------------------------------------------------------
    // D1 — ConfirmPasswordReset: falha no COMMIT (FK)
    // -----------------------------------------------------------------------

    #[test]
    fn d1_rollback_confirm_reset_failure_commit() {
        let (tm, path) = setup_db_with_foreign_keys();
        let now = Utc::now();

        // Insere password reset token
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute(
                "INSERT INTO password_reset_tokens (id, userId, tokenHash, expiresAt, usedAt, createdAt)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    "prt-id",
                    "550e8400-e29b-41d4-a716-446655440000",
                    "hash-token-abc",
                    to_iso_string(now + Duration::hours(1)),
                    None::<String>,
                    to_iso_string(now),
                ],
            )
            .unwrap();
            drop(conn);
        }

        let result: Result<(), _> = tm.run_in_transaction(move |tx| {
            let token = tx
                .password_reset_tokens
                .find_by_token_hash("hash-token-abc")
                .unwrap()
                .unwrap();
            tx.users
                .update_password(
                    &SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap(),
                    "hashed:senha-nova",
                )
                .unwrap();
            tx.refresh_tokens
                .revoke_all_for_user("550e8400-e29b-41d4-a716-446655440000")
                .unwrap();
            let used_token = token.mark_as_used(now).unwrap();
            tx.password_reset_tokens.save(&used_token).unwrap();
            Ok(())
        });

        assert!(result.is_ok()); // Sem FK inválida, o commit deve passar

        // Snapshot pré para o segundo teste (após o primeiro commit bem-sucedido)
        let users_pre = snapshot_users(&path);
        let rt_pre = snapshot_refresh_tokens(&path);
        let prt_pre = snapshot_password_reset_tokens(&path);

        // Agora testa com FK inválida: insere refresh token com userId inexistente dentro da tx.
        let result2: Result<(), _> = tm.run_in_transaction(move |tx| {
            let token = tx
                .password_reset_tokens
                .find_by_token_hash("hash-token-abc")
                .unwrap()
                .unwrap();
            tx.users
                .update_password(
                    &SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap(),
                    "hashed:senha-nova",
                )
                .unwrap();
            tx.refresh_tokens
                .revoke_all_for_user("550e8400-e29b-41d4-a716-446655440000")
                .unwrap();
            let used_token = token.mark_as_used(now).unwrap();
            tx.password_reset_tokens.save(&used_token).unwrap();
            // Tenta salvar um refresh token com userId inexistente (FK DEFERRABLE)
            let _ = tx.refresh_tokens.save(
                &RefreshToken::create(
                    "user-inexistente",
                    "jti-fk-violada".to_string(),
                    Utc::now() + Duration::days(30),
                    Utc::now(),
                )
                .expect("save must not fail"),
            );
            Ok(())
        });

        assert!(result2.is_err(), "commit deve falhar por FK violada");

        let users_post = snapshot_users(&path);
        let rt_post = snapshot_refresh_tokens(&path);
        let prt_post = snapshot_password_reset_tokens(&path);

        // Rollback: nada deve ter mudado em relação ao snapshot pré
        assert_eq!(users_pre, users_post);
        assert_eq!(rt_pre, rt_post);
        assert_eq!(prt_pre, prt_post);
    }

    // -----------------------------------------------------------------------
    // D1 — AdminResetUserPassword: falha antes do COMMIT
    // -----------------------------------------------------------------------

    #[test]
    fn d1_rollback_admin_reset_failure_before_commit() {
        let (tm, path) = setup_db_with_foreign_keys();
        let _now_iso = to_iso_string(Utc::now());

        let users_pre = snapshot_users(&path);
        let _rt_pre = snapshot_refresh_tokens(&path);
        let prt_pre = snapshot_password_reset_tokens(&path);

        let result: Result<(), _> = tm.run_in_transaction(move |tx| {
            let user = tx
                .users
                .find_by_id(&SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap())
                .unwrap()
                .unwrap();
            tx.users
                .update_password(user.id(), "hashed:senha-nova")
                .unwrap();
            tx.refresh_tokens
                .revoke_all_for_user("550e8400-e29b-41d4-a716-446655440000")
                .unwrap();
            Err(UseCaseError::Storage(RepoError::new(
                "falha forçada antes do commit",
            )))
        });

        assert!(result.is_err());

        let users_post = snapshot_users(&path);
        let _rt_post = snapshot_refresh_tokens(&path);
        let prt_post = snapshot_password_reset_tokens(&path);

        let user_row = users_post
            .iter()
            .find(|r| r.0 == "550e8400-e29b-41d4-a716-446655440000")
            .unwrap();
        assert_eq!(user_row.2, "hashed:senha-antiga");
        assert_eq!(users_pre, users_post);
        assert_eq!(prt_pre, prt_post);
    }

    // -----------------------------------------------------------------------
    // D1 — AdminResetUserPassword: falha na persistência (trigger)
    // -----------------------------------------------------------------------

    #[test]
    fn d1_rollback_admin_reset_failure_persistence() {
        let (tm, path) = setup_db_with_foreign_keys();

        // Trigger que falha em UPDATE de users
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute_batch(
                "CREATE TRIGGER fail_on_admin_update BEFORE UPDATE ON users
                 BEGIN
                     SELECT RAISE(ABORT, 'falha forçada na persistência de users');
                 END;",
            )
            .unwrap();
            drop(conn);
        }

        let users_pre = snapshot_users(&path);
        let rt_pre = snapshot_refresh_tokens(&path);
        let prt_pre = snapshot_password_reset_tokens(&path);

        let result: Result<(), _> = tm.run_in_transaction(move |tx| {
            let user = tx
                .users
                .find_by_id(&SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap())
                .unwrap()
                .unwrap();
            tx.users.update_password(user.id(), "hashed:senha-nova")
        });

        assert!(result.is_err());

        let users_post = snapshot_users(&path);
        let rt_post = snapshot_refresh_tokens(&path);
        let prt_post = snapshot_password_reset_tokens(&path);

        assert_eq!(users_pre, users_post);
        assert_eq!(rt_pre, rt_post);
        assert_eq!(prt_pre, prt_post);
    }

    // -----------------------------------------------------------------------
    // D1 — AdminResetUserPassword: falha no COMMIT (FK)
    // -----------------------------------------------------------------------

    #[test]
    fn d1_rollback_admin_reset_failure_commit() {
        let (tm, path) = setup_db_with_foreign_keys();

        let users_pre = snapshot_users(&path);
        let rt_pre = snapshot_refresh_tokens(&path);
        let prt_pre = snapshot_password_reset_tokens(&path);

        let result: Result<(), _> = tm.run_in_transaction(move |tx| {
            let user = tx
                .users
                .find_by_id(&SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap())
                .unwrap()
                .unwrap();
            tx.users
                .update_password(user.id(), "hashed:senha-nova")
                .unwrap();
            tx.refresh_tokens
                .revoke_all_for_user("550e8400-e29b-41d4-a716-446655440000")
                .unwrap();
            // Insere RT com userId inexistente ⇒ FK violada no COMMIT
            let _ = tx.refresh_tokens.save(
                &RefreshToken::create(
                    "user-inexistente",
                    "jti-admin-fk".to_string(),
                    Utc::now() + Duration::days(30),
                    Utc::now(),
                )
                .expect("save must not fail"),
            );
            Ok(())
        });

        assert!(result.is_err());

        let users_post = snapshot_users(&path);
        let rt_post = snapshot_refresh_tokens(&path);
        let prt_post = snapshot_password_reset_tokens(&path);

        assert_eq!(users_pre, users_post);
        assert_eq!(rt_pre, rt_post);
        assert_eq!(prt_pre, prt_post);
    }
}
