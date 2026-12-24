//! Rotas de sessão — espelho de `sessionNestController.ts` (`/sessions`,
//! `AuthGuard` no nível do grupo).
//!
//! Status: start **201**; pause/resume/abandon/submit **200**.
//! Posse (RN16/RN17): `assertSessionOwner` no use case — 403
//! `SESSION_NOT_OWNED` vem do domínio, não da borda.
//!
//! `submitSessionSchema` é o mais complexo dos validators da referência:
//! array de keystrokes estritos com `superRefine` (expectedKey vazio é
//! legítimo **somente** em `DEAD_KEY_COMPOSE` — TASK-084) e campos
//! nullable/optional (`typedKey`, `latencyMs`, `composedCharacter`). Os
//! paths dos issues seguem o Zod: `keystrokes.N.campo`.

use application::dtos::session::{
    EventTypeInput, KeystrokeEventInput, SessionCommandDto, SessionCommandResponse,
    StartTypingSessionDto, SubmitTypingSessionDto, SubmitTypingSessionResponse,
};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use chrono::Utc;

use crate::error::ApiError;
use crate::guards::AuthUser;
use crate::state::AppState;
use crate::validation::{Issue, IssueCollector, ObjectField, RawField, parse_json_body};

/// `POST /sessions` — 201 `SessionCommandResponseDTO`.
pub async fn start(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<(StatusCode, Json<SessionCommandResponse>), ApiError> {
    let body = parse_json_body(headers.get(axum::http::header::CONTENT_TYPE), &bytes)?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // startSessionSchema: { lessonId: uuidv4 }.strict()
    object.check_strict(&["lessonId"], &mut issues);
    let lesson_id = object.uuid("lessonId", &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }

    let response = state
        .start_session
        .execute(
            &StartTypingSessionDto {
                user_id: auth.user_id.clone(),
                lesson_id: lesson_id.unwrap_or_default(),
            },
            Utc::now(),
        )
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(response)))
}

/// Valida o param `sessionId` (uuidv4 strict) — helper dos comandos.
fn session_id_from_params(
    params: &std::collections::HashMap<String, String>,
) -> Result<String, ApiError> {
    let value = serde_json::Value::Object(
        params
            .iter()
            .map(|(key, value)| (key.clone(), serde_json::Value::String(value.clone())))
            .collect(),
    );
    let object = ObjectField::new(&value);
    let mut issues = IssueCollector::new();
    // sessionIdParamsSchema: { sessionId: uuidv4 }.strict()
    let session_id = object.uuid("sessionId", &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_api_error());
    }
    Ok(session_id.unwrap_or_default())
}

/// `POST /sessions/:sessionId/pause` — 200.
pub async fn pause(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(params): Path<std::collections::HashMap<String, String>>,
) -> Result<Json<SessionCommandResponse>, ApiError> {
    command(&state, &auth, &params, Command::Pause).await
}

/// `POST /sessions/:sessionId/resume` — 200.
pub async fn resume(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(params): Path<std::collections::HashMap<String, String>>,
) -> Result<Json<SessionCommandResponse>, ApiError> {
    command(&state, &auth, &params, Command::Resume).await
}

/// `POST /sessions/:sessionId/abandon` — 200.
pub async fn abandon(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(params): Path<std::collections::HashMap<String, String>>,
) -> Result<Json<SessionCommandResponse>, ApiError> {
    command(&state, &auth, &params, Command::Abandon).await
}

enum Command {
    Pause,
    Resume,
    Abandon,
}

async fn command(
    state: &AppState,
    auth: &AuthUser,
    params: &std::collections::HashMap<String, String>,
    command: Command,
) -> Result<Json<SessionCommandResponse>, ApiError> {
    let session_id = session_id_from_params(params)?;
    let dto = SessionCommandDto {
        user_id: auth.user_id.clone(),
        session_id,
    };
    let response = match command {
        Command::Pause => state.pause_session.execute(&dto, Utc::now()),
        Command::Resume => state.resume_session.execute(&dto, Utc::now()),
        Command::Abandon => state.abandon_session.execute(&dto, Utc::now()),
    }
    .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `POST /sessions/:sessionId/submit` — 200
/// `SubmitTypingSessionResponseDTO` (RN14 idempotente no use case).
pub async fn submit(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(params): Path<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<SubmitTypingSessionResponse>, ApiError> {
    let session_id = session_id_from_params(&params)?;
    let body = parse_json_body(headers.get(axum::http::header::CONTENT_TYPE), &bytes)?;
    let object = ObjectField::new(&body);
    let mut issues = IssueCollector::new();
    // submitSessionSchema: { keystrokes: array(keystrokeSchema) }.strict()
    object.check_strict(&["keystrokes"], &mut issues);

    let keystrokes = match body.get("keystrokes") {
        Some(serde_json::Value::Array(items)) => {
            let mut result = Vec::with_capacity(items.len());
            let mut ok = true;
            for (index, item) in items.iter().enumerate() {
                match validate_keystroke(index, item, &mut issues) {
                    Some(keystroke) => result.push(keystroke),
                    None => ok = false,
                }
            }
            if !ok {
                return Err(issues.into_api_error());
            }
            result
        }
        Some(_) => {
            issues.push(Issue::new(
                "keystrokes",
                "invalid_type",
                "Campo com tipo inválido",
            ));
            return Err(issues.into_api_error());
        }
        None => {
            issues.push(Issue::new(
                "keystrokes",
                "invalid_type",
                "Campo com tipo inválido",
            ));
            return Err(issues.into_api_error());
        }
    };

    let response = state
        .submit_session
        .execute(
            &SubmitTypingSessionDto {
                user_id: auth.user_id.clone(),
                session_id,
                keystrokes,
            },
            Utc::now(),
        )
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// Valida um item do array `keystrokes` — espelho de `keystrokeSchema`
/// (strict + superRefine). Paths: `keystrokes.N.campo`.
fn validate_keystroke(
    index: usize,
    item: &serde_json::Value,
    issues: &mut IssueCollector,
) -> Option<KeystrokeEventInput> {
    if !item.is_object() {
        issues.push(Issue::new(
            format!("keystrokes.{index}"),
            "invalid_type",
            "Campo com tipo inválido",
        ));
        return None;
    }
    let object = ObjectField::new(item);
    let mut item_issues = IssueCollector::new();
    // keystrokeSchema strict: os 8 campos do schema.
    object.check_strict(
        &[
            "expectedKey",
            "typedKey",
            "physicalKey",
            "logicalKey",
            "eventType",
            "timestampMs",
            "latencyMs",
            "composedCharacter",
        ],
        &mut item_issues,
    );

    let expected_key = object.string("expectedKey", &mut item_issues);
    let physical_key = object.string_min("physicalKey", 1, None, &mut item_issues);
    let logical_key = object.string_min("logicalKey", 1, None, &mut item_issues);
    let event_type = object.enum_field(
        "eventType",
        &["CORRECT", "INCORRECT", "CORRECTION", "DEAD_KEY_COMPOSE"],
        &mut item_issues,
    );
    let timestamp_ms = object.nonnegative_integer("timestampMs", &mut item_issues);

    // nullable().optional(): ausente/null ⇒ None; tipo errado ⇒ invalid_type.
    let typed_key = nullable_string(&object, "typedKey", &mut item_issues);
    let latency_ms = nullable_integer(&object, "latencyMs", &mut item_issues);
    let composed_character = nullable_string(&object, "composedCharacter", &mut item_issues);

    // superRefine (TASK-084): expectedKey vazio é legítimo somente em
    // DEAD_KEY_COMPOSE; nos demais eventos, min 1 (too_small de string).
    let is_dead_key_compose = event_type.as_deref() == Some("DEAD_KEY_COMPOSE");
    if let Some(expected) = &expected_key
        && expected.is_empty()
        && !is_dead_key_compose
    {
        item_issues.push(Issue::new(
            "expectedKey",
            "too_small",
            "Texto muito curto para o campo",
        ));
    }

    if !item_issues.is_empty() {
        // Repropaga com prefixo do índice (paths `keystrokes.N.campo`).
        for issue in item_issues.issues() {
            issues.push(Issue::new(
                format!("keystrokes.{index}.{}", issue.path),
                issue.code,
                issue.message.clone(),
            ));
        }
        return None;
    }

    Some(KeystrokeEventInput {
        expected_key: expected_key.unwrap_or_default(),
        typed_key: typed_key.flatten(),
        physical_key: physical_key.unwrap_or_default(),
        logical_key: logical_key.unwrap_or_default(),
        event_type: match event_type.as_deref() {
            Some("CORRECT") => EventTypeInput::Correct,
            Some("INCORRECT") => EventTypeInput::Incorrect,
            Some("CORRECTION") => EventTypeInput::Correction,
            _ => EventTypeInput::DeadKeyCompose,
        },
        timestamp_ms: timestamp_ms.unwrap_or_default(),
        latency_ms: latency_ms.flatten(),
        composed_character: composed_character.flatten(),
    })
}

/// `z.string().nullable().optional()` — `Option<Option<String>>`:
/// `None` = ausente, `Some(None)` = null, `Some(Some(v))` = valor.
fn nullable_string(
    object: &ObjectField<'_>,
    field: &str,
    issues: &mut IssueCollector,
) -> Option<Option<String>> {
    match object.raw(field) {
        RawField::Absent | RawField::Null => Some(None),
        RawField::Value(serde_json::Value::String(text)) => Some(Some(text.clone())),
        RawField::Value(_) => {
            issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
            None
        }
    }
}

/// `z.number().nullable().optional()` com `nonnegative` (latencyMs).
fn nullable_integer(
    object: &ObjectField<'_>,
    field: &str,
    issues: &mut IssueCollector,
) -> Option<Option<i64>> {
    match object.raw(field) {
        RawField::Absent | RawField::Null => Some(None),
        RawField::Value(serde_json::Value::Number(number)) => match number.as_i64() {
            Some(value) if value >= 0 => Some(Some(value)),
            Some(_) => {
                issues.push(Issue::new(
                    field,
                    "too_small",
                    "Valor muito baixo para o campo",
                ));
                None
            }
            None => {
                issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
                None
            }
        },
        RawField::Value(_) => {
            issues.push(Issue::new(field, "invalid_type", "Campo com tipo inválido"));
            None
        }
    }
}

// `Issue::json` é pub(crate) via validation; aqui só precisamos construir.
#[allow(dead_code)]
fn _issue_use(issue: Issue) -> String {
    issue.path
}
