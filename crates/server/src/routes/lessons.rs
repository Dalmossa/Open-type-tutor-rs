//! Rotas de lições — espelho de `lessonNestController.ts` (`/lessons`,
//! `AuthGuard` no nível do grupo).
//!
//! Query `listLessonsQuerySchema` **não é strict** (params desconhecidos são
//! ignorados — diferente dos bodies): `level` é `z.coerce.number().int().min(1)`
//! (string `"2"` ⇒ 2; `"abc"` ⇒ invalid_type), `type`/`layout` são enums.
//! Params `lessonIdParamsSchema` é strict uuidv4 — o router só casa a rota
//! quando o param existe, então a única falha é formato (422 "Identificador
//! inválido").

use application::dtos::lesson::{LessonTypeInput, ListLessonsDto};
use axum::Json;
use axum::extract::{Path, Query, State};
use domain::entities::LessonDto;

use crate::error::ApiError;
use crate::guards::AuthUser;
use crate::state::AppState;
use crate::validation::{IssueCollector, ObjectField, coerce_query_integer};

/// `GET /lessons` — 200 `LessonDTO[]`.
pub async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Vec<LessonDto>>, ApiError> {
    // Query vira Value para reaproveitar os helpers de issue (paths/códigos
    // idênticos aos do Zod).
    let mut map = serde_json::Map::new();
    for (key, value) in &query {
        map.insert(key.clone(), serde_json::Value::String(value.clone()));
    }
    let value = serde_json::Value::Object(map);
    let object = ObjectField::new(&value);
    let mut issues = IssueCollector::new();

    // level: coerce number int min 1 (opcional — ausente não é issue).
    let level = coerce_query_integer(&object, "level", &mut issues);
    if let Some(level) = level
        && level < 1
    {
        issues.push(crate::validation::Issue::new(
            "level",
            "too_small",
            "Valor muito baixo para o campo",
        ));
    }

    // type/layout: enums opcionais (ausente não é issue).
    let mut r#type = None;
    if query.contains_key("type") {
        r#type = object.enum_field("type", LESSON_TYPES, &mut issues);
    }
    let mut layout = None;
    if query.contains_key("layout") {
        layout = object.enum_field("layout", LAYOUTS, &mut issues);
    }
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let filters = ListLessonsDto {
        level,
        r#type: r#type.and_then(parse_lesson_type),
        layout,
    };
    let lessons = state
        .list_lessons
        .execute(&auth.user_id, &filters)
        .map_err(ApiError::from)?;
    Ok(Json(lessons))
}

const LESSON_TYPES: &[&str] = &["INTRODUCTION", "PRACTICE", "REINFORCEMENT", "ASSESSMENT"];
const LAYOUTS: &[&str] = &["ABNT2", "US-INTERNATIONAL"];

fn parse_lesson_type(value: String) -> Option<LessonTypeInput> {
    match value.as_str() {
        "INTRODUCTION" => Some(LessonTypeInput::Introduction),
        "PRACTICE" => Some(LessonTypeInput::Practice),
        "REINFORCEMENT" => Some(LessonTypeInput::Reinforcement),
        "ASSESSMENT" => Some(LessonTypeInput::Assessment),
        _ => None,
    }
}

/// `GET /lessons/:id` — 200 `LessonDTO` (404 `LESSON_NOT_FOUND` do use case).
pub async fn get_by_id(
    State(state): State<AppState>,
    Path(params): Path<std::collections::HashMap<String, String>>,
) -> Result<Json<LessonDto>, ApiError> {
    // lessonIdParamsSchema: { id: uuidv4 }.strict() — o param sempre existe
    // (o router só casa com ele presente); falha possível: formato.
    let value = serde_json::Value::Object(
        params
            .iter()
            .map(|(key, value)| (key.clone(), serde_json::Value::String(value.clone())))
            .collect(),
    );
    let object = ObjectField::new(&value);
    let mut issues = IssueCollector::new();
    let id = object.uuid("id", &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let lesson = state
        .get_lesson
        .execute(&id.unwrap_or_default())
        .map_err(ApiError::from)?;
    Ok(Json(lesson))
}
