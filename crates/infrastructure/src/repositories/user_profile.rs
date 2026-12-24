//! `SqliteUserProfileRepository` — port de `TypeOrmUserProfileRepository.ts`.
//! PK `userId`; `save` é insert-or-update; RN37: coluna `timezone`
//! (default `America/Sao_Paulo` no schema).

use domain::entities::{UserProfile, UserProfileProps};
use domain::errors::RepoError;
use domain::repositories::UserProfileRepository;
use domain::value_objects::SessionId;
use rusqlite::params;

use super::{SharedConnection, lock_conn, parse_layout};

pub struct SqliteUserProfileRepository {
    conn: SharedConnection,
}

impl SqliteUserProfileRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl UserProfileRepository for SqliteUserProfileRepository {
    fn save(&self, profile: &UserProfile) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO user_profiles (userId, activeLayout, currentLevel, timezone)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(userId) DO UPDATE SET
               activeLayout = excluded.activeLayout,
               currentLevel = excluded.currentLevel,
               timezone = excluded.timezone",
            params![
                profile.user_id().value(),
                profile.active_layout().value(),
                profile.current_level(),
                profile.timezone(),
            ],
        )
        .map_err(|e| RepoError::new(format!("user_profiles: salvar ({e})")))?;
        Ok(())
    }

    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Option<UserProfile>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut stmt = conn
            .prepare("SELECT userId, activeLayout, currentLevel, timezone FROM user_profiles WHERE userId = ?1")
            .map_err(|e| RepoError::new(format!("user_profiles: preparar consulta ({e})")))?;
        let mut rows = stmt
            .query_map(params![user_id.value()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| RepoError::new(format!("user_profiles: consultar ({e})")))?;

        match rows.next() {
            Some(Ok((user_id, layout, level, timezone))) => {
                let profile = UserProfile::create(UserProfileProps {
                    user_id: SessionId::parse(&user_id)
                        .map_err(|e| RepoError::new(e.to_string()))?,
                    active_layout: Some(parse_layout(&layout)?),
                    current_level: Some(level),
                    timezone: Some(timezone),
                })
                .map_err(|e| RepoError::new(e.to_string()))?;
                Ok(Some(profile))
            }
            Some(Err(e)) => Err(RepoError::new(format!("user_profiles: ler linha ({e})"))),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection;
    use domain::value_objects::Layout;

    #[test]
    fn rn37_save_e_find_by_user_id_round_trip() {
        let conn = memory_connection();
        let repo = SqliteUserProfileRepository::new(conn);
        let user_id = SessionId::generate();

        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id.clone(),
            active_layout: Some(Layout::create("US-INTERNATIONAL").unwrap()),
            current_level: Some(3),
            timezone: Some("Pacific/Kiritimati".to_string()),
        })
        .unwrap();
        repo.save(&profile).unwrap();

        let found = repo.find_by_user_id(&user_id).unwrap().expect("encontrado");
        assert_eq!(found.active_layout().value(), "US-INTERNATIONAL");
        assert_eq!(found.current_level(), 3);
        assert_eq!(found.timezone(), "Pacific/Kiritimati");
    }

    #[test]
    fn rn37_save_e_upsert_por_user_id() {
        let conn = memory_connection();
        let repo = SqliteUserProfileRepository::new(conn);
        let user_id = SessionId::generate();

        repo.save(
            &UserProfile::create(UserProfileProps {
                user_id: user_id.clone(),
                active_layout: None,
                current_level: None,
                timezone: None,
            })
            .unwrap(),
        )
        .unwrap();
        repo.save(
            &UserProfile::create(UserProfileProps {
                user_id: user_id.clone(),
                active_layout: Some(Layout::create("ABNT2").unwrap()),
                current_level: Some(7),
                timezone: None,
            })
            .unwrap(),
        )
        .unwrap();

        let found = repo.find_by_user_id(&user_id).unwrap().unwrap();
        assert_eq!(found.current_level(), 7);
        // Default RN37 preservado quando não informado.
        assert_eq!(found.timezone(), "America/Sao_Paulo");
    }

    #[test]
    fn find_by_user_id_inexistente_retorna_none() {
        let conn = memory_connection();
        let repo = SqliteUserProfileRepository::new(conn);
        assert!(
            repo.find_by_user_id(&SessionId::generate())
                .unwrap()
                .is_none()
        );
    }
}
