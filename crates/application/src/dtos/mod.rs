//! DTOs da camada de aplicação — port de `src/application/dtos/`.
//!
//! DTOs de entrada carregam `Deserialize` (o parsing de wire nasce na borda da
//! aplicação); DTOs de resposta carregam `Serialize` com os nomes camelCase do
//! contrato REST (paridade com a referência).

pub mod admin_settings;
pub mod auth;
pub mod dashboard;
pub mod lesson;
pub mod lesson_performance;
pub mod pacing;
pub mod pedagogical;
pub mod progress;
pub mod progress_card;
pub mod session;
pub mod user;

pub use auth::{
    AdminResetUserPasswordDto, AdminResetUserPasswordResponse, ConfirmPasswordResetDto,
    ConfirmPasswordResetResponse, LoginDto, LoginResponse, RefreshTokenDto, RefreshTokenResponse,
    RegisterUserDto, RegisterUserResponse, RequestPasswordResetDto, RequestPasswordResetResponse,
};
pub use progress_card::{
    CheckErgonomicSafetyResponse, ErgonomicCheckInput, StartFirstSessionDto,
    StartFirstSessionResponse,
};
pub use session::{
    EventTypeInput, KeystrokeEventInput, SessionCommandDto, SessionCommandResponse,
    SessionMetricsWire, StartTypingSessionDto, SubmitTypingSessionDto, SubmitTypingSessionResponse,
};
