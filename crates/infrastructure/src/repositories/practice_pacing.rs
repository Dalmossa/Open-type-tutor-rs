//! `SqlitePracticePacingRepository` — port de
//! `TypeOrmPracticePacingRepository.ts`. PK `userId`; datas ISO com `Z`.

use domain::entities::{PracticePacingState, PracticePacingStateProps};
use domain::errors::RepoError;
use domain::repositories::PracticePacingRepository;
use domain::value_objects::SessionId;
use rusqlite::params;

use super::{SharedConnection, iso_or_null, lock_conn, parse_iso_or_null};

pub struct SqlitePracticePacingRepository {
    conn: SharedConnection,
}

impl SqlitePracticePacingRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl PracticePacingRepository for SqlitePracticePacingRepository {
    fn find_by_user_id(
        &self,
        user_id: &SessionId,
    ) -> Result<Option<PracticePacingState>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut stmt = conn
            .prepare("SELECT userId, accumulatedActiveMs, lastSessionEndedAt, completedLessonsSinceMacroBreak, macroBreakEndsAt FROM practice_pacing WHERE userId = ?1")
            .map_err(|e| RepoError::new(format!("practice_pacing: preparar consulta ({e})")))?;
        let mut rows = stmt
            .query_map(params![user_id.value()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|e| RepoError::new(format!("practice_pacing: consultar ({e})")))?;

        match rows.next() {
            Some(Ok((user_id, accumulated, last_ended, lessons, macro_ends))) => {
                let state = PracticePacingState::create(PracticePacingStateProps {
                    user_id: SessionId::parse(&user_id)
                        .map_err(|e| RepoError::new(e.to_string()))?,
                    accumulated_active_ms: Some(accumulated),
                    last_session_ended_at: parse_iso_or_null(
                        last_ended,
                        "practice_pacing.lastSessionEndedAt",
                    )?,
                    completed_lessons_since_macro_break: Some(lessons),
                    macro_break_ends_at: parse_iso_or_null(
                        macro_ends,
                        "practice_pacing.macroBreakEndsAt",
                    )?,
                })
                .map_err(|e| RepoError::new(e.to_string()))?;
                Ok(Some(state))
            }
            Some(Err(e)) => Err(RepoError::new(format!("practice_pacing: ler linha ({e})"))),
            None => Ok(None),
        }
    }

    fn save(&self, pacing: &PracticePacingState) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO practice_pacing (userId, accumulatedActiveMs, lastSessionEndedAt, completedLessonsSinceMacroBreak, macroBreakEndsAt)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(userId) DO UPDATE SET
               accumulatedActiveMs = excluded.accumulatedActiveMs,
               lastSessionEndedAt = excluded.lastSessionEndedAt,
               completedLessonsSinceMacroBreak = excluded.completedLessonsSinceMacroBreak,
               macroBreakEndsAt = excluded.macroBreakEndsAt",
            params![
                pacing.user_id().value(),
                pacing.accumulated_active_ms(),
                iso_or_null(pacing.last_session_ended_at()),
                pacing.completed_lessons_since_macro_break(),
                iso_or_null(pacing.macro_break_ends_at()),
            ],
        )
        .map_err(|e| RepoError::new(format!("practice_pacing: salvar ({e})")))?;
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

    #[test]
    fn rn33_save_e_find_round_trip_com_datas_iso() {
        let conn = memory_connection();
        let repo = SqlitePracticePacingRepository::new(conn);
        let user_id = SessionId::generate();

        let pacing = PracticePacingState::create(PracticePacingStateProps {
            user_id: user_id.clone(),
            accumulated_active_ms: Some(809_685),
            last_session_ended_at: Some(now()),
            completed_lessons_since_macro_break: Some(63),
            macro_break_ends_at: Some(now() + chrono::Duration::hours(3)),
        })
        .unwrap();
        repo.save(&pacing).unwrap();

        let found = repo.find_by_user_id(&user_id).unwrap().expect("encontrado");
        assert_eq!(found.accumulated_active_ms(), 809_685);
        assert_eq!(found.last_session_ended_at(), Some(now()));
        assert_eq!(found.completed_lessons_since_macro_break(), 63);
        assert_eq!(
            found.macro_break_ends_at(),
            Some(now() + chrono::Duration::hours(3))
        );
    }

    #[test]
    fn rn33_save_e_upsert_por_user_id() {
        let conn = memory_connection();
        let repo = SqlitePracticePacingRepository::new(conn);
        let user_id = SessionId::generate();

        for accumulated in [100, 200] {
            repo.save(
                &PracticePacingState::create(PracticePacingStateProps {
                    user_id: user_id.clone(),
                    accumulated_active_ms: Some(accumulated),
                    last_session_ended_at: None,
                    completed_lessons_since_macro_break: None,
                    macro_break_ends_at: None,
                })
                .unwrap(),
            )
            .unwrap();
        }

        let found = repo.find_by_user_id(&user_id).unwrap().unwrap();
        assert_eq!(found.accumulated_active_ms(), 200);
        assert!(found.last_session_ended_at().is_none());
    }
}
