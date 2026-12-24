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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{
        FakeKeyPerformanceRepository, FakeLessonRepository, FakeProgressCardRepository,
        FakeUserProfileRepository,
    };
    use chrono::{TimeZone, Utc};
    use domain::entities::{
        KeyPerformance, KeyPerformanceProps, Lesson, LessonDifficulty, LessonProps, LessonType,
        MasteryState, ProgressCard, ProgressCardProps, UserProfile, UserProfileProps,
    };
    use domain::errors::RepoError;
    use domain::repositories::NGramRepository;
    use std::collections::BTreeMap;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";

    /// Mesma geração de ids da referência: `3bab2b40-0000-4000-8000-<n:012>`.
    fn lesson_id(n: u32) -> String {
        format!("3bab2b40-0000-4000-8000-{n:012}")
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

    fn curriculum() -> Arc<FakeLessonRepository> {
        let lessons = Arc::new(FakeLessonRepository::default());
        lessons.with_lesson(create_lesson(1, "ERGONOMICS_SETUP", 1));
        lessons.with_lesson(create_lesson(2, "HOME_ROW", 1));
        lessons.with_lesson(create_lesson(3, "HOME_ROW", 2));
        lessons.with_lesson(create_lesson(79, "NUMERIC_KEYPAD", 1));
        lessons.with_lesson(create_lesson(80, "NUMERIC_KEYPAD", 2));
        lessons
    }

    fn dto(confirms: bool) -> GetNextPedagogicalLessonDto {
        GetNextPedagogicalLessonDto {
            user_id: USER_ID.to_string(),
            confirms_no_looking_at_keyboard: confirms,
        }
    }

    #[test]
    fn rn25_sem_cartao_retorna_primeira_licao_da_fase_inicial() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        let use_case = GetNextPedagogicalLesson::new(cards, curriculum());

        let result = use_case.execute(&dto(true)).unwrap();

        assert_eq!(result.reason, domain::services::Reason::Advance);
        assert!(!result.should_vary_exercise);
        let lesson = result.lesson.expect("lição inicial");
        assert_eq!(lesson.id, lesson_id(1));
        assert_eq!(
            lesson.pedagogical_phase.as_deref(),
            Some("ERGONOMICS_SETUP")
        );
        assert!(result.progress_card.is_none());
    }

    #[test]
    fn rn27_retorna_o_ultimo_cartao_do_usuario() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        cards
            .save(
                &ProgressCard::create(ProgressCardProps {
                    insecure_keys: vec!["f".to_string()],
                    ..card_props("HOME_ROW", 1, 0, 0, false)
                })
                .unwrap(),
            )
            .unwrap();
        let use_case = GetNextPedagogicalLesson::new(cards, curriculum());

        let result = use_case.execute(&dto(true)).unwrap();

        let progress_card = result.progress_card.expect("cartão");
        assert_eq!(progress_card.phase, "HOME_ROW");
        assert_eq!(progress_card.lesson_number, 1);
        assert_eq!(progress_card.insecure_keys, vec!["f"]);
    }

    fn card_props(
        phase: &str,
        lesson_number: i64,
        previous: i64,
        current: i64,
        discomfort: bool,
    ) -> ProgressCardProps {
        ProgressCardProps {
            id: None,
            user_id: SessionId::parse(USER_ID).unwrap(),
            date: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
            phase: PedagogicalPhase::create(phase).unwrap(),
            lesson_number,
            insecure_keys: vec![],
            discomfort_reported: discomfort,
            discomfort_detail: None,
            next_session_note: "ok".to_string(),
            previous_backspace_count: previous,
            current_backspace_count: current,
        }
    }

    #[test]
    fn rn26_backspaces_ce_e_sem_desconforto_avanca() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        cards
            .save(
                &ProgressCard::create(ProgressCardProps {
                    previous_backspace_count: 3,
                    current_backspace_count: 2,
                    ..card_props("ERGONOMICS_SETUP", 1, 3, 2, false)
                })
                .unwrap(),
            )
            .unwrap();
        let use_case = GetNextPedagogicalLesson::new(cards, curriculum());

        let result = use_case.execute(&dto(true)).unwrap();

        assert_eq!(result.reason, domain::services::Reason::Advance);
        let lesson = result.lesson.unwrap();
        assert_eq!(lesson.id, lesson_id(2));
        assert_eq!(lesson.pedagogical_phase.as_deref(), Some("HOME_ROW"));
    }

    #[test]
    fn rn29_backspaces_aumentados_vary_com_mesma_licao() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        cards
            .save(
                &ProgressCard::create(ProgressCardProps {
                    previous_backspace_count: 0,
                    current_backspace_count: 5,
                    ..card_props("HOME_ROW", 1, 0, 5, false)
                })
                .unwrap(),
            )
            .unwrap();
        let use_case = GetNextPedagogicalLesson::new(cards, curriculum());

        let result = use_case.execute(&dto(true)).unwrap();

        assert_eq!(result.reason, domain::services::Reason::Vary);
        assert!(result.should_vary_exercise);
        assert_eq!(result.lesson.unwrap().id, lesson_id(2));
    }

    #[test]
    fn rn28_desconforto_pause_discomfort_na_licao_atual() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        cards
            .save(&ProgressCard::create(card_props("HOME_ROW", 1, 0, 0, true)).unwrap())
            .unwrap();
        let use_case = GetNextPedagogicalLesson::new(cards, curriculum());

        let result = use_case.execute(&dto(true)).unwrap();

        assert_eq!(result.reason, domain::services::Reason::PauseDiscomfort);
        assert_eq!(result.lesson.unwrap().id, lesson_id(2));
    }

    #[test]
    fn rn30_curriculo_concluido_complete_com_licao_nula() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        cards
            .save(
                &ProgressCard::create(ProgressCardProps {
                    previous_backspace_count: 2,
                    current_backspace_count: 1,
                    ..card_props("NUMERIC_KEYPAD", 2, 2, 1, false)
                })
                .unwrap(),
            )
            .unwrap();
        let use_case = GetNextPedagogicalLesson::new(cards, curriculum());

        let result = use_case.execute(&dto(true)).unwrap();

        assert_eq!(result.reason, domain::services::Reason::Complete);
        assert!(result.lesson.is_none());
    }

    #[test]
    fn sem_licoes_no_curriculo_no_lessons() {
        let cards = Arc::new(FakeProgressCardRepository::default());
        let use_case =
            GetNextPedagogicalLesson::new(cards, Arc::new(FakeLessonRepository::default()));

        let result = use_case.execute(&dto(true)).unwrap();

        assert_eq!(result.reason, domain::services::Reason::NoLessons);
        assert!(result.lesson.is_none());
    }

    // ---- GetReinforcementLesson ----

    /// Replicata do `createMockNGramRepository` da referência.
    struct MockNGramRepository {
        ngrams: BTreeMap<String, i64>,
    }

    impl MockNGramRepository {
        fn new() -> Self {
            let mut ngrams = BTreeMap::new();
            for (seq, freq) in [
                ("a", 100),
                ("b", 50),
                ("c", 50),
                ("d", 50),
                ("e", 100),
                ("f", 30),
                ("g", 30),
                ("h", 20),
                ("i", 100),
                ("j", 20),
                ("ab", 80),
                ("de", 80),
                ("ei", 60),
                ("ar", 70),
                ("te", 70),
            ] {
                ngrams.insert(seq.to_string(), freq);
            }
            Self { ngrams }
        }
    }

    impl NGramRepository for MockNGramRepository {
        fn get_patterns(
            &self,
            _layout: Layout,
            _target_keys: &[String],
            _minimum_length: i64,
        ) -> Result<Vec<String>, RepoError> {
            Ok(vec![])
        }
        fn get_frequency(&self, sequence: &str) -> i64 {
            *self.ngrams.get(sequence).unwrap_or(&0)
        }
    }

    fn key_performance(logical_key: &str, state: MasteryState) -> KeyPerformance {
        KeyPerformance::create(KeyPerformanceProps {
            id: None,
            user_id: SessionId::parse(USER_ID).unwrap(),
            logical_key: logical_key.to_string(),
            layout: Layout::create("ABNT2").unwrap(),
            attempts: Some(10),
            errors: Some(5),
            average_latency_ms: Some(300.0),
            last_practiced_at: None,
            consecutive_mastery_sessions: None,
            regression_sessions: None,
            mastery_state: Some(state),
        })
        .unwrap()
    }

    #[test]
    fn reforco_sem_dados_usa_fallback_da_linha_guia() {
        // RN23: usuário sem KeyPerformance → teclas f,j,d,k,s,a,l,; (em
        // ordem de frequência do mock: a(100) primeiro… o fallback força a
        // sequência; o conteúdo sai das teclas-alvo quando o corpus não
        // devolve padrões).
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let kps = Arc::new(FakeKeyPerformanceRepository::default());
        let ngrams = Arc::new(MockNGramRepository::new());
        let use_case = GetReinforcementLesson::new(profiles, kps, ngrams);

        let dto = use_case.execute(USER_ID).unwrap();

        assert_eq!(dto.r#type, LessonType::Reinforcement);
        assert_eq!(dto.difficulty, LessonDifficulty::Reinforcement);
        assert!(!dto.content.is_empty());
        assert!(dto.target_keys.contains(&";".to_string()));
    }

    #[test]
    fn reforco_com_dados_resolve_teclas_por_pools() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let kps = Arc::new(FakeKeyPerformanceRepository::default());
        kps.save(&key_performance("a", MasteryState::Weak)).unwrap();
        kps.save(&key_performance("e", MasteryState::Weak)).unwrap();
        let ngrams = Arc::new(MockNGramRepository::new());
        let use_case = GetReinforcementLesson::new(profiles, kps, ngrams);

        let dto = use_case.execute(USER_ID).unwrap();

        assert_eq!(dto.r#type, LessonType::Reinforcement);
        // WEAK é o pool prioritário; 'a' e 'e' (frequência 100) entram.
        assert!(dto.target_keys.contains(&"a".to_string()));
        assert!(dto.title.contains("Lição de Reforço - Nível 1"));
    }

    #[test]
    fn reforco_usa_layout_e_nivel_do_perfil() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        profiles.with_profile(
            UserProfile::create(UserProfileProps {
                user_id: SessionId::parse(USER_ID).unwrap(),
                active_layout: Some(Layout::create("US-INTERNATIONAL").unwrap()),
                current_level: Some(4),
                timezone: None,
            })
            .unwrap(),
        );
        let kps = Arc::new(FakeKeyPerformanceRepository::default());
        let ngrams = Arc::new(MockNGramRepository::new());
        let use_case = GetReinforcementLesson::new(profiles, kps, ngrams);

        let dto = use_case.execute(USER_ID).unwrap();
        assert_eq!(dto.layout, "US-INTERNATIONAL");
        assert!(dto.title.contains("Nível 4"));
    }
}
