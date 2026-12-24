//! StartFirstSession — port de
//! `src/application/use-cases/StartFirstSession.ts`.
//!
//! RN24/RN28: check-in ergonômico obrigatório antes da primeira sessão. Se já
//! há cartão de progresso, devolve a próxima lição do motor pedagógico
//! (confirma "não olha teclado" = true — paridade da referência); senão, a
//! primeira lição da fase ERGONOMICS_SETUP (RN25). Não persiste nada — é a
//! porta de entrada do fluxo.

use std::sync::Arc;

use domain::repositories::{LessonRepository, ProgressCardRepository};
use domain::services::PedagogicalProgressionEngine;
use domain::value_objects::{PedagogicalPhase, SessionId};

use crate::dtos::progress_card::{StartFirstSessionDto, StartFirstSessionResponse};
use crate::error::UseCaseError;
use crate::use_cases::check_ergonomic_safety::CheckErgonomicSafety;

pub struct StartFirstSession {
    check_ergonomic_safety: CheckErgonomicSafety,
    progress_card_repository: Arc<dyn ProgressCardRepository>,
    lesson_repository: Arc<dyn LessonRepository>,
}

impl StartFirstSession {
    pub fn new(
        check_ergonomic_safety: CheckErgonomicSafety,
        progress_card_repository: Arc<dyn ProgressCardRepository>,
        lesson_repository: Arc<dyn LessonRepository>,
    ) -> Self {
        Self {
            check_ergonomic_safety,
            progress_card_repository,
            lesson_repository,
        }
    }

    pub fn execute(
        &self,
        dto: &StartFirstSessionDto,
    ) -> Result<StartFirstSessionResponse, UseCaseError> {
        // RN24/RN28 - check-in ergonômico obrigatório antes da primeira sessão.
        // Desconforto propaga como erro codificado (DISCOMFORT_SIGNALED, 422).
        let safety = self.check_ergonomic_safety.execute(&dto.ergonomic)?;

        if !safety.safe {
            return Ok(StartFirstSessionResponse {
                safe: false,
                already_started: false,
                lesson: None,
                progress_card: None,
                guidance: safety.guidance,
            });
        }

        let user_id = SessionId::parse(&dto.user_id).map_err(UseCaseError::Validation)?;
        let engine = PedagogicalProgressionEngine::new(
            self.lesson_repository
                .find_all()
                .map_err(UseCaseError::Storage)?,
        );
        let existing = self
            .progress_card_repository
            .find_latest_by_user_id(&user_id)
            .map_err(UseCaseError::Storage)?;

        if let Some(existing) = existing {
            let next = engine.get_next_lesson(&existing, true);
            return Ok(StartFirstSessionResponse {
                safe: true,
                already_started: true,
                lesson: next.lesson.map(|lesson| lesson.to_dto()),
                progress_card: Some(existing.to_dto()),
                guidance: "Check-in já realizado anteriormente.".to_string(),
            });
        }

        // RN25 - nova jornada começa na fase ERGONOMICS_SETUP, lição 1. O
        // fallback `getAll()[0]` da referência é a própria ERGONOMICS_SETUP
        // (primeira da lista) — preservado por fidelidade, embora redundante.
        let first_lesson = engine
            .get_first_lesson_of_phase(PedagogicalPhase::ErgonomicsSetup)
            .or_else(|| {
                engine.get_first_lesson_of_phase(
                    PedagogicalPhase::ALL
                        .first()
                        .copied()
                        .unwrap_or(PedagogicalPhase::ErgonomicsSetup),
                )
            });

        Ok(StartFirstSessionResponse {
            safe: true,
            already_started: false,
            lesson: first_lesson.map(|lesson| lesson.to_dto()),
            progress_card: None,
            guidance: "Check-in aprovado. Primeira sessão liberada.".to_string(),
        })
    }
}
