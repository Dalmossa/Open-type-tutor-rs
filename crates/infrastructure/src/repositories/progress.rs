//! `SqliteProgressRepository` — port de `TypeOrmProgressRepository.ts`.
//!
//! `save` preserva o `id` da linha existente via chave natural `userId`
//! (UNIQUE `UQ_progress_userId`): o upsert `ON CONFLICT(userId)` nunca toca
//! no `id` — mesma semântica do `existing?.id ?? row.id` da referência.

use domain::entities::{Progress, ProgressProps};
use domain::errors::RepoError;
use domain::repositories::ProgressRepository;
use domain::value_objects::SessionId;
use rusqlite::{Connection, params};

use super::{SharedConnection, iso_or_null, lock_conn, parse_iso_or_null};

type ProgressRow = (String, String, String, i64, i64, Option<String>);

fn from_row(row: ProgressRow) -> Result<Progress, RepoError> {
    let (id, user_id, current_lesson_id, current_level, completed_lessons, last_completed_at) = row;
    Progress::create(ProgressProps {
        id: Some(SessionId::parse(&id).map_err(|e| RepoError::new(e.to_string()))?),
        user_id: SessionId::parse(&user_id).map_err(|e| RepoError::new(e.to_string()))?,
        current_lesson_id: SessionId::parse(&current_lesson_id)
            .map_err(|e| RepoError::new(e.to_string()))?,
        current_level,
        completed_lessons,
        last_completed_at: parse_iso_or_null(last_completed_at, "progress.lastCompletedAt")?,
    })
    .map_err(|e| RepoError::new(e.to_string()))
}

fn query_progress(
    conn: &Connection,
    where_sql: &str,
    param: &str,
) -> Result<Option<Progress>, RepoError> {
    let sql = format!(
        "SELECT id, userId, currentLessonId, currentLevel, completedLessons, lastCompletedAt FROM progress WHERE {where_sql}"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| RepoError::new(format!("progress: preparar consulta ({e})")))?;
    let mut rows = stmt
        .query_map(params![param], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(|e| RepoError::new(format!("progress: consultar ({e})")))?;

    match rows.next() {
        Some(Ok(row)) => from_row(row).map(Some),
        Some(Err(e)) => Err(RepoError::new(format!("progress: ler linha ({e})"))),
        None => Ok(None),
    }
}

pub struct SqliteProgressRepository {
    conn: SharedConnection,
}

impl SqliteProgressRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl ProgressRepository for SqliteProgressRepository {
    fn save(&self, progress: &Progress) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO progress (id, userId, currentLessonId, currentLevel, completedLessons, lastCompletedAt)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(userId) DO UPDATE SET
               currentLessonId = excluded.currentLessonId,
               currentLevel = excluded.currentLevel,
               completedLessons = excluded.completedLessons,
               lastCompletedAt = excluded.lastCompletedAt",
            params![
                progress.id().value(),
                progress.user_id().value(),
                progress.current_lesson_id().value(),
                progress.current_level(),
                progress.completed_lessons(),
                iso_or_null(progress.last_completed_at()),
            ],
        )
        .map_err(|e| RepoError::new(format!("progress: salvar ({e})")))?;
        Ok(())
    }

    fn find_by_id(&self, id: &SessionId) -> Result<Option<Progress>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_progress(&conn, "id = ?1", id.value())
    }

    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Option<Progress>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_progress(&conn, "userId = ?1", user_id.value())
    }

    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "DELETE FROM progress WHERE userId = ?1",
            params![user_id.value()],
        )
        .map_err(|e| RepoError::new(format!("progress: deletar ({e})")))?;
        Ok(())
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

    fn progress(
        user_id: &SessionId,
        current_lesson_id: SessionId,
        level: i64,
        completed: i64,
    ) -> Progress {
        Progress::create(ProgressProps {
            id: None,
            user_id: user_id.clone(),
            current_lesson_id,
            current_level: level,
            completed_lessons: completed,
            last_completed_at: Some(now()),
        })
        .unwrap()
    }

    #[test]
    fn rn22_save_e_find_round_trip() {
        let conn = memory_connection();
        let repo = SqliteProgressRepository::new(conn);
        let user_id = SessionId::generate();
        let lesson_id = SessionId::generate();

        let p = progress(&user_id, lesson_id.clone(), 2, 15);
        repo.save(&p).unwrap();

        let found = repo.find_by_user_id(&user_id).unwrap().expect("encontrado");
        assert_eq!(found.current_level(), 2);
        assert_eq!(found.completed_lessons(), 15);
        assert!(found.current_lesson_id().equals(&lesson_id));
        assert_eq!(found.last_completed_at(), Some(now()));
        assert!(repo.find_by_id(found.id()).unwrap().is_some());
    }

    #[test]
    fn rn22_save_preserva_id_existente_via_chave_natural() {
        // Paridade do `existing?.id ?? row.id` da referência: segunda sessão
        // de save (mesmo userId, id do objeto diferente) atualiza a linha e
        // mantém o id original.
        let conn = memory_connection();
        let repo = SqliteProgressRepository::new(conn);
        let user_id = SessionId::generate();

        let first = progress(&user_id, SessionId::generate(), 1, 0);
        repo.save(&first).unwrap();
        let original_id = repo
            .find_by_user_id(&user_id)
            .unwrap()
            .unwrap()
            .id()
            .clone();

        let second = Progress::create(ProgressProps {
            id: Some(SessionId::generate()), // id diferente do persistido
            user_id: user_id.clone(),
            current_lesson_id: SessionId::generate(),
            current_level: 3,
            completed_lessons: 9,
            last_completed_at: None,
        })
        .unwrap();
        repo.save(&second).unwrap();

        let found = repo.find_by_user_id(&user_id).unwrap().unwrap();
        assert!(found.id().equals(&original_id)); // id preservado
        assert_eq!(found.current_level(), 3);
        assert_eq!(found.completed_lessons(), 9);
    }

    #[test]
    fn rn31_delete_by_user_id_isola_por_usuario() {
        let conn = memory_connection();
        let repo = SqliteProgressRepository::new(conn);
        let user_a = SessionId::generate();
        let user_b = SessionId::generate();
        repo.save(&progress(&user_a, SessionId::generate(), 1, 0))
            .unwrap();
        repo.save(&progress(&user_b, SessionId::generate(), 2, 5))
            .unwrap();

        repo.delete_by_user_id(&user_a).unwrap();

        assert!(repo.find_by_user_id(&user_a).unwrap().is_none());
        assert!(repo.find_by_user_id(&user_b).unwrap().is_some());
    }
}
