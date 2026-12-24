//! SubmitProgressCard — port de
//! `src/application/use-cases/SubmitProgressCard.ts`.
//!
//! RN27: registra o cartão de progresso persistido entre sessões.
//! RN26/RN26(d): a fronteira do currículo só avança quando a sessão foi
//! concluída **na lição da fronteira** (a que o motor entregaria para praticar
//! agora) e o critério de avanço (backspaces ≤ tentativa anterior, sem
//! desconforto) é atingido novamente.
//!
//! Clock: o `buildCard` da referência usa `new Date()` — `now` é parâmetro de
//! `execute` (ADR-029).

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::entities::{ProgressCard, ProgressCardProps};
use domain::errors::DomainError;
use domain::repositories::{LessonRepository, ProgressCardRepository};
use domain::services::PedagogicalProgressionEngine;
use domain::value_objects::{PedagogicalPhase, SessionId};

use crate::dtos::pedagogical::{SubmitProgressCardDto, SubmitProgressCardResponse};
use crate::error::UseCaseError;

pub struct SubmitProgressCard {
    progress_card_repository: Arc<dyn ProgressCardRepository>,
    lesson_repository: Arc<dyn LessonRepository>,
}

impl SubmitProgressCard {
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
        dto: &SubmitProgressCardDto,
        now: DateTime<Utc>,
    ) -> Result<SubmitProgressCardResponse, UseCaseError> {
        let user_id = SessionId::parse(&dto.user_id).map_err(UseCaseError::Validation)?;
        let lesson_id = SessionId::parse(&dto.lesson_id).map_err(UseCaseError::Validation)?;

        let lesson = self
            .lesson_repository
            .find_by_id(&lesson_id)
            .map_err(UseCaseError::Storage)?
            .ok_or_else(|| {
                UseCaseError::Domain(DomainError::LessonNotFound(
                    "Lição não encontrada".to_string(),
                ))
            })?;

        let latest = self
            .progress_card_repository
            .find_latest_by_user_id(&user_id)
            .map_err(UseCaseError::Storage)?;
        let engine = PedagogicalProgressionEngine::new(
            self.lesson_repository
                .find_all()
                .map_err(UseCaseError::Storage)?,
        );
        let frontier_lesson = Self::frontier_lesson(&engine, latest.as_ref());

        // A fronteira não confere: devolve o cartão atual sem salvar (a
        // sessão não foi na lição esperada — RN26(d)).
        let Some(frontier) = frontier_lesson else {
            return Ok(SubmitProgressCardResponse {
                progress_card: latest.map(|card| card.to_dto()),
                advanced: false,
            });
        };
        if !frontier.id().equals(lesson.id()) {
            return Ok(SubmitProgressCardResponse {
                progress_card: latest.map(|card| card.to_dto()),
                advanced: false,
            });
        }

        // Sem cartão anterior: nasce o primeiro (fase/lição da fronteira).
        let Some(latest) = latest else {
            let first_lesson = engine.get_first_lesson_of_phase(PedagogicalPhase::ErgonomicsSetup);
            let card = Self::build_card(
                &user_id,
                first_lesson
                    .and_then(|lesson| lesson.pedagogical_phase())
                    .unwrap_or(PedagogicalPhase::ErgonomicsSetup),
                first_lesson
                    .and_then(|lesson| lesson.lesson_in_phase())
                    .unwrap_or(1),
                0,
                dto,
                now,
            )?;
            self.progress_card_repository
                .save(&card)
                .map_err(UseCaseError::Storage)?;
            return Ok(SubmitProgressCardResponse {
                progress_card: Some(card.to_dto()),
                advanced: true,
            });
        };

        // Candidato: repetição da lição com os dados da sessão.
        let candidate = latest
            .repeat_lesson(
                dto.current_backspace_count,
                dto.insecure_keys.clone(),
                dto.discomfort_reported,
                dto.discomfort_detail.clone(),
                dto.next_session_note.clone(),
                now,
            )
            .map_err(UseCaseError::Validation)?;

        let mut card = candidate;
        let mut advanced = false;
        if !dto.discomfort_reported && card.can_advance(true) {
            let next = engine.get_next_lesson(&card, true);
            if next.reason == domain::services::Reason::Advance
                && let Some(next_lesson) = next.lesson
                && let Some(phase) = next_lesson.pedagogical_phase()
            {
                card = Self::build_card(
                    &user_id,
                    phase,
                    next_lesson
                        .lesson_in_phase()
                        .unwrap_or(card.lesson_number()),
                    latest.current_backspace_count(),
                    dto,
                    now,
                )?;
                advanced = true;
            }
        }

        self.progress_card_repository
            .save(&card)
            .map_err(UseCaseError::Storage)?;

        Ok(SubmitProgressCardResponse {
            progress_card: Some(card.to_dto()),
            advanced,
        })
    }

    /// RN26(d) - Lição atual da fronteira: que o motor entregaria para
    /// praticar agora (seguinte ao cartão mais recente; ou a própria lição do
    /// cartão quando repetição/currículo completo; ou a primeira lição sem
    /// cartão).
    fn frontier_lesson(
        engine: &PedagogicalProgressionEngine,
        latest: Option<&ProgressCard>,
    ) -> Option<domain::entities::Lesson> {
        let Some(latest) = latest else {
            return engine
                .get_first_lesson_of_phase(PedagogicalPhase::ErgonomicsSetup)
                .cloned();
        };
        let next = engine.get_next_lesson(latest, true);
        if next.lesson.is_some() {
            return next.lesson.cloned();
        }
        engine
            .get_lesson_by_phase_and_number(latest.phase(), latest.lesson_number())
            .cloned()
    }

    #[allow(clippy::too_many_arguments)]
    fn build_card(
        user_id: &SessionId,
        phase: PedagogicalPhase,
        lesson_number: i64,
        previous_backspace_count: i64,
        dto: &SubmitProgressCardDto,
        now: DateTime<Utc>,
    ) -> Result<ProgressCard, UseCaseError> {
        ProgressCard::create(ProgressCardProps {
            id: None,
            user_id: user_id.clone(),
            date: now,
            phase,
            lesson_number,
            insecure_keys: dto.insecure_keys.clone(),
            discomfort_reported: dto.discomfort_reported,
            discomfort_detail: dto.discomfort_detail.clone(),
            next_session_note: dto.next_session_note.clone(),
            previous_backspace_count,
            current_backspace_count: dto.current_backspace_count,
        })
        .map_err(UseCaseError::Validation)
    }
}
