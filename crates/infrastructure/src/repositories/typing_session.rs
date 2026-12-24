//! `SqliteTypingSessionRepository` — port de
//! `TypeOrmTypingSessionRepository.ts`.
//!
//! Colunas JSON (`metrics`, `keystrokes`) no formato camelCase verificado no
//! banco vivo: `metrics` = props de 10 campos (sem a flag RN22 — ela é de
//! wire, não de storage); `keystrokes` = array de eventos na ordem de inserção.
//! Ordenações da referência: `findByUserId`/`findCompletedByUserId` por
//! `id ASC`.

use domain::entities::{
    KeystrokeEvent, KeystrokeEventProps, SessionMetrics, SessionMetricsProps, SessionState,
    TypingSession, TypingSessionProps,
};
use domain::errors::RepoError;
use domain::repositories::TypingSessionRepository;
use domain::value_objects::SessionId;
use rusqlite::{Connection, params};
use serde::Deserialize;

use super::{
    ExactF64, SharedConnection, from_json_text, iso_or_null, lock_conn, parse_event_type,
    parse_iso_or_null, parse_layout, parse_session_state, to_json_text,
};

/// Linha JSON de `keystrokes` — shape `KeystrokeEventProps` (camelCase).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeystrokeRow {
    expected_key: String,
    typed_key: Option<String>,
    physical_key: String,
    logical_key: String,
    event_type: String,
    timestamp_ms: i64,
    latency_ms: Option<i64>,
    composed_character: Option<String>,
}

impl KeystrokeRow {
    fn to_entity(&self) -> Result<KeystrokeEvent, RepoError> {
        KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: self.expected_key.clone(),
            typed_key: self.typed_key.clone(),
            physical_key: self.physical_key.clone(),
            logical_key: self.logical_key.clone(),
            event_type: parse_event_type(&self.event_type)?,
            timestamp_ms: self.timestamp_ms,
            latency_ms: self.latency_ms,
            composed_character: self.composed_character.clone(),
        })
        .map_err(|e| RepoError::new(e.to_string()))
    }
}

/// Linha JSON de `metrics` — props de 10 campos (a flag RN22 é derivada na
/// reidratação, nunca armazenada — comentário da referência em
/// `SessionDTOs.ts`).
///
/// Os campos `f64` usam [`ExactF64`]: o parser default do `serde_json`
/// não é corretamente arredondado e o RN14 exige que o reload devolva o
/// mesmo corpo do submit fresco (divergência de 1 ulp apanhada pelo A/B
/// F5.2 — ver o doc de `ExactF64`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionMetricsRow {
    characters_typed: i64,
    correct_characters: i64,
    incorrect_characters: i64,
    corrected_errors: i64,
    final_uncorrected_errors: i64,
    accuracy: ExactF64,
    gross_wpm: ExactF64,
    net_wpm: ExactF64,
    active_duration_ms: i64,
    average_latency_ms: ExactF64,
}

impl SessionMetricsRow {
    fn to_entity(&self) -> Result<SessionMetrics, RepoError> {
        SessionMetrics::create(SessionMetricsProps {
            characters_typed: self.characters_typed,
            correct_characters: self.correct_characters,
            incorrect_characters: self.incorrect_characters,
            corrected_errors: self.corrected_errors,
            final_uncorrected_errors: self.final_uncorrected_errors,
            accuracy: self.accuracy.0,
            gross_wpm: self.gross_wpm.0,
            net_wpm: self.net_wpm.0,
            active_duration_ms: self.active_duration_ms,
            average_latency_ms: self.average_latency_ms.0,
        })
        .map_err(|e| RepoError::new(e.to_string()))
    }
}

/// A row tem o shape completo da tabela (11-12 colunas); o tuple É a linha.
#[allow(clippy::too_many_arguments)]
fn from_row(
    id: String,
    user_id: String,
    lesson_id: String,
    layout: String,
    state: String,
    started_at: Option<String>,
    completed_at: Option<String>,
    active_duration_ms: i64,
    metrics: Option<String>,
    keystrokes: String,
    paused_at: Option<String>,
    total_paused_duration_ms: i64,
) -> Result<TypingSession, RepoError> {
    let metrics = match metrics {
        None => None,
        Some(raw) => Some(
            from_json_text::<SessionMetricsRow>(&raw, "typing_sessions.metrics")?.to_entity()?,
        ),
    };
    let keystrokes: Vec<KeystrokeRow> = from_json_text(&keystrokes, "typing_sessions.keystrokes")?;
    let keystrokes = keystrokes
        .iter()
        .map(KeystrokeRow::to_entity)
        .collect::<Result<Vec<_>, _>>()?;

    TypingSession::reconstruct(TypingSessionProps {
        id: SessionId::parse(&id).map_err(|e| RepoError::new(e.to_string()))?,
        user_id: SessionId::parse(&user_id).map_err(|e| RepoError::new(e.to_string()))?,
        lesson_id: SessionId::parse(&lesson_id).map_err(|e| RepoError::new(e.to_string()))?,
        layout: parse_layout(&layout)?,
        state: parse_session_state(&state)?,
        started_at: parse_iso_or_null(started_at, "typing_sessions.startedAt")?,
        completed_at: parse_iso_or_null(completed_at, "typing_sessions.completedAt")?,
        active_duration_ms,
        metrics,
        keystrokes,
        paused_at: parse_iso_or_null(paused_at, "typing_sessions.pausedAt")?,
        total_paused_duration_ms,
    })
    .map_err(|e| RepoError::new(e.to_string()))
}

fn query_sessions(
    conn: &Connection,
    where_sql: &str,
    order_by: &str,
    param: &str,
) -> Result<Vec<TypingSession>, RepoError> {
    let sql = format!(
        "SELECT id, userId, lessonId, layout, state, startedAt, completedAt, activeDurationMs, metrics, keystrokes, pausedAt, totalPausedDurationMs
         FROM typing_sessions WHERE {where_sql} ORDER BY {order_by}"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| RepoError::new(format!("typing_sessions: preparar consulta ({e})")))?;
    let rows = stmt
        .query_map(params![param], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, Option<String>>(10)?,
                row.get::<_, i64>(11)?,
            ))
        })
        .map_err(|e| RepoError::new(format!("typing_sessions: consultar ({e})")))?;

    let mut sessions = Vec::new();
    for row in rows {
        let (
            id,
            user_id,
            lesson_id,
            layout,
            state,
            started,
            completed,
            duration,
            metrics,
            keystrokes,
            paused,
            total_paused,
        ) = row.map_err(|e| RepoError::new(format!("typing_sessions: ler linha ({e})")))?;
        sessions.push(from_row(
            id,
            user_id,
            lesson_id,
            layout,
            state,
            started,
            completed,
            duration,
            metrics,
            keystrokes,
            paused,
            total_paused,
        )?);
    }
    Ok(sessions)
}

pub struct SqliteTypingSessionRepository {
    conn: SharedConnection,
}

impl SqliteTypingSessionRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl TypingSessionRepository for SqliteTypingSessionRepository {
    fn save(&self, session: &TypingSession) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        let props = session.to_props();
        let metrics_json = session
            .metrics()
            .map(|metrics| to_json_text(&metrics.to_dto(), "typing_sessions.metrics"))
            .transpose()?;
        let keystrokes_json = to_json_text(session.keystrokes(), "typing_sessions.keystrokes")?;

        conn.execute(
            "INSERT INTO typing_sessions (id, userId, lessonId, layout, state, startedAt, completedAt, activeDurationMs, metrics, keystrokes, pausedAt, totalPausedDurationMs)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
               userId = excluded.userId,
               lessonId = excluded.lessonId,
               layout = excluded.layout,
               state = excluded.state,
               startedAt = excluded.startedAt,
               completedAt = excluded.completedAt,
               activeDurationMs = excluded.activeDurationMs,
               metrics = excluded.metrics,
               keystrokes = excluded.keystrokes,
               pausedAt = excluded.pausedAt,
               totalPausedDurationMs = excluded.totalPausedDurationMs",
            params![
                props.id.value(),
                props.user_id.value(),
                props.lesson_id.value(),
                props.layout.value(),
                state_wire(props.state),
                iso_or_null(props.started_at),
                iso_or_null(props.completed_at),
                props.active_duration_ms,
                metrics_json,
                keystrokes_json,
                iso_or_null(props.paused_at),
                props.total_paused_duration_ms,
            ],
        )
        .map_err(|e| RepoError::new(format!("typing_sessions: salvar ({e})")))?;
        Ok(())
    }

    fn find_by_id(&self, id: &SessionId) -> Result<Option<TypingSession>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut sessions = query_sessions(&conn, "id = ?1", "id ASC", id.value())?;
        Ok(sessions.pop())
    }

    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Vec<TypingSession>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_sessions(&conn, "userId = ?1", "id ASC", user_id.value())
    }

    fn find_completed_by_user_id(
        &self,
        user_id: &SessionId,
    ) -> Result<Vec<TypingSession>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_sessions(
            &conn,
            "userId = ?1 AND state = 'COMPLETED'",
            "id ASC",
            user_id.value(),
        )
    }

    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "DELETE FROM typing_sessions WHERE userId = ?1",
            params![user_id.value()],
        )
        .map_err(|e| RepoError::new(format!("typing_sessions: deletar ({e})")))?;
        Ok(())
    }
}

/// `SessionState` → string de wire (mesmos nomes do `Serialize` do enum).
fn state_wire(state: SessionState) -> &'static str {
    match state {
        SessionState::Idle => "IDLE",
        SessionState::Running => "RUNNING",
        SessionState::Paused => "PAUSED",
        SessionState::Completed => "COMPLETED",
        SessionState::Abandoned => "ABANDONED",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection;
    use chrono::{DateTime, TimeZone, Utc};
    use domain::entities::{
        CreateTypingSessionProps, EventType, SessionMetrics, SessionMetricsProps,
    };
    use domain::value_objects::Layout;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn running_session(user_id: &SessionId) -> TypingSession {
        TypingSession::create(CreateTypingSessionProps {
            user_id: user_id.clone(),
            lesson_id: SessionId::generate(),
            layout: Layout::create("ABNT2").unwrap(),
        })
        .start(now())
        .unwrap()
    }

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

    #[test]
    fn rn14_save_e_find_round_trip_com_metricas_e_keystrokes() {
        let conn = memory_connection();
        let repo = SqliteTypingSessionRepository::new(conn);
        let user_id = SessionId::generate();
        let mut session = running_session(&user_id);
        session = session
            .add_keystroke(
                KeystrokeEvent::create(KeystrokeEventProps {
                    expected_key: "f".to_string(),
                    typed_key: Some("f".to_string()),
                    physical_key: "f".to_string(),
                    logical_key: "f".to_string(),
                    event_type: EventType::Correct,
                    timestamp_ms: 204_224_902,
                    latency_ms: None,
                    composed_character: None,
                })
                .unwrap(),
            )
            .unwrap();
        let completed = session
            .complete(metrics(), now() + chrono::Duration::seconds(60))
            .unwrap();

        repo.save(&completed).unwrap();
        let found = repo
            .find_by_id(completed.id())
            .unwrap()
            .expect("encontrada");

        assert_eq!(found.state(), SessionState::Completed);
        assert_eq!(found.keystrokes().len(), 1);
        assert_eq!(found.keystrokes()[0].timestamp_ms(), 204_224_902);
        assert!(found.keystrokes()[0].latency_ms().is_none());
        let found_metrics = found.metrics().expect("métricas");
        assert_eq!(found_metrics.characters_typed(), 100);
        assert!((found_metrics.accuracy() - 0.95).abs() < 1e-12);
        assert!((found_metrics.average_latency_ms() - 400.0).abs() < 1e-12);
        assert_eq!(found.active_duration_ms(), completed.active_duration_ms());
        assert_eq!(found.completed_at(), completed.completed_at());
    }

    #[test]
    fn rn14_reload_preserva_f64_de_17_digitos_bit_a_bit() {
        // Regressão do bug apanhado pelo A/B (F5.2): o parser default do
        // `serde_json` não é corretamente arredondado — `745/6` serializa
        // como `124.16666666666667` (17 dígitos) e o reload caía 1 ulp
        // acima, fazendo o re-submit (RN14) devolver corpo diferente do
        // submit fresco. `ExactF64` + `arbitrary_precision` travam o bit
        // pattern no round-trip.
        let average = 745.0f64 / 6.0; // 124.16666666666667…
        let session_metrics = SessionMetrics::create(SessionMetricsProps {
            characters_typed: 6,
            correct_characters: 5,
            incorrect_characters: 1,
            corrected_errors: 1,
            final_uncorrected_errors: 0,
            accuracy: 5.0 / 6.0,
            gross_wpm: 23.0,
            net_wpm: 23.0,
            active_duration_ms: 3_102,
            average_latency_ms: average,
        })
        .unwrap();

        let conn = memory_connection();
        let repo = SqliteTypingSessionRepository::new(conn);
        let user_id = SessionId::generate();
        let completed = running_session(&user_id)
            .complete(session_metrics, now() + chrono::Duration::seconds(60))
            .unwrap();

        repo.save(&completed).unwrap();
        let found = repo
            .find_by_id(completed.id())
            .unwrap()
            .expect("encontrada");
        let reloaded = found.metrics().expect("métricas");

        // Bit a bit — não é `abs diff < epsilon`: o contrato RN14 é corpo
        // idêntico, e 1 ulp já é divergência de wire.
        assert_eq!(
            reloaded.average_latency_ms().to_bits(),
            average.to_bits(),
            "averageLatencyMs mudou de bit pattern no reload"
        );
        assert_eq!(
            reloaded.accuracy().to_bits(),
            (5.0f64 / 6.0).to_bits(),
            "accuracy mudou de bit pattern no reload"
        );

        // E o texto persistido é o canônico do JS (17 dígitos, sem ulp).
        let raw: String = {
            let conn = lock_conn(&repo.conn);
            conn.query_row(
                "SELECT metrics FROM typing_sessions WHERE id = ?1",
                rusqlite::params![completed.id().value()],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert!(
            raw.contains("\"averageLatencyMs\":124.16666666666667"),
            "texto persistido fora do padrão JS: {raw}"
        );
    }

    #[test]
    fn rn14_metrics_json_sem_a_flag_rn22() {
        // O storage grava as props de 10 campos; a flag `insufficientData` é
        // de wire (resposta), nunca de banco — comentário da referência.
        let conn = memory_connection();
        let repo = SqliteTypingSessionRepository::new(conn);
        let user_id = SessionId::generate();
        let session = running_session(&user_id);
        let completed = session.complete(metrics(), now()).unwrap();
        repo.save(&completed).unwrap();

        let raw: String = {
            let conn = lock_conn(&repo.conn);
            conn.query_row(
                "SELECT metrics FROM typing_sessions WHERE id = ?1",
                params![completed.id().value()],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert!(
            !raw.contains("insufficientData"),
            "flag não pode ser persistida: {raw}"
        );
        assert!(raw.contains("\"charactersTyped\":100"));
        assert!(raw.contains("\"averageLatencyMs\":400"));
    }

    #[test]
    fn rn31_find_by_user_id_ordena_por_id_e_completes_filtra() {
        let conn = memory_connection();
        let repo = SqliteTypingSessionRepository::new(conn);
        let user_id = SessionId::generate();

        let s1 = running_session(&user_id);
        let s2 = running_session(&user_id)
            .complete(metrics(), now())
            .unwrap();
        let s3 = running_session(&user_id).abandon(now()).unwrap();
        repo.save(&s1).unwrap();
        repo.save(&s2).unwrap();
        repo.save(&s3).unwrap();

        let all = repo.find_by_user_id(&user_id).unwrap();
        assert_eq!(all.len(), 3);

        let completed = repo.find_completed_by_user_id(&user_id).unwrap();
        assert_eq!(completed.len(), 1);
        assert!(completed[0].id().equals(s2.id()));
    }

    #[test]
    fn rn17_delete_by_user_id_isola_por_usuario() {
        let conn = memory_connection();
        let repo = SqliteTypingSessionRepository::new(conn);
        let user_a = SessionId::generate();
        let user_b = SessionId::generate();
        repo.save(&running_session(&user_a)).unwrap();
        repo.save(&running_session(&user_b)).unwrap();

        repo.delete_by_user_id(&user_a).unwrap();
        assert!(repo.find_by_user_id(&user_a).unwrap().is_empty());
        assert_eq!(repo.find_by_user_id(&user_b).unwrap().len(), 1);
    }
}
