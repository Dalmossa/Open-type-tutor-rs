//! DTOs do fluxo pedagógico — espelhos de `src/application/dtos/ProgressCardDTOs.ts`
//! (`GetNextPedagogicalLesson*` e `SubmitProgressCard*`; o check-in ergonômico
//! vive em `progress_card.rs`).

use domain::services::Reason;
use serde::{Deserialize, Serialize};

/// `GetNextPedagogicalLessonInputDTO`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetNextPedagogicalLessonDto {
    pub user_id: String,
    pub confirms_no_looking_at_keyboard: bool,
}

/// `GetNextPedagogicalLessonResponseDTO` — `reason` serializa snake_case
/// (derive no enum de domínio).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetNextPedagogicalLessonResponse {
    pub lesson: Option<domain::entities::LessonDto>,
    pub should_vary_exercise: bool,
    pub reason: Reason,
    pub progress_card: Option<domain::entities::ProgressCardDto>,
}

/// `SubmitProgressCardInputDTO`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitProgressCardDto {
    pub user_id: String,
    pub lesson_id: String,
    pub insecure_keys: Vec<String>,
    pub discomfort_reported: bool,
    #[serde(default)]
    pub discomfort_detail: Option<String>,
    pub next_session_note: String,
    pub current_backspace_count: i64,
}

/// `SubmitProgressCardResponseDTO`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitProgressCardResponse {
    pub progress_card: Option<domain::entities::ProgressCardDto>,
    pub advanced: bool,
}
