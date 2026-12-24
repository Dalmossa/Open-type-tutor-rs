//! `SqliteKeyPerformanceRepository` — port de
//! `TypeOrmKeyPerformanceRepository.ts`.
//!
//! RN11: a chave natural é `(userId, logicalKey, layout)` (UNIQUE do schema).
//! O `save` da referência preserva o `id` da linha existente
//! (`existing?.id ?? row.id`) — o upsert `ON CONFLICT(userId, logicalKey,
//! layout)` nunca toca no `id`, mesma semântica.
//!
//! `averageLatencyMs` é coluna INTEGER na referência; o domínio usa `f64`
//! (sempre integral após `js_round`) — SQLite converte losslessly, e a leitura
//! volta como `f64` (rusqlite converte INTEGER→f64).

use domain::entities::{KeyPerformance, KeyPerformanceProps};
use domain::errors::RepoError;
use domain::repositories::KeyPerformanceRepository;
use domain::value_objects::{Layout, SessionId};
use rusqlite::{Connection, params};

use super::{
    SharedConnection, iso_or_null, lock_conn, parse_iso_or_null, parse_layout, parse_mastery_state,
};

const COLUMNS: &str = "id, userId, logicalKey, layout, attempts, errors, averageLatencyMs, lastPracticedAt, consecutiveMasterySessions, regressionSessions, masteryState";

type PerformanceRow = (
    String,
    String,
    String,
    String,
    i64,
    i64,
    f64,
    Option<String>,
    i64,
    i64,
    String,
);

fn from_row(row: PerformanceRow) -> Result<KeyPerformance, RepoError> {
    let (
        id,
        user_id,
        logical_key,
        layout,
        attempts,
        errors,
        average_latency,
        last_practiced,
        consecutive,
        regression,
        mastery_state,
    ) = row;
    KeyPerformance::create(KeyPerformanceProps {
        id: Some(SessionId::parse(&id).map_err(|e| RepoError::new(e.to_string()))?),
        user_id: SessionId::parse(&user_id).map_err(|e| RepoError::new(e.to_string()))?,
        logical_key,
        layout: parse_layout(&layout)?,
        attempts: Some(attempts),
        errors: Some(errors),
        average_latency_ms: Some(average_latency),
        last_practiced_at: parse_iso_or_null(last_practiced, "key_performances.lastPracticedAt")?,
        consecutive_mastery_sessions: Some(consecutive),
        regression_sessions: Some(regression),
        mastery_state: Some(parse_mastery_state(&mastery_state)?),
    })
    .map_err(|e| RepoError::new(e.to_string()))
}

fn map_row(row: rusqlite::Result<PerformanceRow>) -> Result<PerformanceRow, RepoError> {
    row.map_err(|e| RepoError::new(format!("key_performances: ler linha ({e})")))
}

fn query_performances(
    conn: &Connection,
    where_sql: &str,
    filters: &[&str],
    args: impl rusqlite::Params,
) -> Result<Vec<KeyPerformance>, RepoError> {
    let where_clause = if filters.is_empty() {
        where_sql.to_string()
    } else {
        format!("{where_sql} AND {}", filters.join(" AND "))
    };
    let sql = format!("SELECT {COLUMNS} FROM key_performances WHERE {where_clause}");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| RepoError::new(format!("key_performances: preparar consulta ({e})")))?;
    let rows = stmt
        .query_map(args, |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, f64>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, i64>(9)?,
                row.get::<_, String>(10)?,
            ))
        })
        .map_err(|e| RepoError::new(format!("key_performances: consultar ({e})")))?;

    let mut performances = Vec::new();
    for row in rows {
        performances.push(from_row(map_row(row)?)?);
    }
    Ok(performances)
}

pub struct SqliteKeyPerformanceRepository {
    conn: SharedConnection,
}

impl SqliteKeyPerformanceRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl KeyPerformanceRepository for SqliteKeyPerformanceRepository {
    fn save(&self, performance: &KeyPerformance) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO key_performances (id, userId, logicalKey, layout, attempts, errors, averageLatencyMs, lastPracticedAt, consecutiveMasterySessions, regressionSessions, masteryState)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(userId, logicalKey, layout) DO UPDATE SET
               attempts = excluded.attempts,
               errors = excluded.errors,
               averageLatencyMs = excluded.averageLatencyMs,
               lastPracticedAt = excluded.lastPracticedAt,
               consecutiveMasterySessions = excluded.consecutiveMasterySessions,
               regressionSessions = excluded.regressionSessions,
               masteryState = excluded.masteryState",
            params![
                performance.id().value(),
                performance.user_id().value(),
                performance.logical_key(),
                performance.layout().value(),
                performance.attempts(),
                performance.errors(),
                performance.average_latency_ms(),
                iso_or_null(performance.last_practiced_at()),
                performance.consecutive_mastery_sessions(),
                performance.regression_sessions(),
                performance.mastery_state().value(),
            ],
        )
        .map_err(|e| RepoError::new(format!("key_performances: salvar ({e})")))?;
        Ok(())
    }

    fn find_by_id(&self, id: &SessionId) -> Result<Option<KeyPerformance>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut performances = query_performances(&conn, "id = ?1", &[], [id.value()])?;
        Ok(performances.pop())
    }

    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Vec<KeyPerformance>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_performances(&conn, "userId = ?1", &[], params![user_id.value()])
    }

    fn find_by_user_id_and_layout(
        &self,
        user_id: &SessionId,
        layout: Layout,
    ) -> Result<Vec<KeyPerformance>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_performances(
            &conn,
            "userId = ?1",
            &["layout = ?2"],
            params![user_id.value(), layout.value()],
        )
    }

    fn find_by_user_id_and_logical_key(
        &self,
        user_id: &SessionId,
        logical_key: &str,
        layout: Layout,
    ) -> Result<Option<KeyPerformance>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut performances = query_performances(
            &conn,
            "userId = ?1",
            &["logicalKey = ?2", "layout = ?3"],
            params![user_id.value(), logical_key, layout.value()],
        )?;
        Ok(performances.pop())
    }

    fn find_all_by_user_id(&self, user_id: &SessionId) -> Result<Vec<KeyPerformance>, RepoError> {
        self.find_by_user_id(user_id)
    }

    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "DELETE FROM key_performances WHERE userId = ?1",
            params![user_id.value()],
        )
        .map_err(|e| RepoError::new(format!("key_performances: deletar ({e})")))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection;
    use chrono::{DateTime, TimeZone, Utc};
    use domain::entities::MasteryState;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn performance(user_id: &SessionId, logical_key: &str, layout: Layout) -> KeyPerformance {
        KeyPerformance::create(KeyPerformanceProps {
            id: None,
            user_id: user_id.clone(),
            logical_key: logical_key.to_string(),
            layout,
            attempts: Some(10),
            errors: Some(4),
            average_latency_ms: Some(250.0),
            last_practiced_at: Some(now()),
            consecutive_mastery_sessions: Some(1),
            regression_sessions: Some(0),
            mastery_state: Some(MasteryState::Learning),
        })
        .unwrap()
    }

    #[test]
    fn rn11_save_e_find_by_chave_natural_round_trip() {
        let conn = memory_connection();
        let repo = SqliteKeyPerformanceRepository::new(conn);
        let user_id = SessionId::generate();
        let layout = Layout::create("ABNT2").unwrap();

        let kp = performance(&user_id, "a", layout);
        repo.save(&kp).unwrap();

        let found = repo
            .find_by_user_id_and_logical_key(&user_id, "a", layout)
            .unwrap()
            .expect("encontrada");
        assert!(found.equals(&kp));
        assert_eq!(found.attempts(), 10);
        assert_eq!(found.errors(), 4);
        assert!((found.average_latency_ms() - 250.0).abs() < 1e-12);
        assert_eq!(found.mastery_state(), MasteryState::Learning);
        assert_eq!(found.last_practiced_at(), Some(now()));
    }

    #[test]
    fn rn11_save_preserva_id_existente_na_chave_natural() {
        // Paridade do `existing?.id ?? row.id`: salvar de novo a mesma chave
        // atualiza a linha e mantém o id original.
        let conn = memory_connection();
        let repo = SqliteKeyPerformanceRepository::new(conn);
        let user_id = SessionId::generate();
        let layout = Layout::create("ABNT2").unwrap();

        let first = performance(&user_id, "a", layout);
        repo.save(&first).unwrap();
        let original_id = repo
            .find_by_user_id_and_logical_key(&user_id, "a", layout)
            .unwrap()
            .unwrap()
            .id()
            .clone();

        let second = KeyPerformance::create(KeyPerformanceProps {
            id: Some(SessionId::generate()), // id diferente
            user_id: user_id.clone(),
            logical_key: "a".to_string(),
            layout,
            attempts: Some(20),
            errors: Some(5),
            average_latency_ms: None,
            last_practiced_at: None,
            consecutive_mastery_sessions: None,
            regression_sessions: None,
            mastery_state: None,
        })
        .unwrap();
        repo.save(&second).unwrap();

        let found = repo
            .find_by_user_id_and_logical_key(&user_id, "a", layout)
            .unwrap()
            .unwrap();
        assert!(found.id().equals(&original_id));
        assert_eq!(found.attempts(), 20);
    }

    #[test]
    fn rn11_isolamento_por_usuario_e_layout() {
        let conn = memory_connection();
        let repo = SqliteKeyPerformanceRepository::new(conn);
        let user_a = SessionId::generate();
        let user_b = SessionId::generate();
        let abnt2 = Layout::create("ABNT2").unwrap();
        let us = Layout::create("US-INTERNATIONAL").unwrap();

        repo.save(&performance(&user_a, "a", abnt2)).unwrap();
        repo.save(&performance(&user_b, "a", us)).unwrap();
        repo.save(&performance(&user_a, "s", us)).unwrap();

        assert_eq!(repo.find_by_user_id(&user_a).unwrap().len(), 2);
        assert_eq!(repo.find_by_user_id(&user_b).unwrap().len(), 1);
        assert_eq!(
            repo.find_by_user_id_and_layout(&user_a, abnt2)
                .unwrap()
                .len(),
            1
        );
        assert!(
            repo.find_by_user_id_and_logical_key(&user_b, "a", abnt2)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn rn31_delete_by_user_id_isola_por_usuario() {
        let conn = memory_connection();
        let repo = SqliteKeyPerformanceRepository::new(conn);
        let user_a = SessionId::generate();
        let user_b = SessionId::generate();
        let layout = Layout::create("ABNT2").unwrap();
        repo.save(&performance(&user_a, "a", layout)).unwrap();
        repo.save(&performance(&user_b, "s", layout)).unwrap();

        repo.delete_by_user_id(&user_a).unwrap();
        assert!(repo.find_by_user_id(&user_a).unwrap().is_empty());
        assert_eq!(repo.find_by_user_id(&user_b).unwrap().len(), 1);
    }
}
