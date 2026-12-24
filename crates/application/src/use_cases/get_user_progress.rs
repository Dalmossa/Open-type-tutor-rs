//! GetUserProgress + ResetProgress — port de
//! `src/application/use-cases/{GetUserProgress,ResetProgress}.ts`.
//!
//! ResetProgress (RN31): limpa o progresso para recomeçar o curso do zero,
//! **mantendo a conta (credenciais) e o activeLayout**; nível volta a 1.

use std::sync::Arc;

use domain::repositories::{
    DailyMetricsAggregateRepository, KeyMasteryTransitionRepository, KeyPerformanceRepository,
    LessonRepository, ProgressCardRepository, ProgressRepository, TypingSessionRepository,
    UserProfileRepository,
};
use domain::services::ProgressionEngine;
use domain::value_objects::SessionId;

use crate::dtos::progress::{GetUserProgressResponse, ResetProgressResponse};
use crate::error::UseCaseError;
use domain::wire::to_iso_string;

pub struct GetUserProgress {
    progress_repository: Arc<dyn ProgressRepository>,
    lesson_repository: Arc<dyn LessonRepository>,
}

impl GetUserProgress {
    pub fn new(
        progress_repository: Arc<dyn ProgressRepository>,
        lesson_repository: Arc<dyn LessonRepository>,
    ) -> Self {
        Self {
            progress_repository,
            lesson_repository,
        }
    }

    pub fn execute(&self, user_id: &str) -> Result<GetUserProgressResponse, UseCaseError> {
        let target_user_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;
        let progress = self
            .progress_repository
            .find_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;

        let Some(progress) = progress else {
            // Usuário sem progresso: defaults do contrato (nível 1, nada
            // concluído, taxa 0).
            return Ok(GetUserProgressResponse {
                current_level: 1,
                completed_lessons: 0,
                last_completed_at: None,
                current_lesson: None,
                level_completion_rate: 0.0,
            });
        };

        let available_lessons = self
            .lesson_repository
            .find_all()
            .map_err(UseCaseError::Storage)?;
        let next_lesson = ProgressionEngine::get_next_lesson(&progress, &available_lessons);
        let level_completion_rate =
            ProgressionEngine::get_level_completion_rate(&progress, &available_lessons);

        Ok(GetUserProgressResponse {
            current_level: progress.current_level(),
            completed_lessons: progress.completed_lessons(),
            last_completed_at: progress.last_completed_at().map(to_iso_string),
            current_lesson: next_lesson.map(|lesson| lesson.to_dto()),
            level_completion_rate,
        })
    }
}

pub struct ResetProgress {
    typing_session_repository: Arc<dyn TypingSessionRepository>,
    key_performance_repository: Arc<dyn KeyPerformanceRepository>,
    progress_card_repository: Arc<dyn ProgressCardRepository>,
    progress_repository: Arc<dyn ProgressRepository>,
    user_profile_repository: Arc<dyn UserProfileRepository>,
    daily_aggregate_repository: Arc<dyn DailyMetricsAggregateRepository>,
    mastery_transition_repository: Arc<dyn KeyMasteryTransitionRepository>,
}

impl ResetProgress {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        typing_session_repository: Arc<dyn TypingSessionRepository>,
        key_performance_repository: Arc<dyn KeyPerformanceRepository>,
        progress_card_repository: Arc<dyn ProgressCardRepository>,
        progress_repository: Arc<dyn ProgressRepository>,
        user_profile_repository: Arc<dyn UserProfileRepository>,
        daily_aggregate_repository: Arc<dyn DailyMetricsAggregateRepository>,
        mastery_transition_repository: Arc<dyn KeyMasteryTransitionRepository>,
    ) -> Self {
        Self {
            typing_session_repository,
            key_performance_repository,
            progress_card_repository,
            progress_repository,
            user_profile_repository,
            daily_aggregate_repository,
            mastery_transition_repository,
        }
    }

    pub fn execute(&self, user_id: &str) -> Result<ResetProgressResponse, UseCaseError> {
        let target_user_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;

        // RN17 - isolamento por userId: apaga apenas os dados do dono do token.
        self.typing_session_repository
            .delete_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;
        self.key_performance_repository
            .delete_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;
        self.progress_card_repository
            .delete_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;
        self.progress_repository
            .delete_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;
        // RN34/RN35 - dashboard (ADR-020): reset também limpa agregados e timeline.
        self.daily_aggregate_repository
            .delete_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;
        self.mastery_transition_repository
            .delete_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;

        // Mantém a conta e o layout; zera o nível curricular para 1.
        let profile = self
            .user_profile_repository
            .find_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;
        if let Some(profile) = profile.filter(|p| p.current_level() != 1) {
            let reset_profile = profile.set_level(1).map_err(UseCaseError::Validation)?;
            self.user_profile_repository
                .save(&reset_profile)
                .map_err(UseCaseError::Storage)?;
        }

        Ok(ResetProgressResponse { reset: true })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{
        FakeDailyMetricsAggregateRepository, FakeKeyMasteryTransitionRepository,
        FakeKeyPerformanceRepository, FakeProgressCardRepository, FakeProgressRepository,
        FakeTypingSessionRepository, FakeUserProfileRepository,
    };
    use chrono::{TimeZone, Utc};
    use domain::entities::{
        CreateTypingSessionProps, DailyMetricsAggregate, DailyMetricsAggregateProps,
        KeyMasteryTransition, KeyMasteryTransitionProps, KeyPerformance, KeyPerformanceProps,
        MasteryState, ProgressCard, ProgressCardProps, ProgressProps, SessionMetrics,
        SessionMetricsProps, TypingSession, UserProfile, UserProfileProps,
    };
    use domain::value_objects::{Layout, PedagogicalPhase};

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";
    const OTHER_USER_ID: &str = "550e8400-e29b-41d4-a716-446655440001";
    const LESSON_ID: &str = "550e8400-e29b-41d4-a716-446655440002";

    struct Fixture {
        sessions: Arc<FakeTypingSessionRepository>,
        key_performances: Arc<FakeKeyPerformanceRepository>,
        cards: Arc<FakeProgressCardRepository>,
        progress: Arc<FakeProgressRepository>,
        profiles: Arc<FakeUserProfileRepository>,
        aggregates: Arc<FakeDailyMetricsAggregateRepository>,
        transitions: Arc<FakeKeyMasteryTransitionRepository>,
        use_case: ResetProgress,
    }

    fn setup() -> Fixture {
        let sessions = Arc::new(FakeTypingSessionRepository::default());
        let key_performances = Arc::new(FakeKeyPerformanceRepository::default());
        let cards = Arc::new(FakeProgressCardRepository::default());
        let progress = Arc::new(FakeProgressRepository::default());
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let aggregates = Arc::new(FakeDailyMetricsAggregateRepository::default());
        let transitions = Arc::new(FakeKeyMasteryTransitionRepository::default());

        let user_id = SessionId::parse(USER_ID).unwrap();
        let other_user_id = SessionId::parse(OTHER_USER_ID).unwrap();
        let layout = Layout::create("ABNT2").unwrap();

        // Sessões (dono e outro usuário)
        sessions
            .save(&TypingSession::create(CreateTypingSessionProps {
                user_id: user_id.clone(),
                lesson_id: SessionId::parse(LESSON_ID).unwrap(),
                layout,
            }))
            .unwrap();
        sessions
            .save(&TypingSession::create(CreateTypingSessionProps {
                user_id: other_user_id.clone(),
                lesson_id: SessionId::parse(LESSON_ID).unwrap(),
                layout,
            }))
            .unwrap();

        // KeyPerformance (dono e outro usuário)
        key_performances
            .save(
                &KeyPerformance::create(KeyPerformanceProps {
                    id: None,
                    user_id: user_id.clone(),
                    logical_key: "a".to_string(),
                    layout,
                    attempts: Some(10),
                    errors: Some(4),
                    average_latency_ms: None,
                    last_practiced_at: None,
                    consecutive_mastery_sessions: None,
                    regression_sessions: None,
                    mastery_state: Some(MasteryState::Weak),
                })
                .unwrap(),
            )
            .unwrap();
        key_performances
            .save(
                &KeyPerformance::create(KeyPerformanceProps {
                    id: None,
                    user_id: other_user_id.clone(),
                    logical_key: "s".to_string(),
                    layout,
                    attempts: Some(10),
                    errors: Some(1),
                    average_latency_ms: None,
                    last_practiced_at: None,
                    consecutive_mastery_sessions: None,
                    regression_sessions: None,
                    mastery_state: Some(MasteryState::Consolidating),
                })
                .unwrap(),
            )
            .unwrap();

        // Cartão de progresso do dono
        cards
            .save(
                &ProgressCard::create(ProgressCardProps {
                    id: None,
                    user_id: user_id.clone(),
                    date: Utc.with_ymd_and_hms(2026, 9, 15, 0, 0, 0).unwrap(),
                    phase: PedagogicalPhase::create("HOME_ROW").unwrap(),
                    lesson_number: 3,
                    insecure_keys: vec![],
                    discomfort_reported: false,
                    discomfort_detail: None,
                    next_session_note: "Seguir".to_string(),
                    previous_backspace_count: 0,
                    current_backspace_count: 1,
                })
                .unwrap(),
            )
            .unwrap();

        // Progress do dono (nível 2, 15 lições)
        progress
            .save(
                &domain::entities::Progress::create(ProgressProps {
                    id: None,
                    user_id: user_id.clone(),
                    current_lesson_id: SessionId::parse(LESSON_ID).unwrap(),
                    current_level: 2,
                    completed_lessons: 15,
                    last_completed_at: Some(Utc.with_ymd_and_hms(2026, 9, 15, 0, 0, 0).unwrap()),
                })
                .unwrap(),
            )
            .unwrap();

        // Perfil do dono (layout US-INTERNATIONAL, nível 3)
        profiles.with_profile(
            UserProfile::create(UserProfileProps {
                user_id: user_id.clone(),
                active_layout: Some(Layout::create("US-INTERNATIONAL").unwrap()),
                current_level: Some(3),
                timezone: None,
            })
            .unwrap(),
        );

        // Agregado diário + timeline (dono e outro usuário)
        let session_metrics = SessionMetrics::create(SessionMetricsProps {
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
        .unwrap();
        aggregates
            .save(
                &DailyMetricsAggregate::create(DailyMetricsAggregateProps {
                    user_id: user_id.clone(),
                    layout,
                    date: "2026-09-15".to_string(),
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
                .merge(&session_metrics, &["a".to_string(), "s".to_string()]),
            )
            .unwrap();
        transitions
            .save(
                &KeyMasteryTransition::create(KeyMasteryTransitionProps {
                    user_id: user_id.clone(),
                    logical_key: "a".to_string(),
                    layout,
                    date: "2026-09-15".to_string(),
                    from: MasteryState::Learning,
                    to: MasteryState::Consolidating,
                })
                .unwrap(),
            )
            .unwrap();
        aggregates
            .save(
                &DailyMetricsAggregate::create(DailyMetricsAggregateProps {
                    user_id: other_user_id.clone(),
                    layout,
                    date: "2026-09-15".to_string(),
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
                .merge(&session_metrics, &["z".to_string()]),
            )
            .unwrap();
        transitions
            .save(
                &KeyMasteryTransition::create(KeyMasteryTransitionProps {
                    user_id: other_user_id.clone(),
                    logical_key: "z".to_string(),
                    layout,
                    date: "2026-09-15".to_string(),
                    from: MasteryState::Unknown,
                    to: MasteryState::Learning,
                })
                .unwrap(),
            )
            .unwrap();

        let use_case = ResetProgress::new(
            sessions.clone(),
            key_performances.clone(),
            cards.clone(),
            progress.clone(),
            profiles.clone(),
            aggregates.clone(),
            transitions.clone(),
        );

        Fixture {
            sessions,
            key_performances,
            cards,
            progress,
            profiles,
            aggregates,
            transitions,
            use_case,
        }
    }

    #[test]
    fn rn31_reset_apaga_todos_os_dados_do_usuario() {
        let f = setup();
        let result = f.use_case.execute(USER_ID).unwrap();
        assert!(result.reset);

        let user_id = SessionId::parse(USER_ID).unwrap();
        let layout = Layout::create("ABNT2").unwrap();
        assert!(f.sessions.find_by_user_id(&user_id).unwrap().is_empty());
        assert!(
            f.key_performances
                .find_by_user_id(&user_id)
                .unwrap()
                .is_empty()
        );
        assert!(f.cards.find_latest_by_user_id(&user_id).unwrap().is_none());
        assert!(f.progress.find_by_user_id(&user_id).unwrap().is_none());
        assert!(
            f.aggregates
                .find_by_user_between(&user_id, layout, "2026-01-01", "2026-12-31")
                .unwrap()
                .is_empty()
        );
        assert!(
            f.transitions
                .find_by_user_between(&user_id, "2026-01-01", "2026-12-31")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn rn31_reset_preserva_dados_de_outro_usuario() {
        // RN17 - isolamento por userId.
        let f = setup();
        f.use_case.execute(USER_ID).unwrap();

        let other_id = SessionId::parse(OTHER_USER_ID).unwrap();
        let layout = Layout::create("ABNT2").unwrap();
        assert_eq!(f.sessions.find_by_user_id(&other_id).unwrap().len(), 1);
        let other_keys = f.key_performances.find_by_user_id(&other_id).unwrap();
        assert_eq!(other_keys.len(), 1);
        assert_eq!(other_keys[0].logical_key(), "s");
        let other_aggregates = f
            .aggregates
            .find_by_user_between(&other_id, layout, "2026-01-01", "2026-12-31")
            .unwrap();
        assert_eq!(other_aggregates.len(), 1);
        assert_eq!(other_aggregates[0].keys_practiced(), &["z".to_string()]);
        let other_transitions = f
            .transitions
            .find_by_user_between(&other_id, "2026-01-01", "2026-12-31")
            .unwrap();
        assert_eq!(other_transitions.len(), 1);
        assert_eq!(other_transitions[0].logical_key(), "z");
    }

    #[test]
    fn rn31_reset_zera_o_nivel_preservando_o_layout() {
        let f = setup();
        f.use_case.execute(USER_ID).unwrap();

        let profile = f
            .profiles
            .find_by_user_id(&SessionId::parse(USER_ID).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(profile.current_level(), 1);
        assert_eq!(profile.active_layout().value(), "US-INTERNATIONAL");
    }

    #[test]
    fn rn31_reset_e_idempotente_para_usuario_sem_dados() {
        let f = setup();
        let result = f.use_case.execute(OTHER_USER_ID).unwrap();
        assert!(result.reset);
        assert!(
            f.profiles
                .find_by_user_id(&SessionId::parse(OTHER_USER_ID).unwrap())
                .unwrap()
                .is_none()
        );
    }
}
