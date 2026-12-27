//! Adaptadores de autenticação e segurança (F3.4) — ports de
//! `src/infrastructure/auth/` da referência:
//!
//! - [`password::BcryptPasswordHasher`] — bcrypt 12 rounds (compatível com os
//!   hashes `$2a$`/`$2b$` do `bcryptjs`/`bcrypt` npm da referência);
//! - [`password::AuthPasswordValidator`] — mínimo de 8 caracteres (contagem
//!   UTF-16, paridade do `password.length` do JS);
//! - [`jwt::JwtTokenService`] — HS256, access 15m `{userId, role}`, refresh
//!   30d `{userId, jti}` com rotação e revogação em memória (limitação
//!   herdada da referência: restart revive tokens revogados);
//! - [`token_hasher::Sha256TokenHasher`] — SHA-256 hex do token de
//!   recuperação (determinístico — requisito do `find_by_token_hash`);
//! - [`rate_limit::InMemoryRateLimiter`] — janela fixa por chave (o
//!   `InMemoryRateLimiter` da referência).

pub mod jwt;
pub mod password;
pub mod rate_limit;
pub mod token_hasher;

pub use jwt::{FALLBACK_DEV_SECRET, JwtTokenService, jwt_secret};
pub use password::{
    AuthPasswordValidator, BCRYPT_SALT_ROUNDS, BcryptPasswordHasher, MIN_PASSWORD_LENGTH,
};
pub use rate_limit::InMemoryRateLimiter;
pub use token_hasher::Sha256TokenHasher;
pub mod email_sender;
