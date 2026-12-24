//! DTOs de pacing — espelhos de `src/application/dtos/PracticePacingDTOs.ts`
//! (`PracticeStatusDTO` e `LessonPacingStatusDTO`; o `Clock` vira parâmetro de
//! `execute`, ADR-029).

use serde::Serialize;

/// RN33 - estado de pacing de prática reportado à UI (clientes não
/// reimplementam a regra, ADR-018).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PracticeStatusDto {
    pub accumulated_active_ms: i64,
    pub practice_block_ms: i64,
    pub min_break_ms: i64,
    pub break_required: bool,
    pub break_remaining_ms: i64,
}

/// RN34 - estado de macro-pausa (pós N lições completadas).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonPacingStatusDto {
    pub lessons_since_macro_break: i64,
    pub macro_lessons_threshold: i64,
    pub macro_break_enabled: bool,
    pub macro_break_duration_ms: i64,
    pub macro_break_required: bool,
    pub macro_break_remaining_ms: i64,
    /// ISO string; null quando não há macro-pausa ativa (mesmo que
    /// `macroBreakEndsAt` exista no storage — pausa cumprida sem reinício).
    pub next_available_at: Option<String>,
}
