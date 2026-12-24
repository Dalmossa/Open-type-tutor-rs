//! `SqliteProgressCardRepository` — port de
//! `TypeOrmProgressCardRepository.ts`.
//!
//! `insecureKeys` é coluna JSON; `discomfortReported` é booleano 0/1.
//! RN27: `findLatestByUserId` ordena por `date DESC` (o `order` da
//! referência) — em empate de data, `id DESC` garante determinismo (a
//! referência deixa o empate indefinido; a escolha é segura e documentada).

use domain::entities::{ProgressCard, ProgressCardProps};
use domain::errors::RepoError;
use domain::repositories::ProgressCardRepository;
use domain::value_objects::SessionId;
use rusqlite::params;

use super::{
    SharedConnection, bool_to_i64, from_json_text, i64_to_bool, iso_or_null, lock_conn,
    parse_iso_or_null, parse_phase, to_json_text,
};

/// A row tem o shape completo da tabela (11-12 colunas); o tuple É a linha.
#[allow(clippy::too_many_arguments)]
fn from_row(
    id: String,
    user_id: String,
    date: String,
    phase: String,
    lesson_number: i64,
    insecure_keys: String,
    discomfort_reported: i64,
    discomfort_detail: Option<String>,
    next_session_note: String,
    previous_backspace_count: i64,
    current_backspace_count: i64,
) -> Result<ProgressCard, RepoError> {
    let insecure_keys: Vec<String> = from_json_text(&insecure_keys, "progress_cards.insecureKeys")?;
    ProgressCard::create(ProgressCardProps {
        id: Some(SessionId::parse(&id).map_err(|e| RepoError::new(e.to_string()))?),
        user_id: SessionId::parse(&user_id).map_err(|e| RepoError::new(e.to_string()))?,
        date: parse_iso_or_null(Some(date), "progress_cards.date")?
            .expect("date NOT NULL no schema"),
        phase: parse_phase(&phase, "progress_cards.phase")?,
        lesson_number,
        insecure_keys,
        discomfort_reported: i64_to_bool(discomfort_reported),
        discomfort_detail,
        next_session_note,
        previous_backspace_count,
        current_backspace_count,
    })
    .map_err(|e| RepoError::new(e.to_string()))
}

pub struct SqliteProgressCardRepository {
    conn: SharedConnection,
}

impl SqliteProgressCardRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl ProgressCardRepository for SqliteProgressCardRepository {
    fn save(&self, card: &ProgressCard) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        let insecure_keys_json = to_json_text(card.insecure_keys(), "progress_cards.insecureKeys")?;
        conn.execute(
            "INSERT INTO progress_cards (id, userId, date, phase, lessonNumber, insecureKeys, discomfortReported, discomfortDetail, nextSessionNote, previousBackspaceCount, currentBackspaceCount)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               userId = excluded.userId,
               date = excluded.date,
               phase = excluded.phase,
               lessonNumber = excluded.lessonNumber,
               insecureKeys = excluded.insecureKeys,
               discomfortReported = excluded.discomfortReported,
               discomfortDetail = excluded.discomfortDetail,
               nextSessionNote = excluded.nextSessionNote,
               previousBackspaceCount = excluded.previousBackspaceCount,
               currentBackspaceCount = excluded.currentBackspaceCount",
            params![
                card.id().value(),
                card.user_id().value(),
                iso_or_null(Some(card.date())).expect("date sempre presente"),
                card.phase().value(),
                card.lesson_number(),
                insecure_keys_json,
                bool_to_i64(card.discomfort_reported()),
                card.discomfort_detail(),
                card.next_session_note(),
                card.previous_backspace_count(),
                card.current_backspace_count(),
            ],
        )
        .map_err(|e| RepoError::new(format!("progress_cards: salvar ({e})")))?;
        Ok(())
    }

    fn find_latest_by_user_id(
        &self,
        user_id: &SessionId,
    ) -> Result<Option<ProgressCard>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut stmt = conn
            .prepare("SELECT id, userId, date, phase, lessonNumber, insecureKeys, discomfortReported, discomfortDetail, nextSessionNote, previousBackspaceCount, currentBackspaceCount FROM progress_cards WHERE userId = ?1 ORDER BY date DESC, id DESC LIMIT 1")
            .map_err(|e| RepoError::new(format!("progress_cards: preparar consulta ({e})")))?;
        let mut rows = stmt
            .query_map(params![user_id.value()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, i64>(9)?,
                    row.get::<_, i64>(10)?,
                ))
            })
            .map_err(|e| RepoError::new(format!("progress_cards: consultar ({e})")))?;

        match rows.next() {
            Some(Ok(row)) => from_row(
                row.0, row.1, row.2, row.3, row.4, row.5, row.6, row.7, row.8, row.9, row.10,
            )
            .map(Some),
            Some(Err(e)) => Err(RepoError::new(format!("progress_cards: ler linha ({e})"))),
            None => Ok(None),
        }
    }

    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "DELETE FROM progress_cards WHERE userId = ?1",
            params![user_id.value()],
        )
        .map_err(|e| RepoError::new(format!("progress_cards: deletar ({e})")))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection;
    use chrono::{DateTime, TimeZone, Utc};
    use domain::value_objects::PedagogicalPhase;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn card(
        user_id: &SessionId,
        date: DateTime<Utc>,
        phase: &str,
        lesson_number: i64,
        discomfort: bool,
    ) -> ProgressCard {
        ProgressCard::create(ProgressCardProps {
            id: None,
            user_id: user_id.clone(),
            date,
            phase: PedagogicalPhase::create(phase).unwrap(),
            lesson_number,
            insecure_keys: vec!["f".to_string()],
            discomfort_reported: discomfort,
            discomfort_detail: discomfort.then(|| "Dor no pulso".to_string()),
            next_session_note: "Observação".to_string(),
            previous_backspace_count: 2,
            current_backspace_count: 1,
        })
        .unwrap()
    }

    #[test]
    fn rn27_save_e_find_latest_round_trip() {
        let conn = memory_connection();
        let repo = SqliteProgressCardRepository::new(conn);
        let user_id = SessionId::generate();

        let card = card(&user_id, now(), "HOME_ROW", 3, true);
        repo.save(&card).unwrap();

        let found = repo
            .find_latest_by_user_id(&user_id)
            .unwrap()
            .expect("encontrado");
        assert!(found.equals(&card));
        assert_eq!(found.phase(), PedagogicalPhase::HomeRow);
        assert_eq!(found.lesson_number(), 3);
        assert_eq!(found.insecure_keys(), ["f"]);
        assert!(found.discomfort_reported());
        assert_eq!(found.discomfort_detail(), Some("Dor no pulso"));
    }

    #[test]
    fn rn27_find_latest_ordena_por_data_desc() {
        let conn = memory_connection();
        let repo = SqliteProgressCardRepository::new(conn);
        let user_id = SessionId::generate();

        // Inserção fora de ordem cronológica: o latest é pelo `date`, não pela
        // ordem de inserção.
        repo.save(&card(
            &user_id,
            now() - chrono::Duration::days(2),
            "HOME_ROW",
            1,
            false,
        ))
        .unwrap();
        repo.save(&card(&user_id, now(), "ACCENTUATION", 5, false))
            .unwrap();
        repo.save(&card(
            &user_id,
            now() - chrono::Duration::days(1),
            "HOME_ROW",
            2,
            false,
        ))
        .unwrap();

        let found = repo
            .find_latest_by_user_id(&user_id)
            .unwrap()
            .expect("encontrado");
        assert_eq!(found.date(), now());
        assert_eq!(found.phase(), PedagogicalPhase::Accentuation);
    }

    #[test]
    fn rn27_booleano_grava_como_0_1() {
        // Paridade do banco da referência: `discomfortReported` 0/1.
        let conn = memory_connection();
        let repo = SqliteProgressCardRepository::new(conn);
        let user_id = SessionId::generate();
        let card = card(&user_id, now(), "HOME_ROW", 1, false);
        repo.save(&card).unwrap();

        let conn = lock_conn(&repo.conn);
        let value: i64 = conn
            .query_row(
                "SELECT discomfortReported FROM progress_cards WHERE id = ?1",
                params![card.id().value()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(value, 0);
    }

    #[test]
    fn rn31_delete_by_user_id_isola_por_usuario() {
        let conn = memory_connection();
        let repo = SqliteProgressCardRepository::new(conn);
        let user_a = SessionId::generate();
        let user_b = SessionId::generate();
        repo.save(&card(&user_a, now(), "HOME_ROW", 1, false))
            .unwrap();
        repo.save(&card(&user_b, now(), "HOME_ROW", 1, false))
            .unwrap();

        repo.delete_by_user_id(&user_a).unwrap();
        assert!(repo.find_latest_by_user_id(&user_a).unwrap().is_none());
        assert!(repo.find_latest_by_user_id(&user_b).unwrap().is_some());
    }
}
