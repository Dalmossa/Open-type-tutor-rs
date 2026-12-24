//! DTOs de admin settings — espelho de
//! `src/application/dtos/AdminSettingsDTOs.ts`. As respostas reusam o
//! `AdminSettingsDto` de domínio; a entrada é parcial (todos os campos
//! opcionais — `update` preserva o ausente).

use serde::Deserialize;

/// `UpdateAdminSettingsRequestDTO` — entrada de `PATCH /admin/settings`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAdminSettingsRequestDto {
    pub macro_break_enabled: Option<bool>,
    pub macro_lessons_threshold: Option<i64>,
    pub macro_break_duration_ms: Option<i64>,
    pub micro_block_duration_ms: Option<i64>,
    pub micro_break_duration_ms: Option<i64>,
}
