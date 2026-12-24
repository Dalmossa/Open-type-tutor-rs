//! DTOs de sessão — espelhos de `src/application/dtos/SessionDTOs.ts`.
//!
//! `SessionMetricsWire` leva a flag `insufficientData` **explícita** (RN22): o
//! cliente precisa da decisão e, antes desta distinção, a reimplementava com
//! literais próprios no `typing-interface.tsx`. O `toJSON` de domínio (sem
//! flag) e o wire (com flag) são shapes distintos de propósito.

use domain::entities::SessionState;
use serde::{Deserialize, Serialize};

/// `StartTypingSessionDTO` — entrada de `POST /sessions`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartTypingSessionDto {
    pub user_id: String,
    pub lesson_id: String,
}

/// `SessionCommandDTO` — entrada de pause/resume/abandon.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCommandDto {
    pub user_id: String,
    pub session_id: String,
}

/// `SessionCommandResponseDTO` — saída dos comandos de sessão.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCommandResponse {
    pub session_id: String,
    pub state: SessionState,
}

/// Evento de tecla como vai no fio (entrada do submit). Mesmos campos de
/// `KeystrokeEventProps` da referência (camelCase).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeystrokeEventInput {
    pub expected_key: String,
    pub typed_key: Option<String>,
    pub physical_key: String,
    pub logical_key: String,
    pub event_type: EventTypeInput,
    pub timestamp_ms: i64,
    pub latency_ms: Option<i64>,
    pub composed_character: Option<String>,
}

/// `eventType` no fio (valores caixa-alta da referência).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum EventTypeInput {
    #[serde(rename = "CORRECT")]
    Correct,
    #[serde(rename = "INCORRECT")]
    Incorrect,
    #[serde(rename = "CORRECTION")]
    Correction,
    #[serde(rename = "DEAD_KEY_COMPOSE")]
    DeadKeyCompose,
}

impl EventTypeInput {
    pub fn to_domain(&self) -> domain::entities::EventType {
        match self {
            Self::Correct => domain::entities::EventType::Correct,
            Self::Incorrect => domain::entities::EventType::Incorrect,
            Self::Correction => domain::entities::EventType::Correction,
            Self::DeadKeyCompose => domain::entities::EventType::DeadKeyCompose,
        }
    }
}

/// `SubmitTypingSessionDTO` — entrada de `POST /sessions/:id/submit`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitTypingSessionDto {
    pub user_id: String,
    pub session_id: String,
    pub keystrokes: Vec<KeystrokeEventInput>,
}

/// Métricas como vão no fio (RN22): os 10 campos de props + `insufficientData`.
/// `SessionMetricsProps` fica de fora de propósito — a flag é derivada, nunca
/// armazenada (salvar criaria um segundo valor que pode divergir).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMetricsWire {
    pub characters_typed: i64,
    pub correct_characters: i64,
    pub incorrect_characters: i64,
    pub corrected_errors: i64,
    pub final_uncorrected_errors: i64,
    #[serde(with = "domain::wire::parity_f64")]
    pub accuracy: f64,
    #[serde(with = "domain::wire::parity_f64")]
    pub gross_wpm: f64,
    #[serde(with = "domain::wire::parity_f64")]
    pub net_wpm: f64,
    pub active_duration_ms: i64,
    #[serde(with = "domain::wire::parity_f64")]
    pub average_latency_ms: f64,
    pub insufficient_data: bool,
}

impl SessionMetricsWire {
    pub fn from_metrics(metrics: &domain::entities::SessionMetrics) -> Self {
        Self {
            characters_typed: metrics.characters_typed(),
            correct_characters: metrics.correct_characters(),
            incorrect_characters: metrics.incorrect_characters(),
            corrected_errors: metrics.corrected_errors(),
            final_uncorrected_errors: metrics.final_uncorrected_errors(),
            accuracy: metrics.accuracy(),
            gross_wpm: metrics.gross_wpm(),
            net_wpm: metrics.net_wpm(),
            active_duration_ms: metrics.active_duration_ms(),
            average_latency_ms: metrics.average_latency_ms(),
            insufficient_data: metrics.is_insufficient_data(),
        }
    }
}

/// `SubmitTypingSessionResponseDTO` — saída do submit (`state` sempre
/// `"COMPLETED"`, como na referência).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitTypingSessionResponse {
    pub session_id: String,
    pub state: SessionState,
    pub metrics: SessionMetricsWire,
}
