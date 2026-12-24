//! PedagogicalProgressionEngine — port de
//! `src/domain/services/PedagogicalProgressionEngine.ts`.
//!
//! RN24–RN29: decide a próxima lição a partir do ProgressCard do usuário, com
//! a regra de segurança do desconforto (RN28) prioritária sobre tudo, avanço de
//! fase (RN25) e variação de exercício (RN29). Construído com o currículo
//! disponível; agrupa lições por fase e ordena por `lessonInPhase`.

use std::collections::HashMap;

use crate::entities::{Lesson, ProgressCard};
use crate::value_objects::PedagogicalPhase;

/// Motivo da decisão — espelho do union `reason` da referência (wire em
/// snake_case; o derive Serializa o DTO de resposta sem conversão intermediária).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Advance,
    Repeat,
    Vary,
    Complete,
    NoLessons,
    PauseDiscomfort,
}

impl Reason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Advance => "advance",
            Self::Repeat => "repeat",
            Self::Vary => "vary",
            Self::Complete => "complete",
            Self::NoLessons => "no_lessons",
            Self::PauseDiscomfort => "pause_discomfort",
        }
    }
}

/// Resultado de `get_next_lesson` — espelho de `NextLessonResult`.
#[derive(Debug, Clone)]
pub struct NextLessonResult<'a> {
    pub lesson: Option<&'a Lesson>,
    pub should_vary_exercise: bool,
    pub reason: Reason,
}

/// Motor de progressão pedagógica por fases.
pub struct PedagogicalProgressionEngine {
    lessons_by_phase: HashMap<PedagogicalPhase, Vec<Lesson>>,
}

impl PedagogicalProgressionEngine {
    /// Constrói o motor com o currículo disponível. Lições sem fase OU sem
    /// `lessonInPhase` ficam de fora do agrupamento (como na referência);
    /// dentro da fase, ordenação estável por `lessonInPhase`.
    pub fn new(available_lessons: Vec<Lesson>) -> Self {
        let mut map: HashMap<PedagogicalPhase, Vec<Lesson>> = HashMap::new();

        for lesson in available_lessons {
            if let (Some(phase), Some(_lesson_in_phase)) =
                (lesson.pedagogical_phase(), lesson.lesson_in_phase())
            {
                map.entry(phase).or_default().push(lesson);
            }
        }

        // Sort lessons within each phase by lessonInPhase (estável).
        for phase_lessons in map.values_mut() {
            phase_lessons.sort_by_key(|l| l.lesson_in_phase().unwrap_or(0));
        }

        Self {
            lessons_by_phase: map,
        }
    }

    /// RN25/RN26 - próxima lição a partir do cartão de progresso.
    ///
    /// Ordem das regras (paridade com a referência): fase sem lições ou lição
    /// atual inexistente ⇒ primeira da fase; desconforto ⇒ pausa (RN28, regra
    /// de segurança prioritária); pode avançar ⇒ próxima da fase ou primeira da
    /// fase seguinte (ou `complete` na última); senão ⇒ repete/vária (RN29).
    pub fn get_next_lesson(
        &self,
        progress_card: &ProgressCard,
        confirms_no_looking_at_keyboard: bool,
    ) -> NextLessonResult<'_> {
        let current_phase = progress_card.phase();
        let current_lesson_number = progress_card.lesson_number();

        let phase_lessons: &[Lesson] = self
            .lessons_by_phase
            .get(&current_phase)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        // Check if current lesson exists in this phase
        let current_lesson_index = phase_lessons
            .iter()
            .position(|l| l.lesson_in_phase() == Some(current_lesson_number));

        // If no lessons in this phase or lesson not found, try to find first lesson of phase
        if phase_lessons.is_empty() || current_lesson_index.is_none() {
            let first_lesson = phase_lessons.first();
            return NextLessonResult {
                lesson: first_lesson,
                should_vary_exercise: false,
                reason: if first_lesson.is_some() {
                    Reason::Advance
                } else {
                    Reason::NoLessons
                },
            };
        }

        let current_lesson_index =
            current_lesson_index.expect("ramo anterior já tratou índice ausente");

        // RN24/RN28 - Safety rule: discomfort takes priority over everything
        if progress_card.discomfort_reported() {
            let current_lesson = &phase_lessons[current_lesson_index];
            return NextLessonResult {
                lesson: Some(current_lesson),
                should_vary_exercise: false,
                reason: Reason::PauseDiscomfort,
            };
        }

        // Check if can advance to next lesson
        let can_advance = progress_card.can_advance(confirms_no_looking_at_keyboard);

        if can_advance {
            // Try to get next lesson in same phase
            if let Some(next_lesson_in_phase) = phase_lessons.get(current_lesson_index + 1) {
                return NextLessonResult {
                    lesson: Some(next_lesson_in_phase),
                    should_vary_exercise: false,
                    reason: Reason::Advance,
                };
            }

            // No more lessons in this phase, try next phase
            if let Some(next_phase) = current_phase.get_next() {
                let next_phase_lessons: &[Lesson] = self
                    .lessons_by_phase
                    .get(&next_phase)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let first_of_next_phase = next_phase_lessons.first();
                return NextLessonResult {
                    lesson: first_of_next_phase,
                    should_vary_exercise: false,
                    reason: if first_of_next_phase.is_some() {
                        Reason::Advance
                    } else {
                        Reason::NoLessons
                    },
                };
            }

            // No more phases - curriculum complete
            return NextLessonResult {
                lesson: None,
                should_vary_exercise: false,
                reason: Reason::Complete,
            };
        }

        // Cannot advance - check if should vary exercise (RN29). O fallback
        // "should not happen" da referência é inalcançável aqui (o índice é
        // válido neste ponto).
        let should_vary = progress_card.should_vary_exercise(confirms_no_looking_at_keyboard);
        let current_lesson = &phase_lessons[current_lesson_index];
        NextLessonResult {
            lesson: Some(current_lesson),
            should_vary_exercise: should_vary,
            reason: if should_vary {
                Reason::Vary
            } else {
                Reason::Repeat
            },
        }
    }

    /// RN24 - primeira lição de uma fase (sessão inicial).
    pub fn get_first_lesson_of_phase(&self, phase: PedagogicalPhase) -> Option<&Lesson> {
        self.lessons_by_phase.get(&phase).and_then(|v| v.first())
    }

    /// Todas as lições de uma fase (ordenadas por `lessonInPhase`).
    pub fn get_lessons_for_phase(&self, phase: PedagogicalPhase) -> &[Lesson] {
        self.lessons_by_phase
            .get(&phase)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// A fase tem lições?
    pub fn has_lessons_for_phase(&self, phase: PedagogicalPhase) -> bool {
        self.lessons_by_phase
            .get(&phase)
            .is_some_and(|v| !v.is_empty())
    }

    /// Lição específica por fase e número.
    pub fn get_lesson_by_phase_and_number(
        &self,
        phase: PedagogicalPhase,
        lesson_number: i64,
    ) -> Option<&Lesson> {
        self.get_lessons_for_phase(phase)
            .iter()
            .find(|l| l.lesson_in_phase() == Some(lesson_number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{
        LessonDifficulty, LessonProps, LessonType, ProgressCard, ProgressCardProps,
    };
    use crate::value_objects::Layout;
    use chrono::{DateTime, TimeZone, Utc};

    fn user_id() -> crate::value_objects::SessionId {
        crate::value_objects::SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn layout() -> Layout {
        Layout::create("ABNT2").unwrap()
    }

    fn lesson(id_suffix: u8, level: i64, phase: &str, lesson_in_phase: i64, title: &str) -> Lesson {
        Lesson::create(LessonProps {
            id: Some(
                crate::value_objects::SessionId::parse(&format!(
                    "{id_suffix:08}-1111-4111-8111-111111111111"
                ))
                .unwrap(),
            ),
            level,
            title: title.to_string(),
            content: "conteúdo de teste".to_string(),
            target_keys: vec!["a".to_string()],
            difficulty: LessonDifficulty::Guided,
            r#type: LessonType::Practice,
            layout: layout(),
            pedagogical_phase: Some(PedagogicalPhase::create(phase).unwrap()),
            lesson_in_phase: Some(lesson_in_phase),
        })
        .unwrap()
    }

    /// Currículo mock da referência: HOME_ROW (3), UPPER_LOWER_ROWS (2),
    /// WORD_FIXATION (1).
    fn mock_engine() -> PedagogicalProgressionEngine {
        PedagogicalProgressionEngine::new(vec![
            lesson(0x11, 1, "HOME_ROW", 1, "Lição 1: asdfg"),
            lesson(0x22, 1, "HOME_ROW", 2, "Lição 2: hjklç"),
            lesson(0x33, 1, "HOME_ROW", 3, "Lição 3: gfdsa"),
            lesson(0x44, 1, "UPPER_LOWER_ROWS", 1, "Lição 1: qwert"),
            lesson(0x55, 1, "UPPER_LOWER_ROWS", 2, "Lição 2: yuiop"),
            lesson(0x66, 2, "WORD_FIXATION", 1, "Lição 1: assa sala"),
        ])
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn card(
        phase: &str,
        lesson_number: i64,
        previous: i64,
        current: i64,
        discomfort: bool,
    ) -> ProgressCard {
        ProgressCard::create(ProgressCardProps {
            id: None,
            user_id: user_id(),
            date: now(),
            phase: PedagogicalPhase::create(phase).unwrap(),
            lesson_number,
            insecure_keys: vec![],
            discomfort_reported: discomfort,
            discomfort_detail: if discomfort {
                Some("Dor no pulso".to_string())
            } else {
                None
            },
            next_session_note: "teste".to_string(),
            previous_backspace_count: previous,
            current_backspace_count: current,
        })
        .unwrap()
    }

    #[test]
    fn rn26_deve_avancar_para_proxima_licao_quando_condicoes_atendidas() {
        let engine = mock_engine();
        let card = card("HOME_ROW", 1, 10, 5, false);

        let result = engine.get_next_lesson(&card, true);

        assert_eq!(result.reason, Reason::Advance);
        assert!(result.lesson.is_some());
        assert_eq!(result.lesson.unwrap().lesson_in_phase(), Some(2));
        assert!(!result.should_vary_exercise);
    }

    #[test]
    fn rn26_deve_variar_quando_backspaces_aumentaram() {
        // Condição A falha (10 > 5): shouldVaryExercise = !(A && C) = true.
        let engine = mock_engine();
        let card = card("HOME_ROW", 1, 5, 10, false);

        let result = engine.get_next_lesson(&card, true);

        assert_eq!(result.reason, Reason::Vary);
        assert_eq!(result.lesson.unwrap().lesson_in_phase(), Some(1));
        assert!(result.should_vary_exercise);
    }

    #[test]
    fn rn28_deve_pausar_por_desconforto() {
        // Regra de segurança prioritária sobre canAdvance/shouldVary.
        let engine = mock_engine();
        let card = card("HOME_ROW", 1, 10, 5, true);

        let result = engine.get_next_lesson(&card, true);

        assert_eq!(result.reason, Reason::PauseDiscomfort);
        assert!(!result.should_vary_exercise);
        assert_eq!(result.lesson.unwrap().lesson_in_phase(), Some(1));
    }

    #[test]
    fn rn26_deve_variar_quando_aluno_olha_teclado() {
        // Condição C falha: canAdvance false; shouldVary = !(A && C) = true.
        let engine = mock_engine();
        let card = card("HOME_ROW", 1, 10, 5, false);

        let result = engine.get_next_lesson(&card, false);

        assert_eq!(result.reason, Reason::Vary);
        assert!(result.should_vary_exercise);
    }

    #[test]
    fn rn25_deve_avancar_para_proxima_fase_quando_fase_acabou() {
        let engine = mock_engine();
        // Última lição de HOME_ROW (3), pode avançar.
        let card = card("HOME_ROW", 3, 10, 5, false);

        let result = engine.get_next_lesson(&card, true);

        assert_eq!(result.reason, Reason::Advance);
        let next = result.lesson.unwrap();
        assert_eq!(
            next.pedagogical_phase().unwrap().value(),
            "UPPER_LOWER_ROWS"
        );
        assert_eq!(next.lesson_in_phase(), Some(1));
    }

    #[test]
    fn rn25_deve_retornar_no_lessons_para_fase_sem_licoes() {
        let engine = mock_engine();
        // NUMERIC_KEYPAD não tem lições no mock.
        let card = card("NUMERIC_KEYPAD", 1, 10, 5, false);

        let result = engine.get_next_lesson(&card, true);

        assert_eq!(result.reason, Reason::NoLessons);
        assert!(result.lesson.is_none());
        assert!(!result.should_vary_exercise);
    }

    #[test]
    fn rn25_deve_retornar_complete_na_ultima_fase_com_ultima_licao() {
        // Currículo mínimo: só a última fase, com 1 lição, cartão na lição 1
        // e pode avançar → não há próxima na fase nem fase seguinte ⇒ complete.
        let engine = PedagogicalProgressionEngine::new(vec![lesson(
            0x77,
            1,
            "NUMERIC_KEYPAD",
            1,
            "Última lição",
        )]);
        let card = card("NUMERIC_KEYPAD", 1, 10, 5, false);

        let result = engine.get_next_lesson(&card, true);

        assert_eq!(result.reason, Reason::Complete);
        assert!(result.lesson.is_none());
    }

    #[test]
    fn rn26_deve_avancar_com_backspaces_iguais() {
        let engine = mock_engine();
        let card = card("HOME_ROW", 1, 5, 5, false);
        assert_eq!(engine.get_next_lesson(&card, true).reason, Reason::Advance);
    }

    #[test]
    fn rn26_repeat_quando_condicoes_passam_mas_deve_variar_falso() {
        // shouldVaryExercise false só acontece quando A e C passam — mas esse
        // caminho dá canAdvance true (advance). O ramo "repeat" exige A && C
        // verdadeiros e… na referência é inalcançável via canAdvance (A&&C&&B
        // false com B false = desconforto, tratado antes). Travado o
        // comportamento real: com desconforto false e A&&C verdadeiros ⇒ advance.
        let engine = mock_engine();
        let card = card("HOME_ROW", 1, 10, 5, false);
        let result = engine.get_next_lesson(&card, true);
        assert_eq!(result.reason, Reason::Advance);
        assert!(!result.should_vary_exercise);
    }

    #[test]
    fn rn24_primeira_licao_de_cada_fase() {
        let engine = mock_engine();

        let home = engine
            .get_first_lesson_of_phase(PedagogicalPhase::create("HOME_ROW").unwrap())
            .unwrap();
        assert_eq!(home.lesson_in_phase(), Some(1));
        assert_eq!(home.title(), "Lição 1: asdfg");

        let upper = engine
            .get_first_lesson_of_phase(PedagogicalPhase::create("UPPER_LOWER_ROWS").unwrap())
            .unwrap();
        assert_eq!(upper.lesson_in_phase(), Some(1));
        assert_eq!(upper.title(), "Lição 1: qwert");

        assert!(
            engine
                .get_first_lesson_of_phase(PedagogicalPhase::create("ACCENTUATION").unwrap())
                .is_none()
        );
    }

    #[test]
    fn get_lessons_for_phase_ordenadas() {
        let engine = mock_engine();
        let lessons = engine.get_lessons_for_phase(PedagogicalPhase::create("HOME_ROW").unwrap());
        assert_eq!(lessons.len(), 3);
        assert_eq!(lessons[0].lesson_in_phase(), Some(1));
        assert_eq!(lessons[1].lesson_in_phase(), Some(2));
        assert_eq!(lessons[2].lesson_in_phase(), Some(3));

        assert!(
            engine
                .get_lessons_for_phase(PedagogicalPhase::create("ACCENTUATION").unwrap())
                .is_empty()
        );
    }

    #[test]
    fn has_lessons_for_phase() {
        let engine = mock_engine();
        assert!(engine.has_lessons_for_phase(PedagogicalPhase::create("HOME_ROW").unwrap()));
        assert!(!engine.has_lessons_for_phase(PedagogicalPhase::create("ACCENTUATION").unwrap()));
    }

    #[test]
    fn get_lesson_by_phase_and_number() {
        let engine = mock_engine();
        let found =
            engine.get_lesson_by_phase_and_number(PedagogicalPhase::create("HOME_ROW").unwrap(), 2);
        assert!(found.is_some());
        assert_eq!(found.unwrap().title(), "Lição 2: hjklç");

        assert!(
            engine
                .get_lesson_by_phase_and_number(PedagogicalPhase::create("HOME_ROW").unwrap(), 99)
                .is_none()
        );
    }

    #[test]
    fn licoes_sem_fase_ou_sem_numero_ficam_fora_do_agrupamento() {
        // Paridade do groupLessonsByPhase: exige fase E lessonInPhase.
        let sem_fase = Lesson::create(LessonProps {
            id: None,
            level: 1,
            title: "Sem fase".to_string(),
            content: "x".to_string(),
            target_keys: vec!["a".to_string()],
            difficulty: LessonDifficulty::Guided,
            r#type: LessonType::Practice,
            layout: layout(),
            pedagogical_phase: None,
            lesson_in_phase: None,
        })
        .unwrap();
        let engine = PedagogicalProgressionEngine::new(vec![sem_fase]);
        assert!(!engine.has_lessons_for_phase(PedagogicalPhase::HomeRow));
    }

    #[test]
    fn reason_serializa_em_snake_case() {
        assert_eq!(Reason::PauseDiscomfort.as_str(), "pause_discomfort");
        assert_eq!(Reason::NoLessons.as_str(), "no_lessons");
    }
}
