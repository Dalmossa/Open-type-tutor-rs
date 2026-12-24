//! `SqliteKeyMasteryTransitionRepository` — port de
//! `TypeOrmKeyMasteryTransitionRepository.ts`.
//!
//! Timeline append-only (RN09/RN10, ADR-020): `save` é INSERT puro (o `id`
//! autoincrement é atribuído pelo banco — a referência faz `delete row.id`);
//! `find_by_user_between` ordena por `date ASC, id ASC` (o `order` da
//! referência) filtrando a janela no SQL (equivalente ao filter pós-order,
//! mesmo conjunto na mesma ordem). Colunas `"from"`/`"to"` reservadas — sempre
//! citadas.

use domain::entities::{KeyMasteryTransition, KeyMasteryTransitionProps};
use domain::errors::RepoError;
use domain::repositories::KeyMasteryTransitionRepository;
use domain::value_objects::SessionId;
use rusqlite::params;

use super::{SharedConnection, lock_conn, parse_layout, parse_mastery_state};

pub struct SqliteKeyMasteryTransitionRepository {
    conn: SharedConnection,
}

impl SqliteKeyMasteryTransitionRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl KeyMasteryTransitionRepository for SqliteKeyMasteryTransitionRepository {
    fn save(&self, transition: &KeyMasteryTransition) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO key_mastery_transition (userId, logicalKey, layout, date, \"from\", \"to\")
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                transition.user_id().value(),
                transition.logical_key(),
                transition.layout().value(),
                transition.date(),
                transition.from().value(),
                transition.to().value(),
            ],
        )
        .map_err(|e| {
            RepoError::new(format!("key_mastery_transition: salvar ({e})"))
        })?;
        Ok(())
    }

    fn find_by_user_between(
        &self,
        user_id: &SessionId,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<KeyMasteryTransition>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut stmt = conn
            .prepare("SELECT userId, logicalKey, layout, date, \"from\", \"to\" FROM key_mastery_transition WHERE userId = ?1 AND date >= ?2 AND date <= ?3 ORDER BY date ASC, id ASC")
            .map_err(|e| {
                RepoError::new(format!("key_mastery_transition: preparar consulta ({e})"))
            })?;
        let rows = stmt
            .query_map(params![user_id.value(), from_date, to_date], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })
            .map_err(|e| RepoError::new(format!("key_mastery_transition: consultar ({e})")))?;

        let mut transitions = Vec::new();
        for row in rows {
            let (user_id, logical_key, layout, date, from, to) = row
                .map_err(|e| RepoError::new(format!("key_mastery_transition: ler linha ({e})")))?;
            transitions.push(
                KeyMasteryTransition::create(KeyMasteryTransitionProps {
                    user_id: SessionId::parse(&user_id)
                        .map_err(|e| RepoError::new(e.to_string()))?,
                    logical_key,
                    layout: parse_layout(&layout)?,
                    date,
                    from: parse_mastery_state(&from)?,
                    to: parse_mastery_state(&to)?,
                })
                .map_err(|e| RepoError::new(e.to_string()))?,
            );
        }
        Ok(transitions)
    }

    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "DELETE FROM key_mastery_transition WHERE userId = ?1",
            params![user_id.value()],
        )
        .map_err(|e| RepoError::new(format!("key_mastery_transition: deletar ({e})")))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection;
    use domain::entities::MasteryState;
    use domain::value_objects::Layout;

    fn transition(
        user_id: &SessionId,
        logical_key: &str,
        date: &str,
        from: MasteryState,
        to: MasteryState,
    ) -> KeyMasteryTransition {
        KeyMasteryTransition::create(KeyMasteryTransitionProps {
            user_id: user_id.clone(),
            logical_key: logical_key.to_string(),
            layout: Layout::create("ABNT2").unwrap(),
            date: date.to_string(),
            from,
            to,
        })
        .unwrap()
    }

    #[test]
    fn rn09_save_inserta_e_find_ordena_por_data_e_id() {
        let conn = memory_connection();
        let repo = SqliteKeyMasteryTransitionRepository::new(conn);
        let user_id = SessionId::generate();

        // Inserção fora de ordem cronológica.
        repo.save(&transition(
            &user_id,
            "a",
            "2026-12-22",
            MasteryState::Learning,
            MasteryState::Mastered,
        ))
        .unwrap();
        repo.save(&transition(
            &user_id,
            "b",
            "2026-12-20",
            MasteryState::Unknown,
            MasteryState::Learning,
        ))
        .unwrap();

        let found = repo
            .find_by_user_between(&user_id, "2026-12-01", "2026-12-31")
            .unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].date(), "2026-12-20");
        assert_eq!(found[1].date(), "2026-12-22");
        assert_eq!(found[0].from(), MasteryState::Unknown);
        assert_eq!(found[0].to(), MasteryState::Learning);
    }

    #[test]
    fn rn09_find_filtra_a_janela() {
        let conn = memory_connection();
        let repo = SqliteKeyMasteryTransitionRepository::new(conn);
        let user_id = SessionId::generate();

        repo.save(&transition(
            &user_id,
            "a",
            "2026-11-30",
            MasteryState::Learning,
            MasteryState::Mastered,
        ))
        .unwrap();
        repo.save(&transition(
            &user_id,
            "a",
            "2026-12-01",
            MasteryState::Learning,
            MasteryState::Mastered,
        ))
        .unwrap();
        repo.save(&transition(
            &user_id,
            "a",
            "2026-12-31",
            MasteryState::Mastered,
            MasteryState::Learning,
        ))
        .unwrap();
        repo.save(&transition(
            &user_id,
            "a",
            "2027-01-01",
            MasteryState::Learning,
            MasteryState::Mastered,
        ))
        .unwrap();

        let found = repo
            .find_by_user_between(&user_id, "2026-12-01", "2026-12-31")
            .unwrap();
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn rn17_isolamento_por_usuario_e_delete() {
        let conn = memory_connection();
        let repo = SqliteKeyMasteryTransitionRepository::new(conn);
        let user_a = SessionId::generate();
        let user_b = SessionId::generate();

        repo.save(&transition(
            &user_a,
            "a",
            "2026-12-20",
            MasteryState::Learning,
            MasteryState::Mastered,
        ))
        .unwrap();
        repo.save(&transition(
            &user_b,
            "b",
            "2026-12-20",
            MasteryState::Learning,
            MasteryState::Mastered,
        ))
        .unwrap();

        repo.delete_by_user_id(&user_a).unwrap();
        assert!(
            repo.find_by_user_between(&user_a, "2026-01-01", "2027-01-01")
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            repo.find_by_user_between(&user_b, "2026-01-01", "2027-01-01")
                .unwrap()
                .len(),
            1
        );
    }
}
