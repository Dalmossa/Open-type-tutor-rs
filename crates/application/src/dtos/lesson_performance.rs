//! DTO de performance por lição — espelho de
//! `src/application/dtos/LessonPerformanceDTOs.ts` (RN32).

use serde::Serialize;

/// RN32 - status visual por lição (`GET /me/lessons/performance`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonPerformanceDto {
    pub lesson_id: String,
    pub attempts: i64,
    #[serde(with = "domain::wire::parity_f64")]
    pub best_accuracy: f64,
    #[serde(with = "domain::wire::parity_f64")]
    pub last_accuracy: f64,
    pub status: domain::services::LessonPerformanceStatus,
}
