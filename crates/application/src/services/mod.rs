//! Serviços de aplicação — port de `src/application/services/`.

pub mod session_command;

pub use session_command::{SessionTransition, apply_session_transition, assert_session_owner};
