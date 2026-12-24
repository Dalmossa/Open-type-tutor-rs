//! Parâmetros do domínio (CONSTITUTION §3: o número mora aqui, nunca inline).
//!
//! Port de `src/domain/config/`: `adaptiveParams.ts`, `authParams.ts`,
//! `timeUnits.ts`.

pub mod adaptive_params;
pub mod auth_params;
pub mod time_units;

pub use adaptive_params::AdaptiveParams;
