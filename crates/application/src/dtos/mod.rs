//! DTOs da camada de aplicação — port de `src/application/dtos/`.
//!
//! DTOs de entrada carregam `Deserialize` (o parsing de wire nasce na borda da
//! aplicação); DTOs de resposta carregam `Serialize` com os nomes camelCase do
//! contrato REST (paridade com a referência).

pub mod auth;

pub use auth::{
    AdminResetUserPasswordDto, AdminResetUserPasswordResponse, ConfirmPasswordResetDto,
    ConfirmPasswordResetResponse, LoginDto, LoginResponse, RefreshTokenDto, RefreshTokenResponse,
    RegisterUserDto, RegisterUserResponse, RequestPasswordResetDto, RequestPasswordResetResponse,
};
