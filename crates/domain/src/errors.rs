//! Erros de domínio — port de `src/domain/errors/DomainError.ts` + catálogo de
//! `src/shared/errors/ERROR_CODES.ts` (parcial: só o que o domínio lança).
//!
//! Duas famílias (ADR-029, item 8):
//! - [`DomainError`]: violação de regra de negócio com `code` do catálogo; a
//!   mensagem pt-BR viaja com o erro (autoridade da violação, como na referência);
//!   o mapeamento code→HTTP é da borda (F4), nunca do domínio.
//! - [`ValidationError`]: invariante estrutural de entidade — na referência é
//!   `Error` cru, que `toAppError.ts` mapeia para 500 INTERNAL (nunca 422;
//!   422/VALIDATION_ERROR é espaço do Zod na borda de entrada).

/// Violações de regra de negócio com código do catálogo (PRD §28.5).
///
/// Cada variante carrega a mensagem pt-BR construída pelo caso de uso chamador
/// (na referência, o construtor da subclasse recebe `message`).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum DomainError {
    #[error("{0}")]
    InvalidSessionTransition(String),
    #[error("{0}")]
    SessionNotOwned(String),
    #[error("{0}")]
    ProfileNotOwned(String),
    #[error("{0}")]
    UserAlreadyExists(String),
    #[error("{0}")]
    InvalidCredentials(String),
    #[error("{0}")]
    LessonNotFound(String),
    #[error("{0}")]
    UserNotFound(String),
    #[error("{0}")]
    SessionNotFound(String),
    #[error("{0}")]
    SessionAlreadyCompleted(String),
    #[error("{0}")]
    DiscomfortSignaled(String),
    #[error("{0}")]
    BreakRequired(String),
    #[error("{0}")]
    MacroBreakRequired(String),
    #[error("{0}")]
    TokenExpired(String),
    #[error("{0}")]
    TokenInvalid(String),
    #[error("{0}")]
    TokenAlreadyUsed(String),
}

impl DomainError {
    /// Código do catálogo (`ERROR_CODES.ts`) — a chave do mapeamento HTTP na borda.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidSessionTransition(_) => "INVALID_SESSION_TRANSITION",
            Self::SessionNotOwned(_) => "SESSION_NOT_OWNED",
            Self::ProfileNotOwned(_) => "PROFILE_NOT_OWNED",
            Self::UserAlreadyExists(_) => "USER_ALREADY_EXISTS",
            Self::InvalidCredentials(_) => "INVALID_CREDENTIALS",
            Self::LessonNotFound(_) => "LESSON_NOT_FOUND",
            Self::UserNotFound(_) => "USER_NOT_FOUND",
            Self::SessionNotFound(_) => "SESSION_NOT_FOUND",
            Self::SessionAlreadyCompleted(_) => "SESSION_ALREADY_COMPLETED",
            Self::DiscomfortSignaled(_) => "DISCOMFORT_SIGNALED",
            Self::BreakRequired(_) => "BREAK_REQUIRED",
            Self::MacroBreakRequired(_) => "MACRO_BREAK_REQUIRED",
            Self::TokenExpired(_) => "TOKEN_EXPIRED",
            Self::TokenInvalid(_) => "TOKEN_INVALID",
            Self::TokenAlreadyUsed(_) => "TOKEN_ALREADY_USED",
        }
    }
}

/// Invariante estrutural de entidade/value object (`Error` cru na referência).
///
/// Mensagem pt-BR fixa do código da referência (ex.: "Transição inválida",
/// "Nome é obrigatório"). Na borda vira 500 INTERNAL — ver módulo.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{0}")]
pub struct ValidationError(pub String);

impl ValidationError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// Falha de persistência (repositórios). Na referência, repositórios lançam
/// `Error` cru; o mapeamento HTTP é da borda (F4). O domínio só carrega a mensagem.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{0}")]
pub struct RepoError(pub String);

impl RepoError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erros_codados_expoem_o_codigo_do_catalogo() {
        // Códigos idênticos aos de DomainError.ts (paridade de contrato, RNF02).
        assert_eq!(
            DomainError::InvalidSessionTransition("x".into()).code(),
            "INVALID_SESSION_TRANSITION"
        );
        assert_eq!(
            DomainError::SessionNotOwned("x".into()).code(),
            "SESSION_NOT_OWNED"
        );
        assert_eq!(
            DomainError::ProfileNotOwned("x".into()).code(),
            "PROFILE_NOT_OWNED"
        );
        assert_eq!(
            DomainError::UserAlreadyExists("x".into()).code(),
            "USER_ALREADY_EXISTS"
        );
        assert_eq!(
            DomainError::InvalidCredentials("x".into()).code(),
            "INVALID_CREDENTIALS"
        );
        assert_eq!(
            DomainError::LessonNotFound("x".into()).code(),
            "LESSON_NOT_FOUND"
        );
        assert_eq!(
            DomainError::UserNotFound("x".into()).code(),
            "USER_NOT_FOUND"
        );
        assert_eq!(
            DomainError::SessionNotFound("x".into()).code(),
            "SESSION_NOT_FOUND"
        );
        assert_eq!(
            DomainError::SessionAlreadyCompleted("x".into()).code(),
            "SESSION_ALREADY_COMPLETED"
        );
        assert_eq!(
            DomainError::DiscomfortSignaled("x".into()).code(),
            "DISCOMFORT_SIGNALED"
        );
        assert_eq!(
            DomainError::BreakRequired("x".into()).code(),
            "BREAK_REQUIRED"
        );
        assert_eq!(
            DomainError::MacroBreakRequired("x".into()).code(),
            "MACRO_BREAK_REQUIRED"
        );
        assert_eq!(
            DomainError::TokenExpired("x".into()).code(),
            "TOKEN_EXPIRED"
        );
        assert_eq!(
            DomainError::TokenInvalid("x".into()).code(),
            "TOKEN_INVALID"
        );
        assert_eq!(
            DomainError::TokenAlreadyUsed("x".into()).code(),
            "TOKEN_ALREADY_USED"
        );
    }

    #[test]
    fn mensagens_viajam_com_o_erro() {
        let err = DomainError::SessionNotFound("Sessão não encontrada".into());
        assert_eq!(err.to_string(), "Sessão não encontrada");
    }
}
