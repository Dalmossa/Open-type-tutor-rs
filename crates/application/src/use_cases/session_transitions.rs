//! PauseTypingSession / ResumeTypingSession / AbandonTypingSession — port de
//! `src/application/use-cases/{Pause,Resume,Abandon}TypingSession.ts`.
//!
//! Os três comandos têm o mesmo esqueleto (a referência os duplica):
//! busca → `SessionNotFound` → posse (RN16/RN17) → transição de domínio
//! (falha vira `InvalidSessionTransition` codificado) → salva → responde
//! `{sessionId, state}`.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::errors::DomainError;
use domain::repositories::TypingSessionRepository;
use domain::value_objects::SessionId;

use crate::dtos::session::{SessionCommandDto, SessionCommandResponse};
use crate::error::UseCaseError;
use crate::services::{SessionTransition, apply_session_transition, assert_session_owner};

macro_rules! session_transition_use_case {
    ($name:ident, $transition:ident) => {
        pub struct $name {
            session_repository: Arc<dyn TypingSessionRepository>,
        }

        impl $name {
            pub fn new(session_repository: Arc<dyn TypingSessionRepository>) -> Self {
                Self { session_repository }
            }

            pub fn execute(
                &self,
                dto: &SessionCommandDto,
                now: DateTime<Utc>,
            ) -> Result<SessionCommandResponse, UseCaseError> {
                let session_id =
                    SessionId::parse(&dto.session_id).map_err(UseCaseError::Validation)?;
                let auth_user_id =
                    SessionId::parse(&dto.user_id).map_err(UseCaseError::Validation)?;

                let session = self
                    .session_repository
                    .find_by_id(&session_id)
                    .map_err(UseCaseError::Storage)?
                    .ok_or_else(|| {
                        UseCaseError::Domain(DomainError::SessionNotFound(
                            "Sessão não encontrada".to_string(),
                        ))
                    })?;

                assert_session_owner(&session, &auth_user_id)?;

                let updated =
                    apply_session_transition(&session, SessionTransition::$transition, now)?;
                self.session_repository
                    .save(&updated)
                    .map_err(UseCaseError::Storage)?;

                Ok(SessionCommandResponse {
                    session_id: updated.id().value().to_string(),
                    state: updated.state(),
                })
            }
        }
    };
}

session_transition_use_case!(PauseTypingSession, Pause);
session_transition_use_case!(ResumeTypingSession, Resume);
session_transition_use_case!(AbandonTypingSession, Abandon);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{FakeTypingSessionRepository, running_session, session_for};
    use chrono::TimeZone;
    use domain::entities::TypingSession;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";
    const OTHER_USER_ID: &str = "550e8400-e29b-41d4-a716-446655440001";
    const LESSON_ID: &str = "550e8400-e29b-41d4-a716-446655440010";
    const UNKNOWN_ID: &str = "550e8400-e29b-41d4-a716-446655440099";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn dto(user_id: &str, session_id: &str) -> SessionCommandDto {
        SessionCommandDto {
            user_id: user_id.to_string(),
            session_id: session_id.to_string(),
        }
    }

    fn saved_running(repo: &Arc<FakeTypingSessionRepository>, user_id: &str) -> TypingSession {
        let session = running_session(user_id, LESSON_ID, now());
        repo.save(&session).unwrap();
        session
    }

    #[test]
    fn pause_deve_pausar_sessao_running() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        let session = saved_running(&repo, USER_ID);
        let use_case = PauseTypingSession::new(repo.clone());

        let result = use_case
            .execute(&dto(USER_ID, session.id().value()), now())
            .unwrap();

        assert_eq!(result.state, domain::entities::SessionState::Paused);
        let saved = repo.find_by_id(session.id()).unwrap().unwrap();
        assert_eq!(saved.state(), domain::entities::SessionState::Paused);
    }

    #[test]
    fn rn16_rn17_pause_deve_rejeitar_sessao_de_outro_usuario() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        let session = saved_running(&repo, OTHER_USER_ID);
        let use_case = PauseTypingSession::new(repo.clone());

        let err = use_case
            .execute(&dto(USER_ID, session.id().value()), now())
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::SessionNotOwned(message)) => {
                assert_eq!(message, "Sessão não pertence ao usuário autenticado");
            }
            other => panic!("esperava SessionNotOwned, veio: {other:?}"),
        }
    }

    #[test]
    fn pause_deve_lancar_session_not_found() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        let use_case = PauseTypingSession::new(repo.clone());
        let err = use_case
            .execute(&dto(USER_ID, UNKNOWN_ID), now())
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::SessionNotFound(message)) => {
                assert_eq!(message, "Sessão não encontrada");
            }
            other => panic!("esperava SessionNotFound, veio: {other:?}"),
        }
    }

    #[test]
    fn pause_deve_lancar_invalid_session_transition_para_idle() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        let idle = session_for(USER_ID, LESSON_ID);
        repo.save(&idle).unwrap();
        let use_case = PauseTypingSession::new(repo.clone());

        let err = use_case
            .execute(&dto(USER_ID, idle.id().value()), now())
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::InvalidSessionTransition(message)) => {
                assert_eq!(message, "Transição inválida");
            }
            other => panic!("esperava InvalidSessionTransition, veio: {other:?}"),
        }
    }

    #[test]
    fn resume_deve_retomar_sessao_paused() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        let session = saved_running(&repo, USER_ID).pause(now()).unwrap();
        repo.save(&session).unwrap();
        let use_case = ResumeTypingSession::new(repo.clone());

        let result = use_case
            .execute(&dto(USER_ID, session.id().value()), now())
            .unwrap();
        assert_eq!(result.state, domain::entities::SessionState::Running);
    }

    #[test]
    fn rn16_rn17_resume_deve_rejeitar_sessao_de_outro_usuario() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        let session = saved_running(&repo, OTHER_USER_ID).pause(now()).unwrap();
        repo.save(&session).unwrap();
        let use_case = ResumeTypingSession::new(repo.clone());

        let err = use_case
            .execute(&dto(USER_ID, session.id().value()), now())
            .unwrap_err();
        assert!(matches!(
            err,
            UseCaseError::Domain(DomainError::SessionNotOwned(_))
        ));
    }

    #[test]
    fn resume_deve_lancar_invalid_session_transition_para_running() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        let session = saved_running(&repo, USER_ID);
        let use_case = ResumeTypingSession::new(repo.clone());
        let err = use_case
            .execute(&dto(USER_ID, session.id().value()), now())
            .unwrap_err();
        assert!(matches!(
            err,
            UseCaseError::Domain(DomainError::InvalidSessionTransition(_))
        ));
    }

    #[test]
    fn abandon_deve_abandonar_sessao_running() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        let session = saved_running(&repo, USER_ID);
        let use_case = AbandonTypingSession::new(repo.clone());

        let result = use_case
            .execute(&dto(USER_ID, session.id().value()), now())
            .unwrap();
        assert_eq!(result.state, domain::entities::SessionState::Abandoned);
    }

    #[test]
    fn rn16_rn17_abandon_deve_rejeitar_sessao_de_outro_usuario() {
        let repo = Arc::new(FakeTypingSessionRepository::default());
        let session = saved_running(&repo, OTHER_USER_ID);
        let use_case = AbandonTypingSession::new(repo.clone());
        let err = use_case
            .execute(&dto(USER_ID, session.id().value()), now())
            .unwrap_err();
        assert!(matches!(
            err,
            UseCaseError::Domain(DomainError::SessionNotOwned(_))
        ));
    }
}
