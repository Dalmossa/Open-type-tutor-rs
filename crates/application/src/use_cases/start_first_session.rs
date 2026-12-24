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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dtos::progress_card::ErgonomicCheckInput;
    use crate::test_fakes::{FakeLessonRepository, FakeProgressCardRepository};
    use chrono::{DateTime, TimeZone, Utc};
    use domain::entities::{
        Lesson, LessonDifficulty, LessonProps, LessonType, ProgressCard, ProgressCardProps,
    };
    use domain::errors::DomainError;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn lesson(id_suffix: u8, phase: &str, lesson_in_phase: i64, title: &str) -> Lesson {
        Lesson::create(LessonProps {
            id: Some(
                SessionId::parse(&format!("{id_suffix:08}-1111-4111-8111-111111111111")).unwrap(),
            ),
            level: 1,
            title: title.to_string(),
            content: "conteúdo".to_string(),
            target_keys: vec!["a".to_string()],
            difficulty: LessonDifficulty::Guided,
            r#type: LessonType::Practice,
            layout: domain::value_objects::Layout::create("ABNT2").unwrap(),
            pedagogical_phase: Some(PedagogicalPhase::create(phase).unwrap()),
            lesson_in_phase: Some(lesson_in_phase),
        })
        .unwrap()
    }

    fn curriculum() -> Arc<FakeLessonRepository> {
        let lessons = Arc::new(FakeLessonRepository::default());
        lessons.with_lesson(lesson(0x01, "ERGONOMICS_SETUP", 1, "Lição 1: postura"));
        lessons.with_lesson(lesson(0x02, "HOME_ROW", 1, "Lição 1: asdfg"));
        lessons.with_lesson(lesson(0x03, "HOME_ROW", 2, "Lição 2: hjklç"));
        lessons
    }

    fn dto(ergonomic: ErgonomicCheckInput) -> StartFirstSessionDto {
        StartFirstSessionDto {
            ergonomic,
            user_id: USER_ID.to_string(),
        }
    }

    fn ok_check_in() -> ErgonomicCheckInput {
        ErgonomicCheckInput {
            seat_height_ok: true,
            lumbar_support_ok: true,
            monitor_at_eye_level: true,
            wrist_support_ok: true,
            discomfort_reported: false,
            discomfort_detail: None,
        }
    }

    fn use_case(
        cards: Arc<FakeProgressCardRepository>,
        lessons: Arc<FakeLessonRepository>,
    ) -> StartFirstSession {
        StartFirstSession::new(CheckErgonomicSafety, cards, lessons)
    }

    #[test]
    fn rn28_desconforto_propaga_como_erro_codificado() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        let use_case = use_case(cards, curriculum());
        let mut input = ok_check_in();
        input.discomfort_reported = true;
        input.discomfort_detail = Some("Formigamento no pulso".to_string());

        let err = use_case.execute(&dto(input)).unwrap_err();
        assert!(matches!(
            err,
            UseCaseError::Domain(DomainError::DiscomfortSignaled(_))
        ));
    }

    #[test]
    fn rn24_postura_inadequada_bloqueia_com_orientacao() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        let use_case = use_case(cards, curriculum());
        let mut input = ok_check_in();
        input.seat_height_ok = false;

        let result = use_case.execute(&dto(input)).unwrap();
        assert!(!result.safe);
        assert!(!result.already_started);
        assert!(result.lesson.is_none());
        assert!(result.progress_card.is_none());
        assert!(result.guidance.contains("altura da cadeira"));
    }

    #[test]
    fn rn25_primeira_sessao_libera_primeira_licao_de_ergonomics_setup() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        let use_case = use_case(cards, curriculum());

        let result = use_case.execute(&dto(ok_check_in())).unwrap();

        assert!(result.safe);
        assert!(!result.already_started);
        let lesson = result.lesson.expect("primeira lição existe");
        assert_eq!(
            lesson.pedagogical_phase.as_deref(),
            Some("ERGONOMICS_SETUP")
        );
        assert_eq!(lesson.lesson_in_phase, Some(1));
        assert!(result.progress_card.is_none());
        assert_eq!(
            result.guidance,
            "Check-in aprovado. Primeira sessão liberada."
        );
    }

    #[test]
    fn ja_comecou_devolve_proxima_licao_do_motor_pedagogico() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        // Cartão em HOME_ROW lição 1, backspaces cederam (5 ≤ 10) → avança.
        cards
            .save(
                &ProgressCard::create(ProgressCardProps {
                    id: None,
                    user_id: SessionId::parse(USER_ID).unwrap(),
                    date: now(),
                    phase: PedagogicalPhase::create("HOME_ROW").unwrap(),
                    lesson_number: 1,
                    insecure_keys: vec![],
                    discomfort_reported: false,
                    discomfort_detail: None,
                    next_session_note: "Continuar".to_string(),
                    previous_backspace_count: 10,
                    current_backspace_count: 5,
                })
                .unwrap(),
            )
            .unwrap();
        let use_case = use_case(cards, curriculum());

        let result = use_case.execute(&dto(ok_check_in())).unwrap();

        assert!(result.safe);
        assert!(result.already_started);
        let lesson = result.lesson.expect("próxima lição");
        assert_eq!(lesson.pedagogical_phase.as_deref(), Some("HOME_ROW"));
        assert_eq!(lesson.lesson_in_phase, Some(2));
        assert!(result.progress_card.is_some());
        assert_eq!(result.guidance, "Check-in já realizado anteriormente.");
    }

    #[test]
    fn sem_licao_de_ergonomics_setup_devolve_licao_nula_com_guidance_de_liberacao() {
        // Currículo sem a fase inicial: a lição é null (o fluxo continua com
        // guidance de liberação — paridade do `?? null` da referência).
        let cards = Arc::new(FakeProgressCardRepository::default());
        let lessons = Arc::new(FakeLessonRepository::default());
        lessons.with_lesson(lesson(0x02, "HOME_ROW", 1, "Lição 1: asdfg"));
        let use_case = use_case(cards, lessons);

        let result = use_case.execute(&dto(ok_check_in())).unwrap();

        assert!(result.safe);
        assert!(!result.already_started);
        assert!(result.lesson.is_none());
        assert_eq!(
            result.guidance,
            "Check-in aprovado. Primeira sessão liberada."
        );
    }
}
