//! `SqliteRefreshTokenRepository` — repositório SQLite para refresh tokens
//! (RN16, RNF08; ADR-034). Fonte da verdade: coluna `revoked` da tabela
//! `refresh_tokens` (0 = ativo, 1 = revogado), persistida entre restarts.
//!
//! `expiresAt` é ISO-8601 UTC fixo (`YYYY-MM-DDTHH:mm:ss.sssZ`, gerado por
//! `domain::wire::to_iso_string` a partir do mesmo `DateTime<Utc>` que define
//! `exp` no JWT): comparação lexicográfica no SQLite equivale à comparação
//! cronológica em UTC, sem conversão de fuso ou formato.

use chrono::DateTime;
use domain::entities::RefreshToken;
use domain::errors::RepoError;
use domain::repositories::RefreshTokenRepository;
use domain::wire::to_iso_string;
use rusqlite::{Connection, params};
use uuid::Uuid;

use super::{SharedConnection, bool_to_i64, i64_to_bool, lock_conn};

pub struct SqliteRefreshTokenRepository {
    conn: SharedConnection,
}

impl SqliteRefreshTokenRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }

    fn row_from_db(row: &rusqlite::Row<'_>) -> Result<RefreshToken, rusqlite::Error> {
        let user_id: String = row.get(0)?;
        let jti: String = row.get(1)?;
        let expires_at: String = row.get(2)?;
        let revoked: i64 = row.get(3)?;
        let created_at: String = row.get(4)?;

        let expires_at = DateTime::parse_from_rfc3339(&expires_at)
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    2,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?;
        let created_at = DateTime::parse_from_rfc3339(&created_at)
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    4,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?;

        RefreshToken::rehydrate(user_id, jti, expires_at, i64_to_bool(revoked), created_at).map_err(
            |e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            },
        )
    }

    /// Upsert sobre uma conexão/transação já adquirida (`D1`).
    pub(crate) fn save_on(conn: &Connection, token: &RefreshToken) -> Result<(), RepoError> {
        conn.execute(
            "INSERT INTO refresh_tokens (id, userId, jti, expiresAt, revoked, createdAt)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(userId, jti) DO UPDATE SET
                expiresAt = excluded.expiresAt,
                revoked = excluded.revoked,
                createdAt = excluded.createdAt",
            params![
                Uuid::new_v4().to_string(),
                token.user_id(),
                token.jti(),
                to_iso_string(token.expires_at()),
                bool_to_i64(token.is_revoked()),
                to_iso_string(token.created_at()),
            ],
        )
        .map_err(|e| RepoError::new(format!("refresh_tokens: salvar ({e})")))?;
        Ok(())
    }

    /// CAS atômico (D2): revoga somente se `userId`, `jti`, `revoked = 0` e
    /// `expiresAt > now_iso` casarem na mesma instrução. `Ok(true)` ⇔
    /// `rows_affected == 1`; `Ok(false)` ⇔ `0` (já usado, revogado, expirado
    /// ou ausente); qualquer erro de DB é propagado (fail-closed).
    pub(crate) fn revoke_cas_on(
        conn: &Connection,
        user_id: &str,
        jti: &str,
        now_iso: &str,
    ) -> Result<bool, RepoError> {
        let affected = conn
            .execute(
                "UPDATE refresh_tokens SET revoked = 1
                 WHERE userId = ?1 AND jti = ?2 AND revoked = 0 AND expiresAt > ?3",
                params![user_id, jti, now_iso],
            )
            .map_err(|e| RepoError::new(format!("refresh_tokens: revogar CAS ({e})")))?;
        match affected {
            1 => Ok(true),
            0 => Ok(false),
            other => Err(RepoError::new(format!(
                "refresh_tokens: revogar CAS afetou {other} linhas (esperado 0 ou 1)"
            ))),
        }
    }

    /// Revoga todos os tokens ativos de um usuário sobre uma conexão/transação
    /// já adquirida (`D1`).
    pub(crate) fn revoke_all_for_user_on(
        conn: &Connection,
        user_id: &str,
    ) -> Result<usize, RepoError> {
        let affected = conn
            .execute(
                "UPDATE refresh_tokens SET revoked = 1 WHERE userId = ?1 AND revoked = 0",
                params![user_id],
            )
            .map_err(|e| RepoError::new(format!("refresh_tokens: revogar todos ({e})")))?;
        Ok(affected)
    }
}

impl RefreshTokenRepository for SqliteRefreshTokenRepository {
    fn save(&self, token: &RefreshToken) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        Self::save_on(&conn, token)
    }

    fn find_by_jti(&self, jti: &str) -> Result<Option<RefreshToken>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT userId, jti, expiresAt, revoked, createdAt
                 FROM refresh_tokens WHERE jti = ?1",
            )
            .map_err(|e| RepoError::new(format!("refresh_tokens: preparar consulta ({e})")))?;

        match stmt.query_row(params![jti], Self::row_from_db) {
            Ok(token) => Ok(Some(token)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(RepoError::new(format!("refresh_tokens: ler linha ({e})"))),
        }
    }

    fn revoke(&self, jti: &str) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "UPDATE refresh_tokens SET revoked = 1 WHERE jti = ?1 AND revoked = 0",
            params![jti],
        )
        .map_err(|e| RepoError::new(format!("refresh_tokens: revogar ({e})")))?;
        Ok(())
    }

    fn revoke_all_for_user(&self, user_id: &str) -> Result<usize, RepoError> {
        let conn = lock_conn(&self.conn);
        Self::revoke_all_for_user_on(&conn, user_id)
    }
}

#[cfg(test)]
mod tests {
    use super::super::new_shared_connection;
    use super::*;
    use chrono::{Duration, TimeZone, Utc};
    use domain::entities::RefreshToken;
    use domain::repositories::RefreshTokenRepository;

    fn now() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 27, 12, 0, 0).unwrap()
    }

    fn token(user_id: &str, jti: &str) -> RefreshToken {
        RefreshToken::create(user_id, jti, now() + Duration::days(30), now()).unwrap()
    }

    fn repo() -> SqliteRefreshTokenRepository {
        let conn = rusqlite::Connection::open_in_memory().expect("banco em memória");
        crate::database::migrate(&conn).expect("migrações");
        SqliteRefreshTokenRepository::new(new_shared_connection(conn))
    }

    #[test]
    fn rn16_save_e_find_by_jti_preservam_estado_e_datas() {
        let repo = repo();
        let original = token("user-123", "jti-a");

        repo.save(&original).unwrap();
        let found = repo.find_by_jti("jti-a").unwrap().expect("token salvo");

        assert_eq!(found, original);
        assert!(repo.find_by_jti("jti-inexistente").unwrap().is_none());
    }

    #[test]
    fn rn16_save_mesmo_jti_faz_upsert_sem_duplicar() {
        let repo = repo();
        let original = token("user-123", "jti-a");
        repo.save(&original).unwrap();
        repo.save(&original.revoke()).unwrap();

        let found = repo.find_by_jti("jti-a").unwrap().unwrap();
        assert!(found.is_revoked());
        let count: i64 = lock_conn(&repo.conn)
            .query_row("SELECT COUNT(*) FROM refresh_tokens", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn rn16_revoke_marca_apenas_o_jti_visado() {
        let repo = repo();
        repo.save(&token("user-123", "jti-a")).unwrap();
        repo.save(&token("user-123", "jti-b")).unwrap();

        repo.revoke("jti-a").unwrap();

        assert!(repo.find_by_jti("jti-a").unwrap().unwrap().is_revoked());
        assert!(!repo.find_by_jti("jti-b").unwrap().unwrap().is_revoked());
    }

    #[test]
    fn rn16_revoke_all_for_user_afeta_so_o_usuario_e_devolve_contagem() {
        let repo = repo();
        repo.save(&token("user-123", "jti-a")).unwrap();
        repo.save(&token("user-123", "jti-b")).unwrap();
        repo.save(&token("user-456", "jti-c")).unwrap();

        assert_eq!(repo.revoke_all_for_user("user-123").unwrap(), 2);
        assert_eq!(repo.revoke_all_for_user("user-123").unwrap(), 0);
        assert!(repo.find_by_jti("jti-a").unwrap().unwrap().is_revoked());
        assert!(repo.find_by_jti("jti-b").unwrap().unwrap().is_revoked());
        assert!(!repo.find_by_jti("jti-c").unwrap().unwrap().is_revoked());
    }

    #[test]
    fn rn16_revogacao_persiste_apos_reabrir_o_banco() {
        let path = std::env::temp_dir().join(format!(
            "opentype_refresh_restart_{}_{}.sqlite",
            std::process::id(),
            "rn16"
        ));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", path.display(), suffix));
        }
        let conn = rusqlite::Connection::open(&path).unwrap();
        crate::database::migrate(&conn).unwrap();
        let repo1 = SqliteRefreshTokenRepository::new(new_shared_connection(conn));
        repo1.save(&token("user-123", "jti-a")).unwrap();
        repo1.revoke("jti-a").unwrap();
        drop(repo1);

        // "Restart": nova conexão e novo repositório sobre o mesmo arquivo.
        let conn2 = rusqlite::Connection::open(&path).unwrap();
        let repo2 = SqliteRefreshTokenRepository::new(new_shared_connection(conn2));
        assert!(repo2.find_by_jti("jti-a").unwrap().unwrap().is_revoked());
        drop(repo2);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", path.display(), suffix));
        }
    }

    #[test]
    fn d2_revoke_cas_casa_userid_jti_revoked_e_expiracao() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::database::migrate(&conn).unwrap();
        let now_iso = to_iso_string(now());
        let past_iso = to_iso_string(now() - Duration::minutes(1));

        SqliteRefreshTokenRepository::save_on(&conn, &token("user-123", "jti-valido")).unwrap();
        SqliteRefreshTokenRepository::save_on(&conn, &token("user-123", "jti-expirado")).unwrap();
        SqliteRefreshTokenRepository::save_on(&conn, &token("user-456", "jti-outro")).unwrap();
        conn.execute(
            "UPDATE refresh_tokens SET expiresAt = ?1 WHERE jti = 'jti-expirado'",
            params![past_iso],
        )
        .unwrap();

        assert!(
            SqliteRefreshTokenRepository::revoke_cas_on(&conn, "user-123", "jti-valido", &now_iso)
                .unwrap()
        );
        // Segunda chamada: já revogado ⇒ false.
        assert!(
            !SqliteRefreshTokenRepository::revoke_cas_on(&conn, "user-123", "jti-valido", &now_iso)
                .unwrap()
        );
        // userId errado, expirado, ausente ⇒ false; nenhuma outra linha é tocada.
        assert!(
            !SqliteRefreshTokenRepository::revoke_cas_on(&conn, "user-456", "jti-valido", &now_iso)
                .unwrap()
        );
        assert!(
            !SqliteRefreshTokenRepository::revoke_cas_on(
                &conn,
                "user-123",
                "jti-expirado",
                &now_iso
            )
            .unwrap()
        );
        assert!(
            !SqliteRefreshTokenRepository::revoke_cas_on(
                &conn,
                "user-123",
                "jti-ausente",
                &now_iso
            )
            .unwrap()
        );
        assert!(
            SqliteRefreshTokenRepository::revoke_cas_on(&conn, "user-456", "jti-outro", &now_iso)
                .unwrap()
        );
    }
}
