//! Rotas `/me/*` — espelho de `progressNestController.ts` +
//! `pedagogicalNestController.ts` + `dashboardNestController.ts` (todos sob
//! `AuthGuard`).
//!
//! Status: progress-card e ergonomic-check **201**; demais **200**.
//! RN28 (desconforto) e RN31 (reset) vivem nos use cases — a borda só
//! valida e roteia. Use cases com relógio (pacing/dashboard/key-performance)
//! recebem `Utc::now()` na borda (ADR-029 item 1).

use application::dtos::dashboard::{
    GetDashboardHabitsResponse, GetDashboardMasteryResponse, GetDashboardProximityResponse,
};
use application::dtos::pacing::{LessonPacingStatusDto, PracticeStatusDto};
use application::dtos::pedagogical::{
    GetNextPedagogicalLessonDto, GetNextPedagogicalLessonResponse, SubmitProgressCardDto,
    SubmitProgressCardResponse,
};
use application::dtos::progress::{GetUserProgressResponse, ResetProgressResponse};
use application::dtos::progress_card::{CheckErgonomicSafetyResponse, ErgonomicCheckInput};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use chrono::Utc;

use crate::error::ApiError;
use crate::guards::AuthUser;
use crate::state::AppState;
use crate::validation::{IssueCollector, ObjectField, RawField, parse_json_body};

/// `GET /me/pedagogical-lesson` — 200
/// `GetNextPedagogicalLessonResponseDTO` (RN23–RN29).
///
/// Query `nextLessonQuerySchema` **strict**: `confirmsNoLookingAtKeyboard`
/// é `enum(["true", "false"])` transformado em boolean (a query chega como
/// string — "true"/"false" literal).
pub async fn next_pedagogical_lesson(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<GetNextPedagogicalLessonResponse>, ApiError> {
    let mut map = serde_json::Map::new();
    for (key, value) in &query {
        map.insert(key.clone(), serde_json::Value::String(value.clone()));
    }
    let value = serde_json::Value::Object(map);
    let object = ObjectField::new(&value);
    let mut issues = IssueCollector::new();
    object.check_strict(&["confirmsNoLookingAtKeyboard"], &mut issues);
    let confirms = object.enum_field(
        "confirmsNoLookingAtKeyboard",
        &["true", "false"],
        &mut issues,
    );
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .get_next_pedagogical_lesson
        .execute(&GetNextPedagogicalLessonDto {
            user_id: auth.user_id.clone(),
            confirms_no_looking_at_keyboard: confirms.as_deref() == Some("true"),
        })
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `POST /me/progress-card` — 201 `SubmitProgressCardResponseDTO` (RN26/RN27).
pub async fn submit_progress_card(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<(StatusCode, Json<SubmitProgressCardResponse>), ApiError> {
    let body = parse_json_body(headers.get(axum::http::header::CONTENT_TYPE), &bytes)?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // submitProgressCardSchema (strict): lessonId (string min 1 — NÃO é
    // uuid!), insecureKeys (array de string min 1), discomfortReported
    // (boolean), discomfortDetail (string 1..500 optional), nextSessionNote
    // (string 1..2000), currentBackspaceCount (int nonnegative).
    object.check_strict(
        &[
            "lessonId",
            "insecureKeys",
            "discomfortReported",
            "discomfortDetail",
            "nextSessionNote",
            "currentBackspaceCount",
        ],
        &mut issues,
    );
    let lesson_id = object.string_min("lessonId", 1, None, &mut issues);
    let insecure_keys = object.string_array_min1("insecureKeys", &mut issues);
    let discomfort_reported = object.boolean("discomfortReported", &mut issues);
    let discomfort_detail = optional_string_range(&object, "discomfortDetail", 1, 500, &mut issues);
    let next_session_note = object.string_range("nextSessionNote", 1, 2000, &mut issues);
    let current_backspace_count = object.nonnegative_integer("currentBackspaceCount", &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .submit_progress_card
        .execute(
            &SubmitProgressCardDto {
                user_id: auth.user_id.clone(),
                lesson_id: lesson_id.unwrap_or_default(),
                insecure_keys: insecure_keys.unwrap_or_default(),
                discomfort_reported: discomfort_reported.unwrap_or_default(),
                discomfort_detail: discomfort_detail.flatten(),
                next_session_note: next_session_note.unwrap_or_default(),
                current_backspace_count: current_backspace_count.unwrap_or_default(),
            },
            Utc::now(),
        )
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(response)))
}

/// `POST /me/ergonomic-check` — 201 `CheckErgonomicSafetyResponseDTO`
/// (RN24/RN28; desconforto ⇒ 422 `DISCOMFORT_SIGNALED` do use case).
pub async fn ergonomic_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<(StatusCode, Json<CheckErgonomicSafetyResponse>), ApiError> {
    let body = parse_json_body(headers.get(axum::http::header::CONTENT_TYPE), &bytes)?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // ergonomicCheckSchema (strict): 4 bools + discomfortReported +
    // discomfortDetail (string 1..500 optional).
    object.check_strict(
        &[
            "seatHeightOk",
            "lumbarSupportOk",
            "monitorAtEyeLevel",
            "wristSupportOk",
            "discomfortReported",
            "discomfortDetail",
        ],
        &mut issues,
    );
    let seat_height_ok = object.boolean("seatHeightOk", &mut issues);
    let lumbar_support_ok = object.boolean("lumbarSupportOk", &mut issues);
    let monitor_at_eye_level = object.boolean("monitorAtEyeLevel", &mut issues);
    let wrist_support_ok = object.boolean("wristSupportOk", &mut issues);
    let discomfort_reported = object.boolean("discomfortReported", &mut issues);
    let discomfort_detail = optional_string_range(&object, "discomfortDetail", 1, 500, &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .check_ergonomic_safety
        .execute(&ErgonomicCheckInput {
            seat_height_ok: seat_height_ok.unwrap_or_default(),
            lumbar_support_ok: lumbar_support_ok.unwrap_or_default(),
            monitor_at_eye_level: monitor_at_eye_level.unwrap_or_default(),
            wrist_support_ok: wrist_support_ok.unwrap_or_default(),
            discomfort_reported: discomfort_reported.unwrap_or_default(),
            discomfort_detail: discomfort_detail.flatten(),
        })
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(response)))
}

/// `GET /me/progress` — 200 `GetUserProgressResponseDTO`.
pub async fn progress(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<GetUserProgressResponse>, ApiError> {
    let response = state
        .get_user_progress
        .execute(&auth.user_id)
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `DELETE /me/progress` — 200 `ResetProgressResponseDTO` (RN31).
pub async fn reset_progress(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<ResetProgressResponse>, ApiError> {
    let response = state
        .reset_progress
        .execute(&auth.user_id)
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /me/key-performance` — 200 `KeyPerformanceDto[]`.
pub async fn key_performance(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<domain::entities::KeyPerformanceDto>>, ApiError> {
    let response = state
        .get_user_key_performance
        .execute(&auth.user_id, Utc::now())
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /me/practice-status` — 200 `PracticeStatusDTO` (RN33).
pub async fn practice_status(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<PracticeStatusDto>, ApiError> {
    let response = state
        .get_practice_status
        .execute(&auth.user_id, Utc::now())
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /me/lessons/performance` — 200 `LessonPerformanceDTO[]` (RN32).
pub async fn lessons_performance(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<application::dtos::lesson_performance::LessonPerformanceDto>>, ApiError> {
    let response = state
        .get_lesson_performance
        .execute(&auth.user_id)
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /me/lesson-pacing` — 200 `LessonPacingStatusDTO` (RN34).
pub async fn lesson_pacing(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<LessonPacingStatusDto>, ApiError> {
    let response = state
        .get_lesson_pacing_status
        .execute(&auth.user_id, Utc::now())
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /me/reinforcement-lesson` — 200 `LessonDTO` (RN23 com fallback).
pub async fn reinforcement_lesson(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<domain::entities::LessonDto>, ApiError> {
    let response = state
        .get_reinforcement_lesson
        .execute(&auth.user_id)
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /me/dashboard/habits` — 200 (RN34/RN35/RN37).
pub async fn dashboard_habits(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<GetDashboardHabitsResponse>, ApiError> {
    let response = state
        .get_dashboard_habits
        .execute(&auth.user_id, Utc::now())
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /me/dashboard/mastery` — 200.
pub async fn dashboard_mastery(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<GetDashboardMasteryResponse>, ApiError> {
    let response = state
        .get_dashboard_mastery
        .execute(&auth.user_id, Utc::now())
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /me/dashboard/proximity` — 200 (RN36).
pub async fn dashboard_proximity(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<GetDashboardProximityResponse>, ApiError> {
    let response = state
        .get_dashboard_proximity
        .execute(&auth.user_id)
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `z.string().min(1).max(n).optional()` — ausente ⇒ `None` (sem issue);
/// presente inválido ⇒ issue no collector.
fn optional_string_range(
    object: &ObjectField<'_>,
    field: &str,
    min: usize,
    max: usize,
    issues: &mut IssueCollector,
) -> Option<Option<String>> {
    match object.raw(field) {
        RawField::Absent => Some(None),
        _ => object.string_range(field, min, max, issues).map(Some),
    }
}
