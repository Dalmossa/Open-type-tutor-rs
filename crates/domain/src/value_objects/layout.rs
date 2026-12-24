//! Value Object Layout — port de `src/domain/value-objects/Layout.ts`.
//!
//! RN11: desempenho isolado por layout (`KeyPerformance` chaveado por
//! `(userId, logicalKey, layout)`). Adicionar um layout novo exige tocar aqui e
//! em nenhum outro engine (CONSTITUTION §2, princípio O).

use crate::errors::ValidationError;

/// Layouts de teclado suportados (mesma lista e mesma correspondência
/// case-sensitive da referência).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layout {
    Abnt2,
    UsInternational,
}

impl Layout {
    /// Todos os layouts válidos, na ordem da referência (`VALID_LAYOUTS`).
    pub const VALID: [&'static str; 2] = ["ABNT2", "US-INTERNATIONAL"];

    /// Cria um Layout validado. Equivalente a `Layout.create(value)`.
    /// Correspondência exata (case-sensitive), como `VALID_LAYOUTS.includes` na
    /// referência.
    pub fn create(value: &str) -> Result<Self, ValidationError> {
        match value {
            "ABNT2" => Ok(Self::Abnt2),
            "US-INTERNATIONAL" => Ok(Self::UsInternational),
            _ => Err(ValidationError::new("Layout inválido")),
        }
    }

    /// Valor de wire ("ABNT2" | "US-INTERNATIONAL") — `toString`/`toJSON`/DTO.
    pub fn value(&self) -> &'static str {
        match self {
            Self::Abnt2 => "ABNT2",
            Self::UsInternational => "US-INTERNATIONAL",
        }
    }

    pub fn equals(&self, other: &Layout) -> bool {
        self == other
    }
}

impl std::fmt::Display for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.value())
    }
}

impl serde::Serialize for Layout {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deve_criar_layout_abnt2_valido() {
        // PRD §6 - Layout suportado ABNT2
        let layout = Layout::create("ABNT2").unwrap();
        assert_eq!(layout.value(), "ABNT2");
    }

    #[test]
    fn deve_criar_layout_us_international_valido() {
        // PRD §6 - Layout suportado US-INTERNATIONAL
        let layout = Layout::create("US-INTERNATIONAL").unwrap();
        assert_eq!(layout.value(), "US-INTERNATIONAL");
    }

    #[test]
    fn rn11_layouts_diferentes_nao_devem_ser_iguais() {
        // RN11 - Isolamento de KeyPerformance por layout
        let abnt2 = Layout::create("ABNT2").unwrap();
        let us_intl = Layout::create("US-INTERNATIONAL").unwrap();
        assert!(!abnt2.equals(&us_intl));
    }

    #[test]
    fn layouts_iguais_devem_ser_iguais() {
        let abnt2a = Layout::create("ABNT2").unwrap();
        let abnt2b = Layout::create("ABNT2").unwrap();
        assert!(abnt2a.equals(&abnt2b));
    }

    #[test]
    fn deve_rejeitar_layout_invalido() {
        assert_eq!(
            Layout::create("INVALID").unwrap_err().to_string(),
            "Layout inválido"
        );
    }

    #[test]
    fn deve_rejeitar_string_vazia() {
        assert!(Layout::create("").is_err());
    }

    #[test]
    fn correspondence_e_case_sensitive() {
        // VALID_LAYOUTS.includes(value) na referência: "abnt2" minúsculo falha.
        assert!(Layout::create("abnt2").is_err());
        assert!(Layout::create("Abnt2").is_err());
    }

    #[test]
    fn display_e_serializacao_usam_o_valor() {
        let layout = Layout::create("US-INTERNATIONAL").unwrap();
        assert_eq!(layout.to_string(), "US-INTERNATIONAL");
        let json = serde_json::to_string(&layout).unwrap();
        assert_eq!(json, "\"US-INTERNATIONAL\"");
    }
}
