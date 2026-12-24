//! Serviço de comando de sessão — port de
//! `src/application/services/sessionCommand.ts`.
//!
//! `assertSessionOwner`: posse/autorização é verificada **nos casos de uso**
//! (ADR-004 da referência — o guard só extrai identidade do token).
//! `applySessionTransition`: converge a falha da transição de domínio
//! (`ValidationError` cru) para o erro **codificado**
//! `InvalidSessionTransition` (400 no catálogo) — o `catch { throw
//! InvalidSessionTransitionError }` da referência.

use chrono::{DateTime, Utc};
use domain::entities::TypingSession;
use domain::errors::DomainError;
use domain::value_objects::SessionId;

/// RN16/RN17 — a sessão pertence ao usuário autenticado?
pub fn assert_session_owner(
    session: &TypingSession,
    auth_user_id: &SessionId,
) -> Result<(), DomainError> {
    if !session.user_id().equals(auth_user_id) {
        return Err(DomainError::SessionNotOwned(
            "Sessão não pertence ao usuário autenticado".to_string(),
        ));
    }
    Ok(())
}

/// Transições expostas pelos comandos de sessão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionTransition {
    Pause,
    Resume,
    Abandon,
}

/// Aplica a transição de sessão; falha de estado vira erro codificado
/// (`INVALID_SESSION_TRANSITION`, 400), como no `applySessionTransition` da
/// referência. Clock injetado (ADR-029).
pub fn apply_session_transition(
    session: &TypingSession,
    transition: SessionTransition,
    now: DateTime<Utc>,
) -> Result<TypingSession, DomainError> {
    let result = match transition {
        SessionTransition::Pause => session.pause(now),
        SessionTransition::Resume => session.resume(now),
        SessionTransition::Abandon => session.abandon(now),
    };
    result.map_err(|_| DomainError::InvalidSessionTransition("Transição inválida".to_string()))
}
