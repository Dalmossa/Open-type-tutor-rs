//! Ports de senha — espelhos de `IPasswordHasher` e `IPasswordValidator`.

use crate::error::PortError;

/// Hashing de senha — `IPasswordHasher` da referência (bcrypt 12 rounds em F3).
///
/// Síncrono: o crate `bcrypt` do Rust é síncrono; o `Promise` da referência é
/// convenção do runtime Node (ADR-029 item 7).
pub trait PasswordHasher: Send + Sync {
    fn hash(&self, password: &str) -> Result<String, PortError>;
    fn compare(&self, password: &str, hash: &str) -> Result<bool, PortError>;
}

/// Resultado da validação de senha — espelho de `{ valid, error? }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordValidation {
    pub valid: bool,
    pub error: Option<String>,
}

impl PasswordValidation {
    pub fn ok() -> Self {
        Self {
            valid: true,
            error: None,
        }
    }

    pub fn invalid(error: impl Into<String>) -> Self {
        Self {
            valid: false,
            error: Some(error.into()),
        }
    }
}

/// Validação de política de senha — `IPasswordValidator` da referência
/// (AuthPasswordValidator em F3: mínimo 8 caracteres, `MIN_PASSWORD_LENGTH`).
pub trait PasswordValidator: Send + Sync {
    fn validate(&self, password: &str) -> PasswordValidation;
}
