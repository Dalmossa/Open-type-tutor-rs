//! Rotas admin — espelho de `adminNestController.ts` (`/admin`,
//! `AuthGuard` + `AdminGuard` no nível do grupo — RN34).
//!
//! `updateAdminSettingsSchema` é **parcial**: todos os campos opcionais, mas
//! o `.refine` exige **pelo menos um** ("Pelo menos um campo deve ser
//! informado para atualização" — mensagem custom do refine do Zod, que
//! aparece como issue de path vazio `""`… na verdade o refine do Zod em
//! objeto inteiro emite issue com path `[]`; o zodErrorMap mapeia para
//! "Dados inválidos" — aqui a mensagem custom vai no issue com path vazio,
//! paridade do comportamento visível: 422 + a mensagem).

use application::dtos::admin_settings::UpdateAdminSettingsRequestDto;
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;

use crate::error::ApiError;
use crate::guards::AuthUser;
use crate::state::AppState;
use crate::validation::{Issue, IssueCollector, ObjectField, parse_json_body};

/// `GET /admin/settings` — 200 `AdminSettingsDTO`.
pub async fn settings(
    State(state): State<AppState>,
    _auth: AuthUser,
) -> Result<Json<domain::entities::AdminSettingsDto>, ApiError> {
    let response = state.get_admin_settings.execute().map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `PATCH /admin/settings` — 200 `AdminSettingsDTO` (RN34; atualização
/// parcial — ausente mantém o valor atual).
pub async fn update_settings(
    State(state): State<AppState>,
    _auth: AuthUser,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<domain::entities::AdminSettingsDto>, ApiError> {
    let body = parse_json_body(headers.get(axum::http::header::CONTENT_TYPE), &bytes)?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // updateAdminSettingsSchema (strict + refine "pelo menos um campo"):
    // 5 campos boolean/int positive opcionais.
    const FIELDS: &[&str] = &[
        "macroBreakEnabled",
        "macroLessonsThreshold",
        "macroBreakDurationMs",
        "microBlockDurationMs",
        "microBreakDurationMs",
    ];
    object.check_strict(FIELDS, &mut issues);

    let macro_break_enabled = optional_bool(&object, "macroBreakEnabled", &mut issues);
    let macro_lessons_threshold =
        optional_positive_int(&object, "macroLessonsThreshold", &mut issues);
    let macro_break_duration_ms =
        optional_positive_int(&object, "macroBreakDurationMs", &mut issues);
    let micro_block_duration_ms =
        optional_positive_int(&object, "microBlockDurationMs", &mut issues);
    let micro_break_duration_ms =
        optional_positive_int(&object, "microBreakDurationMs", &mut issues);

    // refine: pelo menos um campo informado.
    let any_present = macro_break_enabled.is_some()
        || macro_lessons_threshold.is_some()
        || macro_break_duration_ms.is_some()
        || micro_block_duration_ms.is_some()
        || micro_break_duration_ms.is_some();
    if !any_present && issues.is_empty() {
        issues.push(Issue::new(
            "",
            "custom",
            "Pelo menos um campo deve ser informado para atualização",
        ));
    }

    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .update_admin_settings
        .execute(&UpdateAdminSettingsRequestDto {
            macro_break_enabled: macro_break_enabled.flatten(),
            macro_lessons_threshold: macro_lessons_threshold.flatten(),
            macro_break_duration_ms: macro_break_duration_ms.flatten(),
            micro_block_duration_ms: micro_block_duration_ms.flatten(),
            micro_break_duration_ms: micro_break_duration_ms.flatten(),
        })
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// Campo boolean opcional (presente e inválido ⇒ issue).
fn optional_bool(
    object: &ObjectField<'_>,
    field: &str,
    issues: &mut IssueCollector,
) -> Option<Option<bool>> {
    match object.raw(field) {
        crate::validation::RawField::Absent => None,
        _ => object.boolean(field, issues).map(Some),
    }
}

/// Campo inteiro positivo opcional (presente e inválido ⇒ issue).
fn optional_positive_int(
    object: &ObjectField<'_>,
    field: &str,
    issues: &mut IssueCollector,
) -> Option<Option<i64>> {
    match object.raw(field) {
        crate::validation::RawField::Absent => None,
        _ => object.positive_integer(field, issues).map(Some),
    }
}
