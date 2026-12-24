//! Repositórios SQLite (F3.3) — ports de `domain::repositories` implementados
//! com `rusqlite` sobre a conexão compartilhada (ADR-030: chamadas síncronas,
//! `Arc<Mutex<Connection>>`, WAL).
//!
//! Paridade com os `TypeOrm*Repository` da referência (fonte: código TS +
//! dump do banco vivo de 2026-12-24):
//! - **Datas**: ISO-8601 UTC com milissegundos e `Z` (`toISOString` da
//!   referência via `dateTime.ts`), exceto `admin_settings.updatedAt`
//!   (formato datetime do TypeORM `YYYY-MM-DD HH:MM:SS` — ver `admin_settings`);
//! - **JSON**: camelCase (`metrics`, `keystrokes`, `targetKeys`,
//!   `keysPracticed`, `keyCounts`, `insecureKeys`);
//! - **Booleanos**: inteiros 0/1 (colunas `discomfortReported`,
//!   `macroBreakEnabled`);
//! - **Upserts**: `repo.save` do TypeORM (insert-or-update por chave);
//!   `KeyPerformance`/`Progress` preservam o `id` existente via chave natural
//!   (`ON CONFLICT ... DO UPDATE` sem tocar no `id`);
//! - **Ordenações**: `typing_sessions` por `id ASC`; `key_mastery_transition`
//!   por `date ASC, id ASC`; `progress_cards` latest por `date DESC`.

pub mod admin_settings;
pub mod daily_metrics_aggregate;
pub mod key_mastery_transition;
pub mod key_performance;
pub mod lesson;
pub mod password_reset_token;
pub mod practice_pacing;
pub mod progress;
pub mod progress_card;
pub mod typing_session;
pub mod user;
pub mod user_profile;

use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use domain::entities::{LessonDifficulty, LessonType, MasteryState, SessionState, UserRole};
use domain::errors::RepoError;
use domain::value_objects::{Layout, PedagogicalPhase};
use domain::wire::to_iso_string;
use rusqlite::Connection;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Conexão compartilhada entre repositórios (ADR-030).
pub type SharedConnection = Arc<Mutex<Connection>>;

/// Empacota uma conexão para compartilhamento.
pub fn new_shared_connection(conn: Connection) -> SharedConnection {
    Arc::new(Mutex::new(conn))
}

/// Lock com recuperação de envenenamento: cada statement SQLite é atômico por
/// si; um panic em outra operação não pode derrubar o repositório.
pub fn lock_conn(conn: &SharedConnection) -> MutexGuard<'_, Connection> {
    conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---------------------------------------------------------------------------
// Helpers de linha (datas, booleanos, JSON, enums)

/// `Date | null` → ISO string ou NULL (o `toIsoOrNull` da referência).
pub(crate) fn iso_or_null(date: Option<DateTime<Utc>>) -> Option<String> {
    date.map(to_iso_string)
}

/// String ISO → `DateTime` (o `fromIso` da referência). Erro sanitizado com
/// contexto (linha corrompida ⇒ 500 na borda, como o `SyntaxError` do
/// `new Date(value)`... que na referência produz `Invalid Date` silencioso —
/// aqui falhamos explícito, divergência segura registrada no TASK_PROGRESS).
pub(crate) fn parse_iso_or_null(
    value: Option<String>,
    context: &str,
) -> Result<Option<DateTime<Utc>>, RepoError> {
    match value {
        None => Ok(None),
        Some(raw) => DateTime::parse_from_rfc3339(&raw)
            .map(|dt| Some(dt.with_timezone(&Utc)))
            .map_err(|e| RepoError::new(format!("{context}: data ISO inválida ({e})"))),
    }
}

/// Booleano de domínio ↔ inteiro 0/1 (colunas `boolean` do SQLite).
pub(crate) fn bool_to_i64(value: bool) -> i64 {
    i64::from(value)
}

pub(crate) fn i64_to_bool(value: i64) -> bool {
    value != 0
}

/// Serializa para coluna JSON (camelCase pelos `Serialize` de domínio).
pub(crate) fn to_json_text<T: Serialize + ?Sized>(
    value: &T,
    context: &str,
) -> Result<String, RepoError> {
    serde_json::to_string(value)
        .map_err(|e| RepoError::new(format!("{context}: serialização JSON falhou ({e})")))
}

/// Desserializa coluna JSON.
pub(crate) fn from_json_text<T: DeserializeOwned>(
    text: &str,
    context: &str,
) -> Result<T, RepoError> {
    serde_json::from_str(text)
        .map_err(|e| RepoError::new(format!("{context}: JSON inválido ({e})")))
}

fn parse_err(context: &str, value: &str) -> RepoError {
    RepoError::new(format!("{context}: valor inesperado '{value}'"))
}

/// `"IDLE"|"RUNNING"|"PAUSED"|"COMPLETED"|"ABANDONED"` → `SessionState`.
///
/// Divergência segura da referência: o `fromRow` tipográfico faz cast cru
/// (`row.state as ...`); aqui linha corrompida vira erro explícito (500 na
/// borda) em vez de seguir adiante com estado inválido.
pub(crate) fn parse_session_state(value: &str) -> Result<SessionState, RepoError> {
    match value {
        "IDLE" => Ok(SessionState::Idle),
        "RUNNING" => Ok(SessionState::Running),
        "PAUSED" => Ok(SessionState::Paused),
        "COMPLETED" => Ok(SessionState::Completed),
        "ABANDONED" => Ok(SessionState::Abandoned),
        other => Err(parse_err("typing_sessions.state", other)),
    }
}

pub(crate) fn parse_mastery_state(value: &str) -> Result<MasteryState, RepoError> {
    match value {
        "UNKNOWN" => Ok(MasteryState::Unknown),
        "LEARNING" => Ok(MasteryState::Learning),
        "CONSOLIDATING" => Ok(MasteryState::Consolidating),
        "MASTERED" => Ok(MasteryState::Mastered),
        "WEAK" => Ok(MasteryState::Weak),
        other => Err(parse_err("key_performances.masteryState", other)),
    }
}

pub(crate) fn parse_layout(value: &str) -> Result<Layout, RepoError> {
    Layout::create(value).map_err(|e| RepoError::new(e.to_string()))
}

pub(crate) fn parse_phase(value: &str, context: &str) -> Result<PedagogicalPhase, RepoError> {
    PedagogicalPhase::create(value).map_err(|e| RepoError::new(format!("{context}: {e}")))
}

pub(crate) fn parse_lesson_type(value: &str) -> Result<LessonType, RepoError> {
    match value {
        "INTRODUCTION" => Ok(LessonType::Introduction),
        "PRACTICE" => Ok(LessonType::Practice),
        "REINFORCEMENT" => Ok(LessonType::Reinforcement),
        "ASSESSMENT" => Ok(LessonType::Assessment),
        other => Err(parse_err("lessons.type", other)),
    }
}

pub(crate) fn parse_lesson_difficulty(value: &str) -> Result<LessonDifficulty, RepoError> {
    match value {
        "GUIDED" => Ok(LessonDifficulty::Guided),
        "REINFORCEMENT" => Ok(LessonDifficulty::Reinforcement),
        "FREE" => Ok(LessonDifficulty::Free),
        other => Err(parse_err("lessons.difficulty", other)),
    }
}

pub(crate) fn parse_event_type(value: &str) -> Result<domain::entities::EventType, RepoError> {
    match value {
        "CORRECT" => Ok(domain::entities::EventType::Correct),
        "INCORRECT" => Ok(domain::entities::EventType::Incorrect),
        "CORRECTION" => Ok(domain::entities::EventType::Correction),
        "DEAD_KEY_COMPOSE" => Ok(domain::entities::EventType::DeadKeyCompose),
        other => Err(parse_err("keystrokes.eventType", other)),
    }
}

pub(crate) fn parse_role(value: &str) -> Result<UserRole, RepoError> {
    match value {
        "user" => Ok(UserRole::User),
        "admin" => Ok(UserRole::Admin),
        other => Err(parse_err("users.role", other)),
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use crate::database::migrate;

    /// Conexão `:memory:` com schema aplicado (sem seeds — cada teste semeia o
    /// que precisa).
    pub fn memory_connection() -> SharedConnection {
        let conn = Connection::open_in_memory().expect("banco em memória");
        migrate(&conn).expect("schema em memória");
        new_shared_connection(conn)
    }

    /// Conexão em memória **com seeds** (currículo — para testes de lições).
    pub fn memory_connection_seeded() -> SharedConnection {
        let conn = Connection::open_in_memory().expect("banco em memória");
        migrate(&conn).expect("schema em memória");
        crate::database::migrate::seed(&conn).expect("seeds em memória");
        new_shared_connection(conn)
    }
}
