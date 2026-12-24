//! DTOs de usuário — espelhos de `src/application/dtos/UserDTOs.ts` (a parte
//! de layout; `GetUserResponseDTO` chega no F2.5).

use serde::{Deserialize, Serialize};

/// `UpdateUserLayoutDTO` — entrada de `PATCH /users/me` (layout).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUserLayoutDto {
    pub user_id: String,
    pub layout: String,
}

/// Resposta de `PATCH /users/me` — o wire real é o `UserProfileDTO`
/// (`UserProfile.toDTO()`: `userId`, `activeLayout`, `currentLevel`,
/// `timezone`). A anotação TypeScript do controller (`UpdateUserLayoutResponseDTO`,
/// 3 campos) **mente em runtime** — o use case devolve `updated.toDTO()`; o
/// harness A/B (F5.2) apanhou a ausência do `timezone`. Paridade manda: o
/// campo vai.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUserLayoutResponse {
    pub user_id: String,
    pub active_layout: String,
    pub current_level: i64,
    pub timezone: String,
}

/// `GetUserResponseDTO` — `GET /users/me`. `role` é o wire minúsculo
/// ("user" | "admin"); datas em ISO (`toISOString`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetUserResponse {
    pub id: String,
    pub name: String,
    pub email: String,
    pub role: String,
    pub created_at: String,
    pub active_layout: String,
    pub current_level: i64,
    /// IANA (RN37).
    pub timezone: String,
}
