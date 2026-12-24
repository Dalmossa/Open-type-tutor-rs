//! Helpers de serialização de wire com paridade JavaScript (ADR-029, itens 3 e 6).
//!
//! Dois formatos do contrato REST dependem disto:
//! 1. Datas: `Date.prototype.toISOString()` em JS produz sempre
//!    `YYYY-MM-DDTHH:mm:ss.sssZ` (milissegundos de 3 dígitos + `Z`). O
//!    `Serialize` default do chrono produz RFC 3339 com offset (`+00:00`).
//! 2. Números: `JSON.stringify(1.0)` em JS produz `1` (sem casa decimal);
//!    `serde_json` com `f64` produziria `1.0`. Campos fracionários que podem
//!    ser inteiros (accuracy, scores, latência média) usam [`parity_f64`].

use chrono::{DateTime, SecondsFormat, Utc};

/// `DateTime<Utc>` → string no formato exato de `toISOString()` do JS.
pub fn to_iso_string(date: DateTime<Utc>) -> String {
    date.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Serializador de `f64` com formato numérico do JS: inteiro quando o valor é
/// integral (`1.0` → `1`), decimal caso contrário (`0.95` → `0.95`).
///
/// Uso nos DTOs: `#[serde(with = "parity_f64")]` em todo campo `f64`.
pub mod parity_f64 {
    use serde::Serializer;

    pub fn serialize<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        if value.is_finite() && value.fract() == 0.0 && value.abs() < 9.22e18 {
            serializer.serialize_i64(*value as i64)
        } else {
            serializer.serialize_f64(*value)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn iso_string_parece_com_to_iso_string_do_js() {
        // Espelho de `new Date("2026-12-24T03:04:05.678Z").toISOString()`.
        let dt = Utc.with_ymd_and_hms(2026, 12, 24, 3, 4, 5).unwrap()
            + chrono::Duration::milliseconds(678);
        assert_eq!(to_iso_string(dt), "2026-12-24T03:04:05.678Z");
    }

    #[test]
    fn iso_string_preenche_milissegundos_com_tres_digitos() {
        let dt = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        assert_eq!(to_iso_string(dt), "2026-01-02T03:04:05.000Z");
    }

    #[test]
    fn parity_f64_emite_inteiro_sem_casa_decimal() {
        // JSON.stringify(1) === "1"; JSON.stringify(0.95) === "0.95".
        #[derive(serde::Serialize)]
        struct Wrapper {
            #[serde(with = "parity_f64")]
            value: f64,
        }
        assert_eq!(
            serde_json::to_string(&Wrapper { value: 1.0 }).unwrap(),
            "{\"value\":1}"
        );
        assert_eq!(
            serde_json::to_string(&Wrapper { value: 0.0 }).unwrap(),
            "{\"value\":0}"
        );
        assert_eq!(
            serde_json::to_string(&Wrapper { value: 0.95 }).unwrap(),
            "{\"value\":0.95}"
        );
        assert_eq!(
            serde_json::to_string(&Wrapper { value: -3.0 }).unwrap(),
            "{\"value\":-3}"
        );
    }
}
