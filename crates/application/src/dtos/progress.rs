//! DTOs de progresso — espelhos de `src/application/dtos/ProgressDTOs.ts`.

use serde::Serialize;

/// `GetUserProgressResponseDTO`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetUserProgressResponse {
    pub current_level: i64,
    pub completed_lessons: i64,
    pub last_completed_at: Option<String>,
    pub current_lesson: Option<domain::entities::LessonDto>,
    pub level_completion_rate: f64,
}

/// RN31 - reset de progresso (mantém conta e layout, volta ao nível 1).
#[derive(Debug, Clone, Serialize)]
pub struct ResetProgressResponse {
    pub reset: bool,
}
