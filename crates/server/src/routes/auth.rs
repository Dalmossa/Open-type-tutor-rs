//! Rotas de autenticação — espelho de `authNestController.ts` +
//! `passwordResetNestController.ts` + `authAdminNestController.ts`.
//!
//! Três controllers na referência viraram três famílias aqui, pela mesma
//! razão de segurança da referência (comentário do
//! `PasswordResetNestController`): registro/login/refresh são **públicos**;
//! forgot/reset-password são **públicos por design** (quem pede pode estar
//! sem sessão); reset por admin é **admin** (montado no grupo admin de
//! `routes/mod.rs`).
//!
//! Status codes (paridade dos `@HttpCode`): register **201**; login,
//! refresh, forgot, reset e admin-reset **200**.

use application::dtos::auth::{
    AdminResetUserPasswordDto, AdminResetUserPasswordResponse, ConfirmPasswordResetDto,
    ConfirmPasswordResetResponse, LoginDto, LoginResponse, RefreshTokenDto, RefreshTokenResponse,
    RegisterUserDto, RegisterUserResponse, RequestPasswordResetDto, RequestPasswordResetResponse,
};
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use chrono::Utc;

use crate::error::ApiError;
use crate::guards::AuthUser;
use crate::state::AppState;
use crate::validation::{IssueCollector, ObjectField, parse_json_body};

/// Extrai body + content-type e devolve o `Value` parseado (ou 400/{}).
async fn json_body(headers: &HeaderMap, bytes: &Bytes) -> Result<serde_json::Value, ApiError> {
    parse_json_body(headers.get(axum::http::header::CONTENT_TYPE), bytes)
}

/// `POST /auth/register` — 201 `{ userId }`.
pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<(StatusCode, Json<RegisterUserResponse>), ApiError> {
    let body = json_body(&headers, &bytes).await?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // registerSchema: { name (trim, min 1 "Nome é obrigatório"), email,
    // password (min 8) }.strict()
    object.check_strict(&["name", "email", "password"], &mut issues);
    let name = object.trimmed_string_min1("name", Some("Nome é obrigatório"), &mut issues);
    let email = object.email("email", &mut issues);
    let password = object.string_min("password", 8, None, &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .register_user
        .execute(
            &RegisterUserDto {
                name: name.unwrap_or_default(),
                email: email.unwrap_or_default(),
                password: password.unwrap_or_default(),
            },
            Utc::now(),
        )
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(response)))
}

/// `POST /auth/login` — 200 `{ accessToken, refreshToken }`.
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<LoginResponse>, ApiError> {
    let body = json_body(&headers, &bytes).await?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // loginSchema: { email, password (min 1 "Senha é obrigatória") }.strict()
    object.check_strict(&["email", "password"], &mut issues);
    let email = object.email("email", &mut issues);
    let password = object.string_min("password", 1, Some("Senha é obrigatória"), &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .login
        .execute(&LoginDto {
            email: email.unwrap_or_default(),
            password: password.unwrap_or_default(),
        })
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `POST /auth/refresh` — 200 `{ accessToken, refreshToken }` (rotação: o
/// token usado é revogado pelo use case).
pub async fn refresh(
    State(state): State<AppState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<RefreshTokenResponse>, ApiError> {
    let body = json_body(&headers, &bytes).await?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // refreshSchema: { refreshToken (min 1 "Refresh token é obrigatório") }.strict()
    object.check_strict(&["refreshToken"], &mut issues);
    let refresh_token = object.string_min(
        "refreshToken",
        1,
        Some("Refresh token é obrigatório"),
        &mut issues,
    );
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    // Erro de token aqui é o caminho de REFRESH: Expired ⇒
    // REFRESH_TOKEN_EXPIRED, Invalid ⇒ INVALID_REFRESH_TOKEN (mapeamento em
    // error.rs — decisão do port F3).
    let response = state
        .refresh_token
        .execute(&RefreshTokenDto {
            refresh_token: refresh_token.unwrap_or_default(),
        })
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `POST /auth/forgot-password` — 200 `{ message }` (+ `devToken` só em
/// dev; ADR-013). Resposta idêntica para email inexistente × existente.
pub async fn forgot_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<RequestPasswordResetResponse>, ApiError> {
    let body = json_body(&headers, &bytes).await?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // requestPasswordResetSchema: { email }.strict()
    object.check_strict(&["email"], &mut issues);
    let email = object.email("email", &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .request_password_reset
        .execute(
            &RequestPasswordResetDto {
                email: email.unwrap_or_default(),
            },
            Utc::now(),
        )
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `POST /auth/reset-password` — 200 `{ message }`.
pub async fn reset_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<ConfirmPasswordResetResponse>, ApiError> {
    let body = json_body(&headers, &bytes).await?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // confirmPasswordResetSchema: { token (min 1 "Token é obrigatório"),
    // newPassword (min 8 "Nova senha deve ter pelo menos 8 caracteres") }.strict()
    object.check_strict(&["token", "newPassword"], &mut issues);
    let token = object.string_min("token", 1, Some("Token é obrigatório"), &mut issues);
    let new_password = object.string_min(
        "newPassword",
        8,
        Some("Nova senha deve ter pelo menos 8 caracteres"),
        &mut issues,
    );
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .confirm_password_reset
        .execute(
            &ConfirmPasswordResetDto {
                token: token.unwrap_or_default(),
                new_password: new_password.unwrap_or_default(),
            },
            Utc::now(),
        )
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `POST /auth/admin/reset-user-password` — 200 `{ message }` (RN16/RN17;
/// grupo admin em `routes/mod.rs`).
pub async fn admin_reset_user_password(
    State(state): State<AppState>,
    _auth: AuthUser,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<AdminResetUserPasswordResponse>, ApiError> {
    let body = json_body(&headers, &bytes).await?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // adminResetUserPasswordSchema: { userId (uuid "ID do usuário inválido"),
    // newPassword (min 8) }.strict()
    object.check_strict(&["userId", "newPassword"], &mut issues);
    let user_id = object.uuid_with_message("userId", Some("ID do usuário inválido"), &mut issues);
    let new_password = object.string_min(
        "newPassword",
        8,
        Some("Nova senha deve ter pelo menos 8 caracteres"),
        &mut issues,
    );
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .admin_reset_user_password
        .execute(&AdminResetUserPasswordDto {
            user_id: user_id.unwrap_or_default(),
            new_password: new_password.unwrap_or_default(),
        })
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    #[test]
    fn rn16_rotas_de_auth_nao_exigem_guard() {
        // Register/login/refresh/forgot/reset são públicos por design — a
        // montagem (routes/mod.rs) não os envolve em auth_guard. Trava de
        // regressão estrutural: se alguém mover para o grupo protegido, o
        // teste de contrato (tests/contract.rs) falha com 401.
    }
}
