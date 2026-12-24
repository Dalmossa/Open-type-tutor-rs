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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{FakeLessonRepository, FakeProgressCardRepository};
    use chrono::TimeZone;
    use domain::entities::{
        Lesson, LessonDifficulty, LessonProps, LessonType, ProgressCard, ProgressCardProps,
    };
    use domain::value_objects::Layout;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";

    /// Mesma geracão de ids da referência: `9f1d1b40-0000-4000-8000-<n:012>`.
    fn lesson_id(n: u32) -> String {
        format!("9f1d1b40-0000-4000-8000-{n:012}")
    }

    fn create_lesson(n: u32, phase: &str, lesson_in_phase: i64) -> Lesson {
        Lesson::create(LessonProps {
            id: Some(SessionId::parse(&lesson_id(n)).unwrap()),
            level: 1,
            title: format!("Lição {lesson_in_phase} — {phase}"),
            content: "asdfg jklç".to_string(),
            target_keys: vec![
                "a".to_string(),
                "s".to_string(),
                "d".to_string(),
                "f".to_string(),
            ],
            difficulty: LessonDifficulty::Guided,
            r#type: LessonType::Practice,
            layout: Layout::create("ABNT2").unwrap(),
            pedagogical_phase: Some(PedagogicalPhase::create(phase).unwrap()),
            lesson_in_phase: Some(lesson_in_phase),
        })
        .unwrap()
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    struct Fixture {
        repository: Arc<FakeProgressCardRepository>,
        use_case: SubmitProgressCard,
    }

    fn setup() -> Fixture {
        let repository = Arc::new(FakeProgressCardRepository::default());
        let lessons = Arc::new(FakeLessonRepository::default());
        lessons.with_lesson(create_lesson(1, "ERGONOMICS_SETUP", 1));
        lessons.with_lesson(create_lesson(2, "HOME_ROW", 1));
        lessons.with_lesson(create_lesson(3, "HOME_ROW", 2));
        let use_case = SubmitProgressCard::new(repository.clone(), lessons);
        Fixture {
            repository,
            use_case,
        }
    }

    fn dto(
        lesson_n: u32,
        insecure: Vec<&str>,
        discomfort: bool,
        detail: Option<&str>,
        note: &str,
        backspaces: i64,
    ) -> SubmitProgressCardDto {
        SubmitProgressCardDto {
            user_id: USER_ID.to_string(),
            lesson_id: lesson_id(lesson_n),
            insecure_keys: insecure.iter().map(|s| s.to_string()).collect(),
            discomfort_reported: discomfort,
            discomfort_detail: detail.map(|s| s.to_string()),
            next_session_note: note.to_string(),
            current_backspace_count: backspaces,
        }
    }

    #[test]
    fn rn27_sem_cartao_anterior_comeca_na_fase_inicial() {
        let f = setup();
        let result = f
            .use_case
            .execute(
                &dto(1, vec!["a"], false, None, "Lição 1 concluída", 3),
                now(),
            )
            .unwrap();

        let card = result.progress_card.expect("cartão criado");
        assert_eq!(card.phase, "ERGONOMICS_SETUP");
        assert_eq!(card.lesson_number, 1);
        assert_eq!(card.previous_backspace_count, 0);
        assert_eq!(card.current_backspace_count, 3);
        assert_eq!(card.insecure_keys, vec!["a"]);
        assert!(result.advanced);

        let saved = f
            .repository
            .find_latest_by_user_id(&SessionId::parse(USER_ID).unwrap())
            .unwrap()
            .expect("salvo");
        assert_eq!(saved.id().value(), card.id);
    }

    #[test]
    fn rn26_criterio_de_avanco_atingido_novamente_avanca_a_licao() {
        let f = setup();
        let first = f
            .use_case
            .execute(&dto(1, vec![], false, None, "Lição 1 concluída", 0), now())
            .unwrap();
        assert_eq!(first.progress_card.unwrap().phase, "ERGONOMICS_SETUP");

        let second = f
            .use_case
            .execute(&dto(2, vec![], false, None, "Lição 2 concluída", 0), now())
            .unwrap();
        let card = second.progress_card.unwrap();
        assert_eq!(card.phase, "HOME_ROW");
        assert_eq!(card.lesson_number, 1);
        assert_eq!(card.previous_backspace_count, 0);
        assert_eq!(card.current_backspace_count, 0);
        assert!(second.advanced);

        let third = f
            .use_case
            .execute(&dto(3, vec![], false, None, "Lição 3 concluída", 0), now())
            .unwrap();
        let card = third.progress_card.unwrap();
        assert_eq!(card.phase, "HOME_ROW");
        assert_eq!(card.lesson_number, 2);
        assert!(third.advanced);
    }

    #[test]
    fn rn26_backspaces_maiores_mantem_a_mesma_licao() {
        let f = setup();
        f.use_case
            .execute(&dto(1, vec![], false, None, "tentativa boa", 0), now())
            .unwrap();

        let result = f
            .use_case
            .execute(&dto(2, vec![], false, None, "tentativa ruim", 5), now())
            .unwrap();

        let card = result.progress_card.unwrap();
        assert_eq!(card.phase, "ERGONOMICS_SETUP");
        assert_eq!(card.lesson_number, 1);
        assert_eq!(card.previous_backspace_count, 0);
        assert_eq!(card.current_backspace_count, 5);
        assert!(!result.advanced);
    }

    #[test]
    fn rn27_registro_seguinte_hera_previous_backspace_count() {
        let f = setup();
        f.repository
            .save(
                &ProgressCard::create(ProgressCardProps {
                    id: None,
                    user_id: SessionId::parse(USER_ID).unwrap(),
                    date: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
                    phase: PedagogicalPhase::create("HOME_ROW").unwrap(),
                    lesson_number: 1,
                    insecure_keys: vec![],
                    discomfort_reported: false,
                    discomfort_detail: None,
                    next_session_note: "anterior".to_string(),
                    previous_backspace_count: 2,
                    current_backspace_count: 5,
                })
                .unwrap(),
            )
            .unwrap();

        let result = f
            .use_case
            .execute(&dto(2, vec![], false, None, "seguinte", 4), now())
            .unwrap();

        assert_eq!(result.progress_card.unwrap().previous_backspace_count, 5);
    }

    #[test]
    fn rn28_desconforto_relatado_fica_registrado() {
        let f = setup();
        let result = f
            .use_case
            .execute(
                &dto(1, vec![], true, Some("Dor de cabeça"), "preciso pausar", 1),
                now(),
            )
            .unwrap();

        let card = result.progress_card.unwrap();
        assert!(card.discomfort_reported);
        assert_eq!(card.discomfort_detail.as_deref(), Some("Dor de cabeça"));
    }

    #[test]
    fn rn26d_licao_de_revisao_nao_fronteira_nao_movimenta_a_fronteira() {
        let f = setup();
        f.use_case
            .execute(&dto(1, vec![], false, None, "Lição 1 concluída", 0), now())
            .unwrap();

        // Revisão da Lição 1: a fronteira já é a Lição 2 → nada avança, nada
        // é salvo (fail-closed).
        let review = f
            .use_case
            .execute(&dto(1, vec![], false, None, "Revisão da Lição 1", 0), now())
            .unwrap();
        assert!(!review.advanced);
        let card = review.progress_card.unwrap();
        assert_eq!(card.phase, "ERGONOMICS_SETUP");
        assert_eq!(card.lesson_number, 1);
        assert_eq!(f.repository.all().len(), 1);

        // A fronteira continua sendo a Lição 2.
        let frontier = f
            .use_case
            .execute(
                &dto(2, vec![], false, None, "Lição na fronteira agora", 0),
                now(),
            )
            .unwrap();
        assert!(frontier.advanced);
        assert_eq!(frontier.progress_card.unwrap().phase, "HOME_ROW");
    }

    #[test]
    fn rn26d_licao_inexistente_fail_closed() {
        let f = setup();
        f.use_case
            .execute(&dto(1, vec![], false, None, "Lição 1 concluída", 0), now())
            .unwrap();

        let err = f
            .use_case
            .execute(
                &dto(999, vec![], false, None, "lição inexistente", 0),
                now(),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            UseCaseError::Domain(DomainError::LessonNotFound(_))
        ));

        let saved = f
            .repository
            .find_latest_by_user_id(&SessionId::parse(USER_ID).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(saved.phase(), PedagogicalPhase::ErgonomicsSetup);
        assert_eq!(f.repository.all().len(), 1);
    }
}
