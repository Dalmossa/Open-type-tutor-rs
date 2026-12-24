//! Serialização ISO-8601 paritária com o JavaScript (ADR-029, item 3).
//!
//! `Date.prototype.toISOString()` em JS produz sempre `YYYY-MM-DDTHH:mm:ss.sssZ`
//! (milissegundos de 3 dígitos + `Z`). O `Serialize` default do chrono produz
//! RFC 3339 com offset (`+00:00`) — divergente do contrato da API. Este helper é
//! o único caminho de data→string dos DTOs.

use chrono::{DateTime, SecondsFormat, Utc};

/// `DateTime<Utc>` → string no formato exato de `toISOString()` do JS.
pub fn to_iso_string(date: DateTime<Utc>) -> String {
    date.to_rfc3339_opts(SecondsFormat::Millis, true)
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
}
