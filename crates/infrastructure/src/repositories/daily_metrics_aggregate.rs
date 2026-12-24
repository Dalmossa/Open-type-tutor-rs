//! `SqliteDailyMetricsAggregateRepository` — port de
//! `TypeOrmDailyMetricsAggregateRepository.ts`.
//!
//! PK composta `(userId, layout, date)`; `keysPracticed` (array na ordem de
//! inserção — ADR-029) e `keyCounts` (objeto) são colunas JSON;
//! `totalLatencyMs` é coluna INTEGER na referência com o domínio em `f64`
//! (conversão lossless nos dois sentidos). RN35: `findByUserBetween` ordena
//! por data asc.

use std::collections::BTreeMap;

use domain::entities::{DailyMetricsAggregate, DailyMetricsAggregateProps};
use domain::errors::RepoError;
use domain::repositories::DailyMetricsAggregateRepository;
use domain::value_objects::{Layout, SessionId};
use rusqlite::{Connection, params};

use super::{SharedConnection, from_json_text, lock_conn, parse_layout, to_json_text};

const COLUMNS: &str = "userId, layout, date, sessionsCompleted, totalActiveMs, totalGrossChars, totalCorrectChars, totalErrors, totalLatencyMs, totalLatencySamples, keysPracticed, keyCounts";

/// A row tem o shape completo da tabela (11-12 colunas); o tuple É a linha.
#[allow(clippy::too_many_arguments)]
fn from_row(
    user_id: String,
    layout: String,
    date: String,
    sessions_completed: i64,
    total_active_ms: i64,
    total_gross_chars: i64,
    total_correct_chars: i64,
    total_errors: i64,
    total_latency_ms: f64,
    total_latency_samples: i64,
    keys_practiced: String,
    key_counts: String,
) -> Result<DailyMetricsAggregate, RepoError> {
    let keys_practiced: Vec<String> =
        from_json_text(&keys_practiced, "daily_metrics_aggregate.keysPracticed")?;
    let key_counts: BTreeMap<String, i64> =
        from_json_text(&key_counts, "daily_metrics_aggregate.keyCounts")?;

    // O `create` da referência recebe os campos já resolvidos (inclusive as
    // chaves na ordem de inserção) — o port faz o mesmo via props completos;
    // a validação da data RN37 roda aqui.
    DailyMetricsAggregate::create(DailyMetricsAggregateProps {
        user_id: SessionId::parse(&user_id).map_err(|e| RepoError::new(e.to_string()))?,
        layout: parse_layout(&layout)?,
        date,
        sessions_completed: Some(sessions_completed),
        total_active_ms: Some(total_active_ms),
        total_gross_chars: Some(total_gross_chars),
        total_correct_chars: Some(total_correct_chars),
        total_errors: Some(total_errors),
        total_latency_ms: Some(total_latency_ms),
        total_latency_samples: Some(total_latency_samples),
        keys_practiced: Some(keys_practiced),
        key_counts: Some(key_counts),
    })
    .map_err(|e| RepoError::new(e.to_string()))
}

fn query_aggregates(
    conn: &Connection,
    where_sql: &str,
    filters: &[&str],
    args: impl rusqlite::Params,
    order_by: &str,
) -> Result<Vec<DailyMetricsAggregate>, RepoError> {
    let where_clause = if filters.is_empty() {
        where_sql.to_string()
    } else {
        format!("{where_sql} AND {}", filters.join(" AND "))
    };
    let sql = format!(
        "SELECT {COLUMNS} FROM daily_metrics_aggregate WHERE {where_clause} ORDER BY {order_by}"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| RepoError::new(format!("daily_metrics_aggregate: preparar consulta ({e})")))?;
    let rows = stmt
        .query_map(args, |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, f64>(8)?,
                row.get::<_, i64>(9)?,
                row.get::<_, String>(10)?,
                row.get::<_, String>(11)?,
            ))
        })
        .map_err(|e| RepoError::new(format!("daily_metrics_aggregate: consultar ({e})")))?;

    let mut aggregates = Vec::new();
    for row in rows {
        let (
            user_id,
            layout,
            date,
            sessions,
            active,
            gross,
            correct,
            errors,
            latency,
            samples,
            keys,
            counts,
        ) = row.map_err(|e| RepoError::new(format!("daily_metrics_aggregate: ler linha ({e})")))?;
        aggregates.push(from_row(
            user_id, layout, date, sessions, active, gross, correct, errors, latency, samples,
            keys, counts,
        )?);
    }
    Ok(aggregates)
}

pub struct SqliteDailyMetricsAggregateRepository {
    conn: SharedConnection,
}

impl SqliteDailyMetricsAggregateRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl DailyMetricsAggregateRepository for SqliteDailyMetricsAggregateRepository {
    fn find_by_key(
        &self,
        user_id: &SessionId,
        layout: Layout,
        date: &str,
    ) -> Result<Option<DailyMetricsAggregate>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut aggregates = query_aggregates(
            &conn,
            "userId = ?1",
            &["layout = ?2", "date = ?3"],
            params![user_id.value(), layout.value(), date],
            "date ASC",
        )?;
        Ok(aggregates.pop())
    }

    fn save(&self, aggregate: &DailyMetricsAggregate) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        let internal = aggregate.to_internal();
        let keys_json = to_json_text(&internal.keys, "daily_metrics_aggregate.keysPracticed")?;
        let counts_json = to_json_text(&internal.key_counts, "daily_metrics_aggregate.keyCounts")?;

        conn.execute(
            "INSERT INTO daily_metrics_aggregate (userId, layout, date, sessionsCompleted, totalActiveMs, totalGrossChars, totalCorrectChars, totalErrors, totalLatencyMs, totalLatencySamples, keysPracticed, keyCounts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(userId, layout, date) DO UPDATE SET
               sessionsCompleted = excluded.sessionsCompleted,
               totalActiveMs = excluded.totalActiveMs,
               totalGrossChars = excluded.totalGrossChars,
               totalCorrectChars = excluded.totalCorrectChars,
               totalErrors = excluded.totalErrors,
               totalLatencyMs = excluded.totalLatencyMs,
               totalLatencySamples = excluded.totalLatencySamples,
               keysPracticed = excluded.keysPracticed,
               keyCounts = excluded.keyCounts",
            params![
                internal.user_id.value(),
                internal.layout.value(),
                internal.date,
                internal.sessions_completed,
                internal.total_active_ms,
                internal.total_gross_chars,
                internal.total_correct_chars,
                internal.total_errors,
                internal.total_latency_ms,
                internal.total_latency_samples,
                keys_json,
                counts_json,
            ],
        )
        .map_err(|e| {
            RepoError::new(format!("daily_metrics_aggregate: salvar ({e})"))
        })?;
        Ok(())
    }

    fn find_by_user_between(
        &self,
        user_id: &SessionId,
        layout: Layout,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<DailyMetricsAggregate>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_aggregates(
            &conn,
            "userId = ?1",
            &["layout = ?2", "date >= ?3", "date <= ?4"],
            params![user_id.value(), layout.value(), from_date, to_date],
            "date ASC",
        )
    }

    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "DELETE FROM daily_metrics_aggregate WHERE userId = ?1",
            params![user_id.value()],
        )
        .map_err(|e| RepoError::new(format!("daily_metrics_aggregate: deletar ({e})")))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection;
    use domain::entities::{SessionMetrics, SessionMetricsProps};

    fn metrics() -> SessionMetrics {
        SessionMetrics::create(SessionMetricsProps {
            characters_typed: 100,
            correct_characters: 95,
            incorrect_characters: 5,
            corrected_errors: 0,
            final_uncorrected_errors: 5,
            accuracy: 0.95,
            gross_wpm: 40.0,
            net_wpm: 38.0,
            active_duration_ms: 60_000,
            average_latency_ms: 400.0,
        })
        .unwrap()
    }

    fn empty_aggregate(user_id: &SessionId, layout: Layout, date: &str) -> DailyMetricsAggregate {
        DailyMetricsAggregate::create(DailyMetricsAggregateProps {
            user_id: user_id.clone(),
            layout,
            date: date.to_string(),
            sessions_completed: None,
            total_active_ms: None,
            total_gross_chars: None,
            total_correct_chars: None,
            total_errors: None,
            total_latency_ms: None,
            total_latency_samples: None,
            keys_practiced: None,
            key_counts: None,
        })
        .unwrap()
    }

    #[test]
    fn rn35_merge_save_find_by_key_round_trip() {
        let conn = memory_connection();
        let repo = SqliteDailyMetricsAggregateRepository::new(conn);
        let user_id = SessionId::generate();
        let layout = Layout::create("ABNT2").unwrap();

        let merged = empty_aggregate(&user_id, layout, "2026-12-20")
            .merge(&metrics(), &["a".to_string(), "s".to_string()])
            .merge(&metrics(), &["s".to_string(), "d".to_string()]);
        repo.save(&merged).unwrap();

        let found = repo
            .find_by_key(&user_id, layout, "2026-12-20")
            .unwrap()
            .expect("encontrado");
        assert_eq!(found.sessions_completed(), 2);
        assert_eq!(found.total_gross_chars(), 200);
        assert_eq!(found.total_correct_chars(), 190);
        assert!((found.total_latency_ms() - 80_000.0).abs() < 1e-9);
        // Ordem de inserção preservada (ADR-029): a, s, d.
        assert_eq!(
            found.keys_practiced(),
            &["a".to_string(), "s".to_string(), "d".to_string()]
        );
        let counts = found.key_counts_by_key();
        assert_eq!(counts.get("s"), Some(&2));
        assert_eq!(counts.get("a"), Some(&1));
    }

    #[test]
    fn rn35_save_e_upsert_pela_pk_composta() {
        let conn = memory_connection();
        let repo = SqliteDailyMetricsAggregateRepository::new(conn);
        let user_id = SessionId::generate();
        let layout = Layout::create("ABNT2").unwrap();

        let day = empty_aggregate(&user_id, layout, "2026-12-20");
        let first = day.merge(&metrics(), &["a".to_string()]);
        repo.save(&first).unwrap();
        // Fluxo real do RN35: o caso de uso mergeia sobre o estado persistido
        // e salva de novo — upsert na PK composta, sem duplicar linha.
        let second = first.merge(&metrics(), &["s".to_string()]);
        repo.save(&second).unwrap();

        let found = repo
            .find_by_key(&user_id, layout, "2026-12-20")
            .unwrap()
            .unwrap();
        assert_eq!(found.sessions_completed(), 2);
        assert_eq!(found.keys_practiced(), &["a".to_string(), "s".to_string()]);

        let conn = lock_conn(&repo.conn);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM daily_metrics_aggregate", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 1); // upsert, não duplica
    }

    #[test]
    fn rn37_find_by_user_between_filtra_por_janela_e_ordena() {
        let conn = memory_connection();
        let repo = SqliteDailyMetricsAggregateRepository::new(conn);
        let user_id = SessionId::generate();
        let layout = Layout::create("ABNT2").unwrap();

        for date in ["2026-12-18", "2026-12-20", "2026-12-22", "2027-01-05"] {
            repo.save(
                &empty_aggregate(&user_id, layout, date).merge(&metrics(), &["a".to_string()]),
            )
            .unwrap();
        }
        // Outro layout não entra (RN11: isolamento por layout).
        let us = Layout::create("US-INTERNATIONAL").unwrap();
        repo.save(
            &empty_aggregate(&user_id, us, "2026-12-20").merge(&metrics(), &["a".to_string()]),
        )
        .unwrap();

        let between = repo
            .find_by_user_between(&user_id, layout, "2026-12-19", "2026-12-31")
            .unwrap();
        assert_eq!(between.len(), 2);
        assert_eq!(between[0].date(), "2026-12-20");
        assert_eq!(between[1].date(), "2026-12-22");
    }

    #[test]
    fn rn11_isolamento_por_usuario_e_layout() {
        let conn = memory_connection();
        let repo = SqliteDailyMetricsAggregateRepository::new(conn);
        let user_a = SessionId::generate();
        let user_b = SessionId::generate();
        let layout = Layout::create("ABNT2").unwrap();

        repo.save(&empty_aggregate(&user_a, layout, "2026-12-20"))
            .unwrap();
        repo.save(&empty_aggregate(&user_b, layout, "2026-12-20"))
            .unwrap();

        repo.delete_by_user_id(&user_a).unwrap();
        assert!(
            repo.find_by_key(&user_a, layout, "2026-12-20")
                .unwrap()
                .is_none()
        );
        assert!(
            repo.find_by_key(&user_b, layout, "2026-12-20")
                .unwrap()
                .is_some()
        );
    }
}
