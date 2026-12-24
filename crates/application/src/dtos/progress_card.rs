//! DTOs de cartão de progresso / check-in ergonômico — espelhos de
//! `src/application/dtos/ProgressCardDTOs.ts` (a parte de auth-less check-in;
//! o resto do arquivo da referência cobre `SubmitProgressCard`, que chega no
//! F2.4).

use serde::{Deserialize, Serialize};

/// `ErgonomicCheckInput` — respostas do check-in ergonômico (RN24/RN28).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErgonomicCheckInput {
    pub seat_height_ok: bool,
    pub lumbar_support_ok: bool,
    pub monitor_at_eye_level: bool,
    pub wrist_support_ok: bool,
    pub discomfort_reported: bool,
    #[serde(default)]
    pub discomfort_detail: Option<String>,
}

/// `CheckErgonomicSafetyResponseDTO`.
#[derive(Debug, Clone, Serialize)]
pub struct CheckErgonomicSafetyResponse {
    pub safe: bool,
    pub guidance: String,
}

/// `StartFirstSessionInputDTO` — check-in achatado + `userId` (o
/// `extends` TS vira `flatten`).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartFirstSessionDto {
    #[serde(flatten)]
    pub ergonomic: ErgonomicCheckInput,
    pub user_id: String,
}

/// `StartFirstSessionResponseDTO` — `lesson`/`progressCard` nullable como
/// `null` no JSON (não omitidos).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartFirstSessionResponse {
    pub safe: bool,
    pub already_started: bool,
    pub lesson: Option<domain::entities::LessonDto>,
    pub progress_card: Option<domain::entities::ProgressCardDto>,
    pub guidance: String,
}
