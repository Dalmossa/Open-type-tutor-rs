//! Casos de uso — port de `src/application/use-cases/` (F2).
//!
//! F2.2 (auth): RegisterUser, Login, RefreshToken, RequestPasswordReset,
//! ConfirmPasswordReset, AdminResetUserPassword.
//! F2.3 (sessões), F2.4 (lições/progresso) e F2.5 (dashboard/admin/usuário)
//! chegam nas próximas tandas — a estrutura de ports/DTOs/erros já é a
//! definitiva.

pub mod admin_reset_user_password;
pub mod confirm_password_reset;
pub mod login;
pub mod refresh_token;
pub mod register_user;
pub mod request_password_reset;

pub use admin_reset_user_password::AdminResetUserPassword;
pub use confirm_password_reset::ConfirmPasswordReset;
pub use login::Login;
pub use refresh_token::RefreshToken;
pub use register_user::RegisterUser;
pub use request_password_reset::RequestPasswordReset;
