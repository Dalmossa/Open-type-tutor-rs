//! GetLessonPerformance — port de
//! `src/application/use-cases/GetLessonPerformance.ts`.
//!
//! RN32: status visual por lição, calculado das sessões COMPLETED do usuário.
//! Sessões sem métricas ou com dados insuficientes (RN22) são descartadas do
//! agregado. Ordenação: `completedAt` asc para determinismo do "last";
//! chaves de lição ordenadas (o `.sort()` da referência sobre strings UUID ⇒
//! ordem byte a byte; `BTreeMap` itera ordenado por chave — paridade).

use std::collections::BTreeMap;
use std::sync::Arc;

use domain::repositories::TypingSessionRepository;
use domain::services::{LessonPerformanceInput, compute_lesson_performance_status};
use domain::value_objects::SessionId;

use crate::dtos::lesson_performance::LessonPerformanceDto;
use crate::error::UseCaseError;

/// Agregado por lição — espelho do `LessonAggregate` interno da referência.
#[derive(Debug, Clone, Copy)]
struct LessonAggregate {
    attempts: i64,
    best: f64,
    last: f64,
}

pub struct GetLessonPerformance {
    session_repository: Arc<dyn TypingSessionRepository>,
}

impl GetLessonPerformance {
    pub fn new(session_repository: Arc<dyn TypingSessionRepository>) -> Self {
        Self { session_repository }
    }

    pub fn execute(&self, user_id: &str) -> Result<Vec<LessonPerformanceDto>, UseCaseError> {
        let target_user_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;
        let sessions = self
            .session_repository
            .find_completed_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;

        let mut by_lesson: BTreeMap<String, LessonAggregate> = BTreeMap::new();
        // Ordena por completedAt para que "last" seja a sessão mais recente de
        // forma determinística (sessões sem completedAt contam como 0, como o
        // `?? 0` da referência).
        let mut ordered = sessions;
        ordered.sort_by(|a, b| {
            let a_time = a.completed_at().map(|t| t.timestamp_millis()).unwrap_or(0);
            let b_time = b.completed_at().map(|t| t.timestamp_millis()).unwrap_or(0);
            a_time.cmp(&b_time)
        });

        for session in &ordered {
            let Some(metrics) = session.metrics() else {
                continue;
            };
            if metrics.is_insufficient_data() {
                continue;
            }
            let lesson_id = session.lesson_id().value().to_string();
            let accuracy = metrics.accuracy();
            by_lesson
                .entry(lesson_id)
                .and_modify(|entry| {
                    entry.attempts += 1;
                    entry.best = entry.best.max(accuracy);
                    entry.last = accuracy;
                })
                .or_insert(LessonAggregate {
                    attempts: 1,
                    best: accuracy,
                    last: accuracy,
                });
        }

        // O `throw new Error('Agregado de lição ausente')` da referência é
        // inalcançável (as keys vêm do próprio map); BTreeMap elimina o
        // lookup opcional.
        Ok(by_lesson
            .into_iter()
            .map(|(lesson_id, aggregate)| LessonPerformanceDto {
                lesson_id,
                attempts: aggregate.attempts,
                best_accuracy: aggregate.best,
                last_accuracy: aggregate.last,
                status: compute_lesson_performance_status(&LessonPerformanceInput {
                    attempts: aggregate.attempts,
                    best_accuracy: aggregate.best,
                    last_accuracy: aggregate.last,
                }),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::FakeTypingSessionRepository;
    use chrono::{DateTime, TimeZone, Utc};
    use domain::entities::{
        CreateTypingSessionProps, SessionMetrics, SessionMetricsProps, TypingSession,
    };
    use domain::services::LessonPerformanceStatus;
    use domain::value_objects::Layout;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";
    const LESSON_A: &str = "550e8400-e29b-41d4-a716-446655440010";
    const LESSON_B: &str = "550e8400-e29b-41d4-a716-446655440011";

    fn t(seconds: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, seconds).unwrap()
    }

    fn metrics(accuracy: f64) -> SessionMetrics {
        SessionMetrics::create(SessionMetricsProps {
            characters_typed: 100,
            correct_characters: (100.0 * accuracy) as i64,
            incorrect_characters: 100 - (100.0 * accuracy) as i64,
            corrected_errors: 0,
            final_uncorrected_errors: 0,
            accuracy,
            gross_wpm: 40.0,
            net_wpm: 38.0,
            active_duration_ms: 60_000,
            average_latency_ms: 200.0,
        })
        .unwrap()
    }

    fn completed_session(
        lesson_id: &str,
        accuracy: f64,
        completed_at: DateTime<Utc>,
    ) -> TypingSession {
        let mut session = TypingSession::create(CreateTypingSessionProps {
            user_id: SessionId::parse(USER_ID).unwrap(),
            lesson_id: SessionId::parse(lesson_id).unwrap(),
            layout: Layout::create("ABNT2").unwrap(),
        });
        session = session.start(t(0)).unwrap();
        session.complete(metrics(accuracy), completed_at).unwrap()
    }

    #[test]
    fn rn32_agrega_sessoes_completes_por_licao() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        repo.save(&completed_session(LESSON_A, 0.97, t(10)))
            .unwrap();
        repo.save(&completed_session(LESSON_A, 0.50, t(20)))
            .unwrap();
        repo.save(&completed_session(LESSON_B, 0.80, t(30)))
            .unwrap();
        let use_case = GetLessonPerformance::new(repo);

        let result = use_case.execute(USER_ID).unwrap();

        // Ordenado por lessonId (byte a byte): LESSON_A < LESSON_B.
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].lesson_id, LESSON_A);
        assert_eq!(result[0].attempts, 2);
        assert!((result[0].best_accuracy - 0.97).abs() < 1e-9);
        assert!((result[0].last_accuracy - 0.50).abs() < 1e-9);
        assert_eq!(result[0].status, LessonPerformanceStatus::Mastered);
        assert_eq!(result[1].lesson_id, LESSON_B);
        assert_eq!(result[1].status, LessonPerformanceStatus::Practicing);
    }

    #[test]
    fn rn32_descarta_sessoes_insuficientes_e_sem_metricas() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        // Sessão COMPLETED com métricas insuficientes (duração < 3000).
        let mut short = TypingSession::create(CreateTypingSessionProps {
            user_id: SessionId::parse(USER_ID).unwrap(),
            lesson_id: SessionId::parse(LESSON_A).unwrap(),
            layout: Layout::create("ABNT2").unwrap(),
        });
        short = short.start(t(0)).unwrap();
        let insufficient = SessionMetrics::insufficient_data();
        short = short.complete(insufficient, t(1)).unwrap();
        repo.save(&short).unwrap();

        let use_case = GetLessonPerformance::new(repo);
        let result = use_case.execute(USER_ID).unwrap();
        assert!(result.is_empty());
    }

    #[test]
    fn rn32_primeira_tentativa_fraca_nao_e_review() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        repo.save(&completed_session(LESSON_A, 0.50, t(10)))
            .unwrap();
        let use_case = GetLessonPerformance::new(repo);

        let result = use_case.execute(USER_ID).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].status, LessonPerformanceStatus::Practicing);
    }
}
