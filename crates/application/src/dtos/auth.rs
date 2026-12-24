//! DTOs de autenticação — espelhos de `RegisterUserDTO`, `LoginDTO`,
//! `RefreshTokenDTO` e `PasswordResetDTOs` da referência.

use serde::{Deserialize, Serialize};

/// `RegisterUserDTO` — entrada de `POST /auth/register`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RegisterUserDto {
    pub name: String,
    pub email: String,
    pub password: String,
}

/// `RegisterUserResponseDTO` — saída (wire `userId`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterUserResponse {
    pub user_id: String,
}

/// `LoginDTO` — entrada de `POST /auth/login`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LoginDto {
    pub email: String,
    pub password: String,
}

/// `LoginResponseDTO` — saída (wire `accessToken`/`refreshToken`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    pub access_token: String,
    pub refresh_token: String,
}

/// `RefreshTokenDTO` — entrada de `POST /auth/refresh`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RefreshTokenDto {
    pub refresh_token: String,
}

/// `RefreshTokenResponseDTO` — saída.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshTokenResponse {
    pub access_token: String,
    pub refresh_token: String,
}

/// `RequestPasswordResetDTO` — entrada de `POST /auth/forgot-password`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RequestPasswordResetDto {
    pub email: String,
}

/// `RequestPasswordResetResponseDTO` — saída. `devToken` só existe em
/// desenvolvimento (ADR-013: e-mail transacional fora de escopo); em produção
/// a chave é **omitida** do JSON (não `null`) — paridade com o spread
/// condicional da referência.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestPasswordResetResponse {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dev_token: Option<String>,
}

/// `ConfirmPasswordResetDTO` — entrada de `POST /auth/reset-password`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ConfirmPasswordResetDto {
    pub token: String,
    pub new_password: String,
}

/// `ConfirmPasswordResetResponseDTO` — saída.
#[derive(Debug, Clone, Serialize)]
pub struct ConfirmPasswordResetResponse {
    pub message: String,
}

/// `AdminResetUserPasswordDTO` — entrada do reset por admin.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminResetUserPasswordDto {
    pub user_id: String,
    pub new_password: String,
}

/// `AdminResetUserPasswordResponseDTO` — saída.
#[derive(Debug, Clone, Serialize)]
pub struct AdminResetUserPasswordResponse {
    pub message: String,
}
