//! Rotas de usuário — espelho de `userNestController.ts` (`/users`,
//! `AuthGuard` no nível do grupo).
//!
//! RN16/RN17: a posse é verificada **no use case** (`GetUser.execute(userId,
//! userId)` — auth id == target id; `UpdateUserLayout` idem). A borda só
//! injeta a identidade do JWT; 403 `PROFILE_NOT_OWNED` vem do domínio.

use application::dtos::user::{GetUserResponse, UpdateUserLayoutDto, UpdateUserLayoutResponse};
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;

use crate::error::ApiError;
use crate::guards::AuthUser;
use crate::state::AppState;
use crate::validation::{IssueCollector, ObjectField, parse_json_body};

/// `GET /users/me` — 200 `GetUserResponseDTO`.
pub async fn get_me(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<GetUserResponse>, ApiError> {
    // Paridade: `this.getUser.execute(userId, userId)` — posse no use case.
    let response = state
        .get_user
        .execute(&auth.user_id, &auth.user_id)
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `PATCH /users/me` — 200 `UpdateUserLayoutResponseDTO`.
pub async fn update_layout(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<UpdateUserLayoutResponse>, ApiError> {
    let body = parse_json_body(headers.get(axum::http::header::CONTENT_TYPE), &bytes)?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // updateLayoutSchema: { layout: enum(['ABNT2', 'US-INTERNATIONAL']) }.strict()
    object.check_strict(&["layout"], &mut issues);
    let layout = object.enum_field("layout", &["ABNT2", "US-INTERNATIONAL"], &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .update_user_layout
        .execute(
            &auth.user_id,
            &UpdateUserLayoutDto {
                user_id: auth.user_id.clone(),
                layout: layout.unwrap_or_default(),
            },
        )
        .map_err(ApiError::from)?;
    Ok(Json(response))
}
