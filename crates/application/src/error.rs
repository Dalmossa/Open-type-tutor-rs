//! Erros agregados da camada de aplicação.
//!
//! Mapeamento na borda (F4, paridade com `toAppError.ts` da referência):
//! - [`UseCaseError::Validation`] — invariante de entidade/DTO (`Error` cru na
//!   referência ⇒ **500 INTERNAL**; o 422/VALIDATION_ERROR é espaço do
//!   validator Zod na borda de entrada, que roda antes);
//! - [`UseCaseError::Domain`] — código do catálogo ⇒ status do catálogo
//!   (PRD §28.5);
//! - [`UseCaseError::Storage`] / [`UseCaseError::Port`] — falha de
//!   infraestrutura ⇒ **500 INTERNAL**, mensagem sanitizada;
//! - [`UseCaseError::Token`] — verificação de token ⇒ **401**
//!   (`TOKEN_EXPIRED`/`INVALID_TOKEN`).

use domain::errors::{DomainError, RepoError, ValidationError};

use crate::ports::token::TokenVerifyError;

/// Falha de um port de infraestrutura (hasher, token service…). Na referência,
/// `Error` cru propagado ⇒ 500 na borda.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

impl PortError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// Erro agregado dos casos de uso.
#[derive(Debug, thiserror::Error)]
pub enum UseCaseError {
    #[error("{0}")]
    Validation(#[from] ValidationError),
    #[error("{0}")]
    Domain(#[from] DomainError),
    #[error("{0}")]
    Storage(#[from] RepoError),
    #[error("{0}")]
    Port(#[from] PortError),
    #[error("token inválido ou expirado")]
    Token(#[from] TokenVerifyError),
    /// Falha do motor de lição de reforço (storage do corpus de n-gramas ou
    /// invariante de lição — ambos 500 na borda, como os `Error` crus da
    /// referência).
    #[error("{0}")]
    Reinforcement(#[from] domain::services::ReinforcementLessonError),
}
