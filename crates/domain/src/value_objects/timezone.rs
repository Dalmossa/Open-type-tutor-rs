//! Value Object Timezone — port de `src/domain/value-objects/Timezone.ts`.
//!
//! RN37: o fuso horário do usuário define o dia calendário local usado na
//! agregação diária (RN35). Validação IANA via `chrono-tz` (equivalente Rust do
//! `Intl.DateTimeFormat({ timeZone })` da referência).

use chrono::{DateTime, Utc};
use chrono_tz::Tz;

use crate::errors::ValidationError;

/// RN37 - default do produto.
pub const DEFAULT_TIMEZONE: &str = "America/Sao_Paulo";

/// Fuso horário IANA do usuário (ex.: `America/Sao_Paulo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timezone {
    value: String,
}

impl Timezone {
    /// Cria um Timezone validado — `Timezone.create({ value })` da referência.
    /// Vazio ⇒ "Fuso horário obrigatório"; IANA inválido ⇒ "Fuso horário
    /// inválido: {value}" (mensagens idênticas às da referência).
    pub fn create(value: &str) -> Result<Self, ValidationError> {
        if value.is_empty() {
            return Err(ValidationError::new("Fuso horário obrigatório"));
        }
        if value.parse::<Tz>().is_err() {
            return Err(ValidationError::new(format!(
                "Fuso horário inválido: {value}"
            )));
        }
        Ok(Self {
            value: value.to_string(),
        })
    }

    /// RN37 - default do produto: America/Sao_Paulo.
    pub fn create_default() -> Self {
        Self {
            value: DEFAULT_TIMEZONE.to_string(),
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn is_default(&self) -> bool {
        self.value == DEFAULT_TIMEZONE
    }

    /// RN37 - chave do dia calendário local (YYYY-MM-DD) — conversão na escrita
    /// dos rótulos/agregados. Equivalente a `toLocalDateKey` (Intl `en-CA`).
    pub fn to_local_date_key(&self, date: DateTime<Utc>) -> String {
        let tz: Tz = self.value.parse().expect("timezone já validado na criação");
        date.with_timezone(&tz).format("%Y-%m-%d").to_string()
    }

    pub fn equals(&self, other: &Timezone) -> bool {
        self.value == other.value
    }
}

impl std::fmt::Display for Timezone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.value)
    }
}

impl serde::Serialize for Timezone {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    #[test]
    fn rn37_default_do_produto_e_amazonia_sao_paulo() {
        assert_eq!(DEFAULT_TIMEZONE, "America/Sao_Paulo");
        assert_eq!(Timezone::create_default().value(), "America/Sao_Paulo");
        assert!(Timezone::create_default().is_default());
    }

    #[test]
    fn rn37_aceita_nome_iana_valido_e_rejeita_invalidos() {
        assert_eq!(
            Timezone::create("America/Sao_Paulo").unwrap().value(),
            "America/Sao_Paulo"
        );
        assert_eq!(Timezone::create("UTC").unwrap().value(), "UTC");
        assert!(Timezone::create("Not/AZone").is_err());
        assert_eq!(
            Timezone::create("").unwrap_err().to_string(),
            "Fuso horário obrigatório"
        );
        assert_eq!(
            Timezone::create("Not/AZone").unwrap_err().to_string(),
            "Fuso horário inválido: Not/AZone"
        );
    }

    #[test]
    fn rn37_to_local_date_key_converte_utc_para_o_dia_calendario_local() {
        let instant = Utc.with_ymd_and_hms(2026, 1, 1, 0, 30, 0).unwrap();

        // UTC-3: 21:30 do dia anterior.
        let sao_paulo = Timezone::create("America/Sao_Paulo").unwrap();
        assert_eq!(sao_paulo.to_local_date_key(instant), "2025-12-31");

        // UTC+14: 14:30 do mesmo dia.
        let kiritimati = Timezone::create("Pacific/Kiritimati").unwrap();
        assert_eq!(kiritimati.to_local_date_key(instant), "2026-01-01");

        let utc = Timezone::create("UTC").unwrap();
        assert_eq!(utc.to_local_date_key(instant), "2026-01-01");
    }

    #[test]
    fn rn37_igualdade_pelo_nome_iana() {
        assert!(
            Timezone::create("America/Sao_Paulo")
                .unwrap()
                .equals(&Timezone::create_default())
        );
        assert!(
            !Timezone::create("UTC")
                .unwrap()
                .equals(&Timezone::create_default())
        );
    }
}
