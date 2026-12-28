//! `SqlitePasswordResetTokenRepository` — port de
//! `TypeOrmPasswordResetTokenRepository.ts`.
//!
//! Particularidades da referência portadas:
//! - **`id` = `tokenHash`** ("usamos o hash como ID para lookup rápido") — o
//!   upsert por `id` é o próprio `ON CONFLICT(tokenHash)`;
//! - **`createdAt` não está no domínio** — o repositório carimba
//!   `Utc::now()` em ISO a cada save (o `toRow` da referência faz o mesmo:
//!   `createdAt` é, na prática, "último save");
//! - **leitura usa `rehydrate`, não `create`** — token expirado no banco é um
//!   fato que o caso de uso reporta como `TOKEN_EXPIRED` (401); com `create`,
//!   a linha expirada estourava erro cru dentro do repositório e virava 500.

use domain::entities::{PasswordResetToken, PasswordResetTokenProps};
use domain::errors::RepoError;
use domain::repositories::PasswordResetTokenRepository;
use domain::value_objects::SessionId;
use rusqlite::{Connection, params};

use super::{SharedConnection, iso_or_null, lock_conn, parse_iso_or_null};

fn from_row(
    user_id: String,
    token_hash: String,
    expires_at: String,
    used_at: Option<String>,
) -> Result<PasswordResetToken, RepoError> {
    PasswordResetToken::rehydrate(PasswordResetTokenProps {
        user_id: SessionId::parse(&user_id).map_err(|e| RepoError::new(e.to_string()))?,
        token_hash,
        expires_at: parse_iso_or_null(Some(expires_at), "password_reset_tokens.expiresAt")?
            .expect("expiresAt NOT NULL no schema"),
        used_at: parse_iso_or_null(used_at, "password_reset_tokens.usedAt")?,
    })
    .map_err(|e| RepoError::new(e.to_string()))
}

pub struct SqlitePasswordResetTokenRepository {
    conn: SharedConnection,
}

impl SqlitePasswordResetTokenRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }

    /// Leitura sobre uma conexão/transação já adquirida (`D1`).
    pub(crate) fn find_by_token_hash_on(
        conn: &Connection,
        token_hash: &str,
    ) -> Result<Option<PasswordResetToken>, RepoError> {
        let mut stmt = conn
            .prepare("SELECT userId, tokenHash, expiresAt, usedAt FROM password_reset_tokens WHERE tokenHash = ?1")
            .map_err(|e| {
                RepoError::new(format!("password_reset_tokens: preparar consulta ({e})"))
            })?;
        let mut rows = stmt
            .query_map(params![token_hash], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })
            .map_err(|e| RepoError::new(format!("password_reset_tokens: consultar ({e})")))?;

        match rows.next() {
            Some(Ok(row)) => from_row(row.0, row.1, row.2, row.3).map(Some),
            Some(Err(e)) => Err(RepoError::new(format!(
                "password_reset_tokens: ler linha ({e})"
            ))),
            None => Ok(None),
        }
    }

    /// Upsert sobre uma conexão/transação já adquirida (`D1`).
    pub(crate) fn save_on(conn: &Connection, token: &PasswordResetToken) -> Result<(), RepoError> {
        conn.execute(
            "INSERT INTO password_reset_tokens (id, userId, tokenHash, expiresAt, usedAt, createdAt)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               userId = excluded.userId,
               tokenHash = excluded.tokenHash,
               expiresAt = excluded.expiresAt,
               usedAt = excluded.usedAt,
               createdAt = excluded.createdAt",
            params![
                token.token_hash(), // id = tokenHash (paridade da referência)
                token.user_id().value(),
                token.token_hash(),
                iso_or_null(Some(token.expires_at()))
                    .expect("expiresAt sempre presente"),
                iso_or_null(token.used_at()),
                iso_or_null(Some(chrono::Utc::now()))
                    .expect("createdAt carimbado no save"),
            ],
        )
        .map_err(|e| {
            RepoError::new(format!("password_reset_tokens: salvar ({e})"))
        })?;
        Ok(())
    }
}

impl PasswordResetTokenRepository for SqlitePasswordResetTokenRepository {
    fn find_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<PasswordResetToken>, RepoError> {
        let conn = lock_conn(&self.conn);
        Self::find_by_token_hash_on(&conn, token_hash)
    }

    fn save(&self, token: &PasswordResetToken) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        Self::save_on(&conn, token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection;
    use chrono::{DateTime, TimeZone, Utc};

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn token(expires_in_minutes: i64) -> PasswordResetToken {
        PasswordResetToken::create(
            PasswordResetTokenProps {
                user_id: SessionId::generate(),
                token_hash: format!("hash-{}", uuid::Uuid::new_v4()),
                expires_at: now() + chrono::Duration::minutes(expires_in_minutes),
                used_at: None,
            },
            now(),
        )
        .unwrap()
    }

    #[test]
    fn rn16_save_e_find_by_token_hash_round_trip() {
        let conn = memory_connection();
        let repo = SqlitePasswordResetTokenRepository::new(conn);
        let token = token(60);

        repo.save(&token).unwrap();
        let found = repo
            .find_by_token_hash(token.token_hash())
            .unwrap()
            .expect("token salvo");
        assert!(found.user_id().equals(token.user_id()));
        assert_eq!(found.token_hash(), token.token_hash());
        assert_eq!(found.expires_at(), token.expires_at());
        assert!(!found.is_used());
    }

    #[test]
    fn rn16_id_e_o_token_hash() {
        // Paridade da referência: "usamos o hash como ID para lookup rápido".
        let conn = memory_connection();
        let repo = SqlitePasswordResetTokenRepository::new(conn);
        let token = token(60);
        repo.save(&token).unwrap();

        let conn = lock_conn(&repo.conn);
        let id: String = conn
            .query_row(
                "SELECT id FROM password_reset_tokens WHERE tokenHash = ?1",
                params![token.token_hash()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(id, token.token_hash());
    }

    #[test]
    fn rn16_save_e_upsert_marca_usado_sem_duplicar() {
        let conn = memory_connection();
        let repo = SqlitePasswordResetTokenRepository::new(conn);
        let token = token(60);
        repo.save(&token).unwrap();

        let used = token
            .mark_as_used(now() + chrono::Duration::minutes(30))
            .unwrap();
        repo.save(&used).unwrap();

        let found = repo
            .find_by_token_hash(token.token_hash())
            .unwrap()
            .unwrap();
        assert!(found.is_used());
        assert_eq!(found.used_at(), Some(now() + chrono::Duration::minutes(30)));

        let conn = lock_conn(&repo.conn);
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM password_reset_tokens WHERE tokenHash = ?1",
                params![token.token_hash()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn rn16_rehydrate_le_token_expirado_sem_lancar() {
        // Token expirado no banco é um fato — o caso de uso decide o erro
        // (TOKEN_EXPIRED, 401); o repositório não pode estourar.
        let conn = memory_connection();
        let repo = SqlitePasswordResetTokenRepository::new(conn);

        let expired = PasswordResetToken::rehydrate(PasswordResetTokenProps {
            user_id: SessionId::generate(),
            token_hash: "hash-expirado".to_string(),
            expires_at: now() - chrono::Duration::minutes(10),
            used_at: None,
        })
        .unwrap();
        repo.save(&expired).unwrap();

        let found = repo
            .find_by_token_hash("hash-expirado")
            .unwrap()
            .expect("encontrado");
        assert!(found.is_expired(now()));
    }
}
