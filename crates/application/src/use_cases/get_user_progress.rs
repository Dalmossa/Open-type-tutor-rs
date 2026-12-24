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
