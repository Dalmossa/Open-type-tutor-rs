//! `application` — casos de uso e DTOs do OpenType Tutor (F2).
//!
//! Port de `src/application/` da referência. Orquestra `domain` (entidades,
//! engines, traits de repositório) e os ports de infraestrutura (hasher,
//! validator, token service, rate limiter). Nunca importa `infrastructure`
//! nem `server` (boundary do workspace, ADR-026).
//!
//! Convenções de port (ADR-029):
//! - ports **síncronos** (a referência é `async` só por convenção TS);
//! - clock **injetado por parâmetro** nos casos de uso que criam coisas
//!   dependentes de tempo (a referência já injetava `Clock` em
//!   `RequestPasswordReset`/`ConfirmPasswordReset`);
//! - DTOs de entrada com `Deserialize` (o parsing de wire nasce aqui, na borda
//!   da aplicação; o domínio permanece `Serialize`-only).

pub mod dtos;
pub mod error;
pub mod ports;
pub mod services;
pub mod use_cases;

#[cfg(test)]
pub mod test_fakes;

pub use error::{PortError, UseCaseError};
