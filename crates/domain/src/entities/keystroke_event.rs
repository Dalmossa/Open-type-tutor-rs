//! Entidade KeystrokeEvent — port de `src/domain/entities/KeystrokeEvent.ts`.
//!
//! PRD §11: evento de tecla cru (o rastro que o `MetricsEngine` consome).
//! Imutável; `toJSON` da referência é exatamente o shape de props, então o
//! `Serialize` derives aqui é paritário (camelCase + EventType em caixa alta).

use serde::Serialize;

use crate::errors::ValidationError;

/// Tipo do evento de tecla (mesmos valores de wire da referência).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum EventType {
    #[serde(rename = "CORRECT")]
    Correct,
    #[serde(rename = "INCORRECT")]
    Incorrect,
    #[serde(rename = "CORRECTION")]
    Correction,
    #[serde(rename = "DEAD_KEY_COMPOSE")]
    DeadKeyCompose,
}

/// Parâmetros de criação — espelho de `KeystrokeEventProps`.
#[derive(Debug, Clone)]
pub struct KeystrokeEventProps {
    pub expected_key: String,
    pub typed_key: Option<String>,
    pub physical_key: String,
    pub logical_key: String,
    pub event_type: EventType,
    pub timestamp_ms: i64,
    pub latency_ms: Option<i64>,
    pub composed_character: Option<String>,
}

/// Evento de tecla. Em Rust o `EventType` é enum fechado — a validação
/// "EventType inválido" da referência é garantida pelo tipo.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeystrokeEvent {
    expected_key: String,
    typed_key: Option<String>,
    physical_key: String,
    logical_key: String,
    event_type: EventType,
    timestamp_ms: i64,
    latency_ms: Option<i64>,
    composed_character: Option<String>,
}

impl KeystrokeEvent {
    /// Cria um evento validado (timestamp ≥ 0; latency ≥ 0 ou null).
    pub fn create(props: KeystrokeEventProps) -> Result<Self, ValidationError> {
        if props.timestamp_ms < 0 {
            return Err(ValidationError::new("Timestamp deve ser não-negativo"));
        }
        if props.latency_ms.is_some_and(|latency| latency < 0) {
            return Err(ValidationError::new(
                "Latency deve ser não-negativo ou null",
            ));
        }
        Ok(Self {
            expected_key: props.expected_key,
            typed_key: props.typed_key,
            physical_key: props.physical_key,
            logical_key: props.logical_key,
            event_type: props.event_type,
            timestamp_ms: props.timestamp_ms,
            latency_ms: props.latency_ms,
            composed_character: props.composed_character,
        })
    }

    pub fn expected_key(&self) -> &str {
        &self.expected_key
    }

    pub fn typed_key(&self) -> Option<&str> {
        self.typed_key.as_deref()
    }

    pub fn physical_key(&self) -> &str {
        &self.physical_key
    }

    pub fn logical_key(&self) -> &str {
        &self.logical_key
    }

    pub fn event_type(&self) -> EventType {
        self.event_type
    }

    pub fn timestamp_ms(&self) -> i64 {
        self.timestamp_ms
    }

    pub fn latency_ms(&self) -> Option<i64> {
        self.latency_ms
    }

    pub fn composed_character(&self) -> Option<&str> {
        self.composed_character.as_deref()
    }

    pub fn is_correct(&self) -> bool {
        self.event_type == EventType::Correct
    }

    pub fn is_incorrect(&self) -> bool {
        self.event_type == EventType::Incorrect
    }

    pub fn is_correction(&self) -> bool {
        self.event_type == EventType::Correction
    }

    pub fn is_dead_key_compose(&self) -> bool {
        self.event_type == EventType::DeadKeyCompose
    }

    /// Teclas de controle não contam como caractere (RN21/MetricsEngine):
    /// mesma lista física + regra do logicalKey "Backspace" da referência.
    pub fn is_control_key(&self) -> bool {
        const CONTROL_KEYS: [&str; 7] = [
            "Shift",
            "Control",
            "Alt",
            "Delete",
            "Tab",
            "CapsLock",
            "Backspace",
        ];
        CONTROL_KEYS.contains(&self.physical_key.as_str()) || self.logical_key == "Backspace"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(event_type: EventType) -> KeystrokeEventProps {
        KeystrokeEventProps {
            expected_key: "a".to_string(),
            typed_key: Some("a".to_string()),
            physical_key: "KeyA".to_string(),
            logical_key: "a".to_string(),
            event_type,
            timestamp_ms: 1000,
            latency_ms: Some(150),
            composed_character: None,
        }
    }

    #[test]
    fn deve_criar_keystroke_event_correct() {
        // PRD §11 - KeystrokeEvent value object
        let event = KeystrokeEvent::create(props(EventType::Correct)).unwrap();
        assert_eq!(event.expected_key(), "a");
        assert_eq!(event.typed_key(), Some("a"));
        assert_eq!(event.physical_key(), "KeyA");
        assert_eq!(event.logical_key(), "a");
        assert_eq!(event.event_type(), EventType::Correct);
        assert_eq!(event.timestamp_ms(), 1000);
        assert_eq!(event.latency_ms(), Some(150));
        assert_eq!(event.composed_character(), None);
    }

    #[test]
    fn deve_criar_keystroke_event_incorrect() {
        let mut p = props(EventType::Incorrect);
        p.typed_key = Some("s".to_string());
        p.physical_key = "KeyS".to_string();
        p.logical_key = "s".to_string();
        p.latency_ms = Some(200);
        let event = KeystrokeEvent::create(p).unwrap();
        assert_eq!(event.event_type(), EventType::Incorrect);
        assert_eq!(event.typed_key(), Some("s"));
    }

    #[test]
    fn deve_criar_keystroke_event_correction() {
        let event = KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: "a".to_string(),
            typed_key: None,
            physical_key: "Backspace".to_string(),
            logical_key: "Backspace".to_string(),
            event_type: EventType::Correction,
            timestamp_ms: 1000,
            latency_ms: None,
            composed_character: None,
        })
        .unwrap();
        assert_eq!(event.event_type(), EventType::Correction);
        assert_eq!(event.typed_key(), None);
        assert_eq!(event.latency_ms(), None);
    }

    #[test]
    fn deve_criar_keystroke_event_dead_key_compose() {
        let event = KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: "á".to_string(),
            typed_key: None,
            physical_key: "Quote".to_string(),
            logical_key: '\''.to_string(),
            event_type: EventType::DeadKeyCompose,
            timestamp_ms: 1000,
            latency_ms: None,
            composed_character: None,
        })
        .unwrap();
        assert_eq!(event.event_type(), EventType::DeadKeyCompose);
        assert_eq!(event.composed_character(), None);
    }

    #[test]
    fn dead_keys_devem_suportar_composed_character() {
        // PRD §11.3 - dead keys
        let event = KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: "á".to_string(),
            typed_key: Some("a".to_string()),
            physical_key: "KeyA".to_string(),
            logical_key: "a".to_string(),
            event_type: EventType::Correct,
            timestamp_ms: 1500,
            latency_ms: Some(200),
            composed_character: Some("á".to_string()),
        })
        .unwrap();
        assert_eq!(event.composed_character(), Some("á"));
        assert_eq!(event.logical_key(), "a");
        assert_eq!(event.expected_key(), "á");
    }

    #[test]
    fn deve_lancar_erro_para_timestamp_negativo() {
        let mut p = props(EventType::Correct);
        p.timestamp_ms = -1;
        assert_eq!(
            KeystrokeEvent::create(p).unwrap_err().to_string(),
            "Timestamp deve ser não-negativo"
        );
    }

    #[test]
    fn deve_lancar_erro_para_latency_negativa() {
        let mut p = props(EventType::Correct);
        p.latency_ms = Some(-1);
        assert_eq!(
            KeystrokeEvent::create(p).unwrap_err().to_string(),
            "Latency deve ser não-negativo ou null"
        );
    }

    #[test]
    fn predicados_refletem_apenas_o_event_type() {
        // PRD §11 - Predicados
        let correct = KeystrokeEvent::create(props(EventType::Correct)).unwrap();
        let mut p = props(EventType::Incorrect);
        p.typed_key = Some("s".to_string());
        let incorrect = KeystrokeEvent::create(p).unwrap();
        let correction = KeystrokeEvent::create(KeystrokeEventProps {
            typed_key: None,
            physical_key: "Backspace".to_string(),
            logical_key: "Backspace".to_string(),
            latency_ms: None,
            ..props(EventType::Correction)
        })
        .unwrap();
        let compose = KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: "á".to_string(),
            typed_key: None,
            physical_key: "Quote".to_string(),
            logical_key: '\''.to_string(),
            latency_ms: None,
            ..props(EventType::DeadKeyCompose)
        })
        .unwrap();

        assert!(correct.is_correct());
        assert!(!incorrect.is_correct());
        assert!(incorrect.is_incorrect());
        assert!(!correct.is_incorrect());
        assert!(correction.is_correction());
        assert!(!correct.is_correction());
        assert!(compose.is_dead_key_compose());
        assert!(!correct.is_dead_key_compose());
    }

    #[test]
    fn is_control_key_cobre_lista_fisica_e_logical_backspace() {
        let backspace = KeystrokeEvent::create(KeystrokeEventProps {
            typed_key: None,
            physical_key: "Backspace".to_string(),
            logical_key: "Backspace".to_string(),
            latency_ms: None,
            ..props(EventType::Correction)
        })
        .unwrap();
        assert!(backspace.is_control_key());

        let shift = KeystrokeEvent::create(KeystrokeEventProps {
            physical_key: "Shift".to_string(),
            ..props(EventType::Correct)
        })
        .unwrap();
        assert!(shift.is_control_key());

        let letter = KeystrokeEvent::create(props(EventType::Correct)).unwrap();
        assert!(!letter.is_control_key());
    }

    #[test]
    fn to_json_retorna_o_mesmo_formato_do_create() {
        // PRD §11 - serialização (camelCase + EventType caixa alta).
        let event = KeystrokeEvent::create(props(EventType::Correct)).unwrap();
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["expectedKey"], "a");
        assert_eq!(json["typedKey"], "a");
        assert_eq!(json["eventType"], "CORRECT");
        assert_eq!(json["timestampMs"], 1000);
        assert_eq!(json["latencyMs"], 150);
        assert_eq!(json["composedCharacter"], serde_json::Value::Null);
    }
}
