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

/// `UpdateUserLayoutResponseDTO` — shape próprio (não é o `UserProfileDTO`
/// completo).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUserLayoutResponse {
    pub user_id: String,
    pub active_layout: String,
    pub current_level: i64,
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
