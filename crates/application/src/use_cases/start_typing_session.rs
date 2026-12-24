//! StartTypingSession — port de
//! `src/application/use-cases/StartTypingSession.ts`.
//!
//! PRD §9 + RN33: cria a sessão RUNNING. A lição em curso nunca é
//! interrompida — a política de pausa vale ao **criar a próxima** sessão
//! (`BreakRequired` quando o bloco de 15min estourou e a pausa de 3min não
//! completou; novo bloco quando a pausa foi cumprida).

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::entities::{
    CreateTypingSessionProps, PracticePacingState, PracticePacingStateProps, TypingSession,
    default_pacing_params,
};
use domain::errors::DomainError;
use domain::repositories::{
    AdminSettingsRepository, LessonRepository, PracticePacingRepository, TypingSessionRepository,
    UserProfileRepository,
};
use domain::value_objects::SessionId;

use crate::dtos::session::{SessionCommandResponse, StartTypingSessionDto};
use crate::error::UseCaseError;

pub struct StartTypingSession {
    session_repository: Arc<dyn TypingSessionRepository>,
    lesson_repository: Arc<dyn LessonRepository>,
    profile_repository: Arc<dyn UserProfileRepository>,
    pacing_repository: Arc<dyn PracticePacingRepository>,
    admin_settings_repository: Arc<dyn AdminSettingsRepository>,
}

impl StartTypingSession {
    pub fn new(
        session_repository: Arc<dyn TypingSessionRepository>,
        lesson_repository: Arc<dyn LessonRepository>,
        profile_repository: Arc<dyn UserProfileRepository>,
        pacing_repository: Arc<dyn PracticePacingRepository>,
        admin_settings_repository: Arc<dyn AdminSettingsRepository>,
    ) -> Self {
        Self {
            session_repository,
            lesson_repository,
            profile_repository,
            pacing_repository,
            admin_settings_repository,
        }
    }

    pub fn execute(
        &self,
        dto: &StartTypingSessionDto,
        now: DateTime<Utc>,
    ) -> Result<SessionCommandResponse, UseCaseError> {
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

        // Admin settings efetivos para o pacing (na referência, `undefined` ⇒
        // defaults de produto — mesma semântica do unwrap_or_else).
        let pacing_params = self
            .admin_settings_repository
            .find()
            .map_err(UseCaseError::Storage)?
            .map(|settings| settings.get_effective_params())
            .unwrap_or_else(default_pacing_params);

        // RN33 - a lição em curso nunca é interrompida; a pausa vale ao criar
        // a próxima sessão.
        let pacing = self
            .pacing_repository
            .find_by_user_id(&user_id)
            .map_err(UseCaseError::Storage)?
            .unwrap_or_else(|| {
                PracticePacingState::create(PracticePacingStateProps {
                    user_id: user_id.clone(),
                    accumulated_active_ms: None,
                    last_session_ended_at: None,
                    completed_lessons_since_macro_break: None,
                    macro_break_ends_at: None,
                })
                .expect("props default são válidas")
            });

        if pacing.is_break_required(now, &pacing_params) {
            return Err(UseCaseError::Domain(DomainError::BreakRequired(
                "Hora de descansar: faça uma pausa de pelo menos 3 minutos (alongue os braços, beba água e mexa as pernas) antes de iniciar a próxima lição"
                    .to_string(),
            )));
        }
        if pacing.is_new_block_eligible(now, &pacing_params) {
            let new_block = pacing
                .start_new_block(now, &pacing_params)
                .map_err(UseCaseError::Validation)?;
            self.pacing_repository
                .save(&new_block)
                .map_err(UseCaseError::Storage)?;
        }

        let profile = self
            .profile_repository
            .find_by_user_id(&user_id)
            .map_err(UseCaseError::Storage)?;
        let layout = profile
            .as_ref()
            .map(|p| p.active_layout())
            .unwrap_or_else(|| lesson.layout());

        let session = TypingSession::create(CreateTypingSessionProps {
            user_id,
            lesson_id: lesson.id().clone(),
            layout,
        })
        .start(now)
        .map_err(UseCaseError::Validation)?;

        self.session_repository
            .save(&session)
            .map_err(UseCaseError::Storage)?;

        Ok(SessionCommandResponse {
            session_id: session.id().value().to_string(),
            state: session.state(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{
        FakeAdminSettingsRepository, FakeLessonRepository, FakePracticePacingRepository,
        FakeTypingSessionRepository, FakeUserProfileRepository,
    };
    use chrono::TimeZone;
    use domain::entities::{
        Lesson, LessonDifficulty, LessonProps, LessonType, PracticePacingState,
        PracticePacingStateProps, SessionState, UserProfile, UserProfileProps,
    };
    use domain::value_objects::Layout;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";
    const LESSON_ID: &str = "550e8400-e29b-41d4-a716-446655440010";
    const UNKNOWN_ID: &str = "550e8400-e29b-41d4-a716-446655440099";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn create_lesson() -> Lesson {
        Lesson::create(LessonProps {
            id: Some(SessionId::parse(LESSON_ID).unwrap()),
            level: 1,
            title: "Lições Básicas".to_string(),
            content: "aaa bbb ccc".to_string(),
            target_keys: vec!["a".to_string(), "b".to_string(), "c".to_string()],
            difficulty: LessonDifficulty::Guided,
            r#type: LessonType::Practice,
            layout: Layout::create("ABNT2").unwrap(),
            pedagogical_phase: None,
            lesson_in_phase: None,
        })
        .unwrap()
    }

    struct Fixture {
        sessions: Arc<FakeTypingSessionRepository>,
        profiles: Arc<FakeUserProfileRepository>,
        pacing: Arc<FakePracticePacingRepository>,
        admin: Arc<FakeAdminSettingsRepository>,
        use_case: StartTypingSession,
    }

    fn setup() -> Fixture {
        let sessions = Arc::new(FakeTypingSessionRepository::default());
        let lessons = Arc::new(FakeLessonRepository::default());
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let pacing = Arc::new(FakePracticePacingRepository::default());
        let admin = Arc::new(FakeAdminSettingsRepository::default());
        lessons.with_lesson(create_lesson());
        let use_case = StartTypingSession::new(
            sessions.clone(),
            lessons.clone(),
            profiles.clone(),
            pacing.clone(),
            admin.clone(),
        );
        Fixture {
            sessions,
            profiles,
            pacing,
            admin,
            use_case,
        }
    }

    fn dto(lesson_id: &str) -> StartTypingSessionDto {
        StartTypingSessionDto {
            user_id: USER_ID.to_string(),
            lesson_id: lesson_id.to_string(),
        }
    }

    #[test]
    fn prd9_deve_criar_sessao_running_para_licao_existente() {
        let f = setup();
        let result = f.use_case.execute(&dto(LESSON_ID), now()).unwrap();

        assert_eq!(result.state, SessionState::Running);
        assert!(!result.session_id.is_empty());

        let saved = f
            .sessions
            .find_by_id(&SessionId::parse(&result.session_id).unwrap())
            .unwrap()
            .expect("sessão salva");
        assert_eq!(saved.state(), SessionState::Running);
        assert!(
            saved
                .lesson_id()
                .equals(&SessionId::parse(LESSON_ID).unwrap())
        );
    }

    #[test]
    fn deve_usar_layout_do_perfil_quando_existir() {
        let f = setup();
        f.profiles.with_profile(
            UserProfile::create(UserProfileProps {
                user_id: SessionId::parse(USER_ID).unwrap(),
                active_layout: Some(Layout::create("US-INTERNATIONAL").unwrap()),
                current_level: None,
                timezone: None,
            })
            .unwrap(),
        );

        let result = f.use_case.execute(&dto(LESSON_ID), now()).unwrap();
        let saved = f
            .sessions
            .find_by_id(&SessionId::parse(&result.session_id).unwrap())
            .unwrap()
            .unwrap();

        assert_eq!(saved.layout().value(), "US-INTERNATIONAL");
    }

    #[test]
    fn deve_usar_layout_da_licao_quando_nao_houver_perfil() {
        let f = setup();
        let result = f.use_case.execute(&dto(LESSON_ID), now()).unwrap();
        let saved = f
            .sessions
            .find_by_id(&SessionId::parse(&result.session_id).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(saved.layout().value(), "ABNT2");
    }

    #[test]
    fn deve_lancar_lesson_not_found_para_licao_inexistente() {
        let f = setup();
        let err = f.use_case.execute(&dto(UNKNOWN_ID), now()).unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::LessonNotFound(message)) => {
                assert_eq!(message, "Lição não encontrada");
            }
            other => panic!("esperava LessonNotFound, veio: {other:?}"),
        }
    }

    #[test]
    fn rn33_bloco_estourado_sem_pausa_cumprida_lança_break_required() {
        let f = setup();
        // Bloco de 15min estourado, última sessão terminou agora (pausa de
        // 3min não completou).
        let block = domain::entities::default_pacing_params().practice_block_duration_ms;
        f.pacing
            .save(
                &PracticePacingState::create(PracticePacingStateProps {
                    user_id: SessionId::parse(USER_ID).unwrap(),
                    accumulated_active_ms: Some(block),
                    last_session_ended_at: Some(now()),
                    completed_lessons_since_macro_break: None,
                    macro_break_ends_at: None,
                })
                .unwrap(),
            )
            .unwrap();

        let err = f.use_case.execute(&dto(LESSON_ID), now()).unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::BreakRequired(message)) => {
                assert!(message.contains("Hora de descansar"));
            }
            other => panic!("esperava BreakRequired, veio: {other:?}"),
        }
    }

    #[test]
    fn rn33_pausa_cumprida_inicia_novo_bloco_ao_criar_sessao() {
        let f = setup();
        let params = domain::entities::default_pacing_params();
        let break_ms = params.min_break_duration_ms;
        f.pacing
            .save(
                &PracticePacingState::create(PracticePacingStateProps {
                    user_id: SessionId::parse(USER_ID).unwrap(),
                    accumulated_active_ms: Some(params.practice_block_duration_ms),
                    last_session_ended_at: Some(now()),
                    completed_lessons_since_macro_break: None,
                    macro_break_ends_at: None,
                })
                .unwrap(),
            )
            .unwrap();

        // Cria a sessão 3min+1s depois: pausa cumprida ⇒ novo bloco.
        let later = now() + chrono::Duration::milliseconds(break_ms + 1000);
        let result = f.use_case.execute(&dto(LESSON_ID), later).unwrap();
        assert_eq!(result.state, SessionState::Running);

        let saved_pacing = f
            .pacing
            .find_by_user_id(&SessionId::parse(USER_ID).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(saved_pacing.accumulated_active_ms(), 0); // novo bloco
    }

    #[test]
    fn admin_settings_sobrescrevem_params_de_pacing() {
        let f = setup();
        // Admin desabilita macro-pausa e encurta o bloco para 1s: com 1s
        // acumulados e sessão encerrada agora, break é exigido.
        let settings =
            domain::entities::AdminSettings::create(domain::entities::AdminSettingsProps {
                macro_break_enabled: Some(true),
                macro_lessons_threshold: None,
                macro_break_duration_ms: None,
                micro_block_duration_ms: Some(1_000),
                micro_break_duration_ms: Some(180_000),
            });
        f.admin.set(Some(settings));

        f.pacing
            .save(
                &PracticePacingState::create(PracticePacingStateProps {
                    user_id: SessionId::parse(USER_ID).unwrap(),
                    accumulated_active_ms: Some(1_000),
                    last_session_ended_at: Some(now()),
                    completed_lessons_since_macro_break: None,
                    macro_break_ends_at: None,
                })
                .unwrap(),
            )
            .unwrap();

        let err = f.use_case.execute(&dto(LESSON_ID), now()).unwrap_err();
        assert!(matches!(
            err,
            UseCaseError::Domain(DomainError::BreakRequired(_))
        ));
    }
}
