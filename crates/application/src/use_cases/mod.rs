//! Casos de uso — port de `src/application/use-cases/` (F2).
//!
//! F2.2 (auth): RegisterUser, Login, RefreshToken, RequestPasswordReset,
//! ConfirmPasswordReset, AdminResetUserPassword.
//! F2.3 (sessões), F2.4 (lições/progresso) e F2.5 (dashboard/admin/usuário)
//! chegam nas próximas tandas — a estrutura de ports/DTOs/erros já é a
//! definitiva.

pub mod admin_reset_user_password;
pub mod check_ergonomic_safety;
pub mod confirm_password_reset;
pub mod login;
pub mod refresh_token;
pub mod register_user;
pub mod request_password_reset;
pub mod session_transitions;
pub mod start_first_session;
pub mod start_typing_session;
pub mod submit_typing_session;

pub use admin_reset_user_password::AdminResetUserPassword;
pub use check_ergonomic_safety::CheckErgonomicSafety;
pub use confirm_password_reset::ConfirmPasswordReset;
pub use login::Login;
pub use refresh_token::RefreshToken;
pub use register_user::RegisterUser;
pub use request_password_reset::RequestPasswordReset;
pub use session_transitions::{AbandonTypingSession, PauseTypingSession, ResumeTypingSession};
pub use start_first_session::StartFirstSession;
pub use start_typing_session::StartTypingSession;
pub use submit_typing_session::{SubmitTypingSession, SubmitTypingSessionDeps};
