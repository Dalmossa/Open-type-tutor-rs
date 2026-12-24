//! GetNextPedagogicalLesson + GetReinforcementLesson — port de
//! `src/application/use-cases/{GetNextPedagogicalLesson,GetReinforcementLesson}.ts`.
//!
//! GetNextPedagogicalLesson: sem cartão de progresso, começa em
//! ERGONOMICS_SETUP lição 1 (RN25); com cartão, o motor pedagógico decide.
//! GetReinforcementLesson: RN23 — usuário sem KeyPerformance cai no fallback
//! de teclas da linha-guia (home row); com dados, o motor adaptativo resolve
//! as teclas por pools.

use std::sync::Arc;

use domain::config::AdaptiveParams;
use domain::entities::LessonDto;
use domain::repositories::{
    KeyPerformanceRepository, LessonRepository, NGramRepository, ProgressCardRepository,
    UserProfileRepository,
};
use domain::services::{AdaptiveLessonEngine, PedagogicalProgressionEngine};
use domain::value_objects::{Layout, PedagogicalPhase, SessionId};

use crate::dtos::pedagogical::{GetNextPedagogicalLessonDto, GetNextPedagogicalLessonResponse};
use crate::error::UseCaseError;

/// RN23 - teclas da linha-guia quando o usuário não tem dados de desempenho.
/// A referência mapeia os três valores de layout para a mesma lista.
const FALLBACK_HOME_ROW_KEYS: [&str; 8] = ["f", "j", "d", "k", "s", "a", "l", ";"];

pub struct GetNextPedagogicalLesson {
    progress_card_repository: Arc<dyn ProgressCardRepository>,
    lesson_repository: Arc<dyn LessonRepository>,
}

impl GetNextPedagogicalLesson {
    pub fn new(
        progress_card_repository: Arc<dyn ProgressCardRepository>,
        lesson_repository: Arc<dyn LessonRepository>,
    ) -> Self {
        Self {
            progress_card_repository,
            lesson_repository,
        }
    }

    pub fn execute(
        &self,
        dto: &GetNextPedagogicalLessonDto,
    ) -> Result<GetNextPedagogicalLessonResponse, UseCaseError> {
        let user_id = SessionId::parse(&dto.user_id).map_err(UseCaseError::Validation)?;
        let engine = PedagogicalProgressionEngine::new(
            self.lesson_repository
                .find_all()
                .map_err(UseCaseError::Storage)?,
        );
        let card = self
            .progress_card_repository
            .find_latest_by_user_id(&user_id)
            .map_err(UseCaseError::Storage)?;
        let progress_card = card.as_ref().map(|card| card.to_dto());

        let Some(card) = card else {
            // RN25 - Primeira chamada sem cartão: começa na fase
            // ERGONOMICS_SETUP, lição 1.
            return Ok(self.first_lesson(&engine));
        };

        let result = engine.get_next_lesson(&card, dto.confirms_no_looking_at_keyboard);
        Ok(GetNextPedagogicalLessonResponse {
            lesson: result.lesson.map(|lesson| lesson.to_dto()),
            should_vary_exercise: result.should_vary_exercise,
            reason: result.reason,
            progress_card,
        })
    }

    fn first_lesson(
        &self,
        engine: &PedagogicalProgressionEngine,
    ) -> GetNextPedagogicalLessonResponse {
        let first = engine.get_first_lesson_of_phase(PedagogicalPhase::ErgonomicsSetup);
        match first {
            Some(first) => GetNextPedagogicalLessonResponse {
                lesson: Some(first.to_dto()),
                should_vary_exercise: false,
                reason: domain::services::Reason::Advance,
                progress_card: None,
            },
            None => GetNextPedagogicalLessonResponse {
                lesson: None,
                should_vary_exercise: false,
                reason: domain::services::Reason::NoLessons,
                progress_card: None,
            },
        }
    }
}

pub struct GetReinforcementLesson {
    profile_repository: Arc<dyn UserProfileRepository>,
    key_performance_repository: Arc<dyn KeyPerformanceRepository>,
    n_gram_repository: Arc<dyn NGramRepository>,
}

impl GetReinforcementLesson {
    pub fn new(
        profile_repository: Arc<dyn UserProfileRepository>,
        key_performance_repository: Arc<dyn KeyPerformanceRepository>,
        n_gram_repository: Arc<dyn NGramRepository>,
    ) -> Self {
        Self {
            profile_repository,
            key_performance_repository,
            n_gram_repository,
        }
    }

    pub fn execute(&self, user_id: &str) -> Result<LessonDto, UseCaseError> {
        let target_user_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;
        let profile = self
            .profile_repository
            .find_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;
        let layout = profile
            .as_ref()
            .map(|p| p.active_layout())
            .unwrap_or(Layout::Abnt2);
        let level = profile.as_ref().map(|p| p.current_level()).unwrap_or(1);

        let key_performances = self
            .key_performance_repository
            .find_by_user_id_and_layout(&target_user_id, layout)
            .map_err(UseCaseError::Storage)?;

        let engine =
            AdaptiveLessonEngine::new(self.n_gram_repository.as_ref(), AdaptiveParams::defaults());

        let lesson = if key_performances.is_empty() {
            // RN23 Fallback - usuário sem dados: teclas da linha guia.
            let fallback_keys: Vec<String> = FALLBACK_HOME_ROW_KEYS
                .iter()
                .map(|k| k.to_string())
                .collect();
            engine
                .generate_reinforcement_lesson(&[], layout, level, Some(&fallback_keys))
                .map_err(UseCaseError::from)?
        } else {
            engine
                .generate_reinforcement_lesson(&key_performances, layout, level, None)
                .map_err(UseCaseError::from)?
        };

        Ok(lesson.to_dto())
    }
}
