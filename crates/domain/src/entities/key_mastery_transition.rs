//! Entidade KeyMasteryTransition — port de
//! `src/domain/entities/KeyMasteryTransition.ts`.
//!
//! RN09/RN10 + ADR-020: registra quando o `masteryState` de uma tecla muda ao
//! fim de uma sessão — alimenta a timeline do dashboard sem varrer sessões por
//! request. Imutável.

use regex::Regex;
use serde::Serialize;

use crate::errors::ValidationError;
use crate::value_objects::{Layout, SessionId};

use super::MasteryState;

/// Parâmetros de criação — espelho de `KeyMasteryTransitionProps`.
#[derive(Debug, Clone)]
pub struct KeyMasteryTransitionProps {
    pub user_id: SessionId,
    pub logical_key: String,
    pub layout: Layout,
    /// Dia calendário local do usuário (YYYY-MM-DD, RN37).
    pub date: String,
    pub from: MasteryState,
    pub to: MasteryState,
}

/// DTO de resposta — espelho de `KeyMasteryTransitionDTO`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyMasteryTransitionDto {
    pub user_id: String,
    pub logical_key: String,
    pub layout: String,
    pub date: String,
    pub from: MasteryState,
    pub to: MasteryState,
}

/// Transição de mastery de uma tecla. Imutável.
#[derive(Debug, Clone)]
pub struct KeyMasteryTransition {
    user_id: SessionId,
    logical_key: String,
    layout: Layout,
    date: String,
    from: MasteryState,
    to: MasteryState,
}

impl KeyMasteryTransition {
    /// Cria validada (em Rust, userId/layout/MasteryState são válidos por
    /// construção; faltam tecla, data local e a regra from ≠ to).
    pub fn create(props: KeyMasteryTransitionProps) -> Result<Self, ValidationError> {
        if props.logical_key.is_empty() {
            return Err(ValidationError::new("logicalKey é obrigatório"));
        }
        if !local_date_regex().is_match(&props.date) {
            return Err(ValidationError::new(
                "date deve ser um dia calendário local YYYY-MM-DD (RN37)",
            ));
        }
        if props.from == props.to {
            return Err(ValidationError::new(
                "Transição deve mudar o masteryState (from !== to)",
            ));
        }
        Ok(Self {
            user_id: props.user_id,
            logical_key: props.logical_key,
            layout: props.layout,
            date: props.date,
            from: props.from,
            to: props.to,
        })
    }

    pub fn user_id(&self) -> &SessionId {
        &self.user_id
    }

    pub fn logical_key(&self) -> &str {
        &self.logical_key
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn date(&self) -> &str {
        &self.date
    }

    pub fn from(&self) -> MasteryState {
        self.from
    }

    pub fn to(&self) -> MasteryState {
        self.to
    }

    pub fn to_dto(&self) -> KeyMasteryTransitionDto {
        KeyMasteryTransitionDto {
            user_id: self.user_id.value().to_string(),
            logical_key: self.logical_key.clone(),
            layout: self.layout.value().to_string(),
            date: self.date.clone(),
            from: self.from,
            to: self.to,
        }
    }
}

fn local_date_regex() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\d{4}-\d{2}-\d{2}$").expect("regex de data local é válida por construção")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_id() -> SessionId {
        SessionId::generate()
    }

    fn abnt2() -> Layout {
        Layout::create("ABNT2").unwrap()
    }

    #[test]
    fn cria_transicao_com_from_to_diferentes_tecla_e_layout() {
        let transition = KeyMasteryTransition::create(KeyMasteryTransitionProps {
            user_id: user_id(),
            logical_key: "a".to_string(),
            layout: abnt2(),
            date: "2026-01-01".to_string(),
            from: MasteryState::Learning,
            to: MasteryState::Consolidating,
        })
        .unwrap();

        assert_eq!(transition.logical_key(), "a");
        assert!(transition.layout().equals(&abnt2()));
        assert_eq!(transition.date(), "2026-01-01");
        assert_eq!(transition.from(), MasteryState::Learning);
        assert_eq!(transition.to(), MasteryState::Consolidating);
    }

    #[test]
    fn rejeita_transicao_onde_o_estado_nao_muda() {
        let err = KeyMasteryTransition::create(KeyMasteryTransitionProps {
            user_id: user_id(),
            logical_key: "a".to_string(),
            layout: abnt2(),
            date: "2026-01-01".to_string(),
            from: MasteryState::Mastered,
            to: MasteryState::Mastered,
        })
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Transição deve mudar o masteryState (from !== to)"
        );
    }

    #[test]
    fn valida_logical_key_e_data_local_rn37() {
        let err = KeyMasteryTransition::create(KeyMasteryTransitionProps {
            user_id: user_id(),
            logical_key: "".to_string(),
            layout: abnt2(),
            date: "2026-01-01".to_string(),
            from: MasteryState::Learning,
            to: MasteryState::Weak,
        })
        .unwrap_err();
        assert_eq!(err.to_string(), "logicalKey é obrigatório");

        let err = KeyMasteryTransition::create(KeyMasteryTransitionProps {
            user_id: user_id(),
            logical_key: "a".to_string(),
            layout: abnt2(),
            date: "01/01/2026".to_string(),
            from: MasteryState::Learning,
            to: MasteryState::Weak,
        })
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "date deve ser um dia calendário local YYYY-MM-DD (RN37)"
        );
    }

    #[test]
    fn to_dto_serializa_com_campos_camel_case() {
        let uid = user_id();
        let transition = KeyMasteryTransition::create(KeyMasteryTransitionProps {
            user_id: uid.clone(),
            logical_key: "a".to_string(),
            layout: abnt2(),
            date: "2026-01-01".to_string(),
            from: MasteryState::Learning,
            to: MasteryState::Mastered,
        })
        .unwrap();
        let json = serde_json::to_value(transition.to_dto()).unwrap();
        assert_eq!(json["userId"], uid.value());
        assert_eq!(json["logicalKey"], "a");
        assert_eq!(json["layout"], "ABNT2");
        assert_eq!(json["date"], "2026-01-01");
        assert_eq!(json["from"], "LEARNING");
        assert_eq!(json["to"], "MASTERED");
    }
}
