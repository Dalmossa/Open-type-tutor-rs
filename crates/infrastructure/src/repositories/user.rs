//! `SqliteUserRepository` — port de `TypeOrmUserRepository.ts`.
//!
//! `save` é insert-or-update por PK (o `repo.save` do TypeORM);
//! `updatePassword` é UPDATE por id (sem erro quando o usuário não existe —
//! paridade do `repo.update` do TypeORM).

use domain::entities::{User, UserProps};
use domain::errors::RepoError;
use domain::repositories::UserRepository;
use domain::value_objects::{Email, SessionId};
use rusqlite::{Connection, params};

use super::{SharedConnection, lock_conn, parse_iso_or_null, parse_role};

const UPSERT: &str = "INSERT INTO users (id, name, email, passwordHash, createdAt, role)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
     ON CONFLICT(id) DO UPDATE SET
       name = excluded.name,
       email = excluded.email,
       passwordHash = excluded.passwordHash,
       createdAt = excluded.createdAt,
       role = excluded.role";

type UserRow = (String, String, String, String, Option<String>, String);

fn from_row(row: UserRow) -> Result<User, RepoError> {
    let (id, name, email, password_hash, created_at, role) = row;
    let created_at =
        parse_iso_or_null(created_at, "users.createdAt")?.expect("createdAt NOT NULL no schema");
    User::create(
        UserProps {
            id: Some(SessionId::parse(&id).map_err(|e| RepoError::new(e.to_string()))?),
            name,
            email: Email::create(&email).map_err(|e| RepoError::new(e.to_string()))?,
            password_hash,
            created_at: Some(created_at),
            role: Some(parse_role(&role)?),
        },
        created_at,
    )
    .map_err(|e| RepoError::new(e.to_string()))
}

fn query_user(conn: &Connection, where_sql: &str, param: &str) -> Result<Option<User>, RepoError> {
    let sql = format!(
        "SELECT id, name, email, passwordHash, createdAt, role FROM users WHERE {where_sql}"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| RepoError::new(format!("users: preparar consulta ({e})")))?;
    let mut rows = stmt
        .query_map(params![param], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
            ))
        })
        .map_err(|e| RepoError::new(format!("users: consultar ({e})")))?;

    match rows.next() {
        Some(Ok(row)) => from_row(row).map(Some),
        Some(Err(e)) => Err(RepoError::new(format!("users: ler linha ({e})"))),
        None => Ok(None),
    }
}

pub struct SqliteUserRepository {
    conn: SharedConnection,
}

impl SqliteUserRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }

    /// Consulta sobre uma conexão/transação já adquirida (`D1`).
    pub(crate) fn find_by_id_on(
        conn: &Connection,
        id: &SessionId,
    ) -> Result<Option<User>, RepoError> {
        query_user(conn, "id = ?1", id.value())
    }

    /// Atualização de senha sobre uma conexão/transação já adquirida (`D1`).
    pub(crate) fn update_password_on(
        conn: &Connection,
        user_id: &SessionId,
        new_password_hash: &str,
    ) -> Result<(), RepoError> {
        conn.execute(
            "UPDATE users SET passwordHash = ?1 WHERE id = ?2",
            params![new_password_hash, user_id.value()],
        )
        .map_err(|e| RepoError::new(format!("users: atualizar senha ({e})")))?;
        Ok(())
    }
}

impl UserRepository for SqliteUserRepository {
    fn save(&self, user: &User) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            UPSERT,
            params![
                user.id().value(),
                user.name(),
                user.email().value(),
                user.password_hash(),
                super::iso_or_null(Some(user.created_at())).expect("createdAt sempre presente"),
                user.role().as_str(),
            ],
        )
        .map_err(|e| RepoError::new(format!("users: salvar ({e})")))?;
        Ok(())
    }

    fn find_by_id(&self, id: &SessionId) -> Result<Option<User>, RepoError> {
        let conn = lock_conn(&self.conn);
        Self::find_by_id_on(&conn, id)
    }

    fn find_by_email(&self, email: &Email) -> Result<Option<User>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_user(&conn, "email = ?1", email.value())
    }

    fn exists_by_email(&self, email: &Email) -> Result<bool, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut stmt = conn
            .prepare("SELECT 1 FROM users WHERE email = ?1 LIMIT 1")
            .map_err(|e| RepoError::new(format!("users: preparar consulta ({e})")))?;
        let mut rows = stmt
            .query_map(params![email.value()], |row| row.get::<_, i64>(0))
            .map_err(|e| RepoError::new(format!("users: consultar ({e})")))?;
        Ok(rows.next().is_some())
    }

    fn update_password(
        &self,
        user_id: &SessionId,
        new_password_hash: &str,
    ) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        Self::update_password_on(&conn, user_id, new_password_hash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection;
    use chrono::{TimeZone, Utc};

    fn user(id_suffix: u8, email: &str) -> User {
        User::create(
            UserProps {
                id: Some(
                    SessionId::parse(&format!("550e8400-e29b-41d4-a716-4466554400{id_suffix:02}"))
                        .unwrap(),
                ),
                name: "João Silva".to_string(),
                email: Email::create(email).unwrap(),
                password_hash: "$2b$12$hashedpassword".to_string(),
                created_at: Some(Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()),
                role: Some(domain::entities::UserRole::User),
            },
            Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn rn01_save_e_find_by_id_round_trip() {
        let conn = memory_connection();
        let repo = SqliteUserRepository::new(conn);
        let user = user(0x01, "joao@example.com");

        repo.save(&user).unwrap();
        let found = repo.find_by_id(user.id()).unwrap().expect("encontrado");

        assert!(found.equals(&user));
        assert_eq!(found.name(), "João Silva");
        assert_eq!(found.email().value(), "joao@example.com");
        assert_eq!(found.password_hash(), "$2b$12$hashedpassword");
        assert_eq!(found.created_at(), user.created_at());
    }

    #[test]
    fn rn01_save_e_upsert_por_id() {
        let conn = memory_connection();
        let repo = SqliteUserRepository::new(conn);
        let user = user(0x02, "joao@example.com");
        repo.save(&user).unwrap();

        // Mesmo id, nome alterado: upsert atualiza, não duplica.
        let updated = User::create(
            UserProps {
                id: Some(user.id().clone()),
                name: "João Atualizado".to_string(),
                email: Email::create("joao@example.com").unwrap(),
                password_hash: user.password_hash().to_string(),
                created_at: Some(user.created_at()),
                role: Some(domain::entities::UserRole::Admin),
            },
            user.created_at(),
        )
        .unwrap();
        repo.save(&updated).unwrap();

        let found = repo.find_by_id(user.id()).unwrap().unwrap();
        assert_eq!(found.name(), "João Atualizado");
        assert_eq!(found.role(), domain::entities::UserRole::Admin);
    }

    #[test]
    fn rn01_find_by_email_e_exists_by_email() {
        let conn = memory_connection();
        let repo = SqliteUserRepository::new(conn);
        let user = user(0x03, "joao@example.com");
        repo.save(&user).unwrap();

        let email = Email::create("JOAO@EXAMPLE.COM").unwrap(); // normaliza
        assert!(repo.exists_by_email(&email).unwrap());
        assert!(repo.find_by_email(&email).unwrap().is_some());
        assert!(
            !repo
                .exists_by_email(&Email::create("outro@example.com").unwrap())
                .unwrap()
        );
    }

    #[test]
    fn rn01_update_password_troca_o_hash() {
        let conn = memory_connection();
        let repo = SqliteUserRepository::new(conn);
        let user = user(0x04, "joao@example.com");
        repo.save(&user).unwrap();

        repo.update_password(user.id(), "$2b$12$novo").unwrap();
        let found = repo.find_by_id(user.id()).unwrap().unwrap();
        assert_eq!(found.password_hash(), "$2b$12$novo");
    }

    #[test]
    fn rn01_update_password_em_usuario_inexistente_nao_falha() {
        // Paridade do repo.update do TypeORM: 0 linhas afetadas, sem erro.
        let conn = memory_connection();
        let repo = SqliteUserRepository::new(conn);
        let fantasma = SessionId::generate();
        repo.update_password(&fantasma, "hash").unwrap();
    }

    #[test]
    fn rn17_isolamento_por_usuario() {
        let conn = memory_connection();
        let repo = SqliteUserRepository::new(conn);
        repo.save(&user(0x05, "a@example.com")).unwrap();
        repo.save(&user(0x06, "b@example.com")).unwrap();

        let email_a = Email::create("a@example.com").unwrap();
        let found = repo.find_by_email(&email_a).unwrap().unwrap();
        assert_eq!(found.name(), "João Silva");
        assert!(repo.find_by_id(&SessionId::generate()).unwrap().is_none());
    }
}
