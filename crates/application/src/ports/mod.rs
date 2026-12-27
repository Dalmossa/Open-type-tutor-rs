//! Ports da camada de aplicação — port de `src/application/ports/`.
//!
//! Contratos que a infraestrutura implementa (F3): hasher de senha, validator
//! de senha, hasher de token, serviço de tokens e rate limiter. Síncronos
//! (ADR-029 item 7).

pub mod password;
pub mod rate_limit;
pub mod token;

pub use password::{PasswordHasher, PasswordValidation, PasswordValidator};
pub use rate_limit::{RateLimitDecision, RateLimiter};
pub use token::{
    AccessTokenClaims, RefreshTokenClaims, TokenHasher, TokenService, TokenVerifyError,
};
pub mod email;
