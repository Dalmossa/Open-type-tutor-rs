//! Value Object PedagogicalPhase — port de
//! `src/domain/value-objects/PedagogicalPhase.ts`.
//!
//! RN25: fases do currículo pedagógico, com ordem, navegação e validação.

use crate::errors::ValidationError;

/// As sete fases do currículo, na ordem pedagógica (RN25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PedagogicalPhase {
    ErgonomicsSetup,
    HomeRow,
    UpperLowerRows,
    WordFixation,
    Accentuation,
    LongTexts,
    NumericKeypad,
}

impl PedagogicalPhase {
    /// Todas as fases em ordem — `PedagogicalPhase.getAll()` da referência.
    pub const ALL: [PedagogicalPhase; 7] = [
        PedagogicalPhase::ErgonomicsSetup,
        PedagogicalPhase::HomeRow,
        PedagogicalPhase::UpperLowerRows,
        PedagogicalPhase::WordFixation,
        PedagogicalPhase::Accentuation,
        PedagogicalPhase::LongTexts,
        PedagogicalPhase::NumericKeypad,
    ];

    /// Cria a partir do nome da fase (correspondência exata, como
    /// `VALID_PHASES.includes` na referência).
    pub fn create(value: &str) -> Result<Self, ValidationError> {
        match value {
            "ERGONOMICS_SETUP" => Ok(Self::ErgonomicsSetup),
            "HOME_ROW" => Ok(Self::HomeRow),
            "UPPER_LOWER_ROWS" => Ok(Self::UpperLowerRows),
            "WORD_FIXATION" => Ok(Self::WordFixation),
            "ACCENTUATION" => Ok(Self::Accentuation),
            "LONG_TEXTS" => Ok(Self::LongTexts),
            "NUMERIC_KEYPAD" => Ok(Self::NumericKeypad),
            _ => Err(ValidationError::new("Fase pedagógica inválida")),
        }
    }

    /// Nome de wire (`toString`/`toJSON`/DTO).
    pub fn value(&self) -> &'static str {
        match self {
            Self::ErgonomicsSetup => "ERGONOMICS_SETUP",
            Self::HomeRow => "HOME_ROW",
            Self::UpperLowerRows => "UPPER_LOWER_ROWS",
            Self::WordFixation => "WORD_FIXATION",
            Self::Accentuation => "ACCENTUATION",
            Self::LongTexts => "LONG_TEXTS",
            Self::NumericKeypad => "NUMERIC_KEYPAD",
        }
    }

    /// RN25 - ordem da fase (0…6).
    pub fn get_order(&self) -> i64 {
        match self {
            Self::ErgonomicsSetup => 0,
            Self::HomeRow => 1,
            Self::UpperLowerRows => 2,
            Self::WordFixation => 3,
            Self::Accentuation => 4,
            Self::LongTexts => 5,
            Self::NumericKeypad => 6,
        }
    }

    /// RN25 - fase seguinte (null na última).
    pub fn get_next(&self) -> Option<PedagogicalPhase> {
        match self {
            Self::ErgonomicsSetup => Some(Self::HomeRow),
            Self::HomeRow => Some(Self::UpperLowerRows),
            Self::UpperLowerRows => Some(Self::WordFixation),
            Self::WordFixation => Some(Self::Accentuation),
            Self::Accentuation => Some(Self::LongTexts),
            Self::LongTexts => Some(Self::NumericKeypad),
            Self::NumericKeypad => None,
        }
    }

    /// RN25 - fase anterior (null na primeira).
    pub fn get_previous(&self) -> Option<PedagogicalPhase> {
        match self {
            Self::ErgonomicsSetup => None,
            Self::HomeRow => Some(Self::ErgonomicsSetup),
            Self::UpperLowerRows => Some(Self::HomeRow),
            Self::WordFixation => Some(Self::UpperLowerRows),
            Self::Accentuation => Some(Self::WordFixation),
            Self::LongTexts => Some(Self::Accentuation),
            Self::NumericKeypad => Some(Self::LongTexts),
        }
    }

    pub fn equals(&self, other: &PedagogicalPhase) -> bool {
        self == other
    }
}

impl std::fmt::Display for PedagogicalPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.value())
    }
}

impl serde::Serialize for PedagogicalPhase {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rn25_deve_criar_fases_validas() {
        let home = PedagogicalPhase::create("HOME_ROW").unwrap();
        assert_eq!(home.value(), "HOME_ROW");
        let accentuation = PedagogicalPhase::create("ACCENTUATION").unwrap();
        assert_eq!(accentuation.value(), "ACCENTUATION");
    }

    #[test]
    fn rn25_deve_lancar_erro_para_fase_invalida() {
        assert_eq!(
            PedagogicalPhase::create("INVALID_PHASE")
                .unwrap_err()
                .to_string(),
            "Fase pedagógica inválida"
        );
        assert!(PedagogicalPhase::create("").is_err());
    }

    #[test]
    fn rn25_ordem_das_fases() {
        assert_eq!(
            PedagogicalPhase::create("ERGONOMICS_SETUP")
                .unwrap()
                .get_order(),
            0
        );
        assert_eq!(PedagogicalPhase::create("HOME_ROW").unwrap().get_order(), 1);
        assert_eq!(
            PedagogicalPhase::create("NUMERIC_KEYPAD")
                .unwrap()
                .get_order(),
            6
        );
    }

    #[test]
    fn rn25_all_retorna_as_sete_fases_em_ordem() {
        let phases = PedagogicalPhase::ALL;
        assert_eq!(phases.len(), 7);
        assert_eq!(phases[0].value(), "ERGONOMICS_SETUP");
        assert_eq!(phases[6].value(), "NUMERIC_KEYPAD");
    }

    #[test]
    fn rn25_navegacao_entre_fases() {
        let home = PedagogicalPhase::create("HOME_ROW").unwrap();
        assert_eq!(home.get_next().unwrap().value(), "UPPER_LOWER_ROWS");

        let last = PedagogicalPhase::create("NUMERIC_KEYPAD").unwrap();
        assert!(last.get_next().is_none());

        let upper = PedagogicalPhase::create("UPPER_LOWER_ROWS").unwrap();
        assert_eq!(upper.get_previous().unwrap().value(), "HOME_ROW");

        let first = PedagogicalPhase::create("ERGONOMICS_SETUP").unwrap();
        assert!(first.get_previous().is_none());
    }

    #[test]
    fn rn25_igualdade_e_serializacao() {
        let phase1 = PedagogicalPhase::create("HOME_ROW").unwrap();
        let phase2 = PedagogicalPhase::create("HOME_ROW").unwrap();
        assert!(phase1.equals(&phase2));

        let phase3 = PedagogicalPhase::create("ACCENTUATION").unwrap();
        assert!(!phase1.equals(&phase3));

        let fixation = PedagogicalPhase::create("WORD_FIXATION").unwrap();
        assert_eq!(fixation.to_string(), "WORD_FIXATION");
        let json = serde_json::to_string(&fixation).unwrap();
        assert_eq!(json, "\"WORD_FIXATION\"");
    }
}
