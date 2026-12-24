//! `GET /health` — espelho de `healthNestController.ts`.
//!
//! `{ status: "ok", timestamp }` com timestamp ISO-8601 UTC (paridade do
//! `new Date().toISOString()` — milissegundos, sufixo `Z`).

use axum::Json;
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    status: &'static str,
    timestamp: String,
}

pub async fn health() -> (StatusCode, Json<HealthResponse>) {
    let now: DateTime<Utc> = Utc::now();
    (
        StatusCode::OK,
        Json(HealthResponse {
            status: "ok",
            // toISOString do JS: `YYYY-MM-DDTHH:mm:ss.sssZ` (sempre 3 dígitos
            // de millis + Z).
            timestamp: now.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rnf02_health_timestamp_no_formato_iso_com_millis() {
        // Paridade do toISOString: 24 caracteres, T no meio, Z no fim.
        let now: DateTime<Utc> = "2026-12-24T12:34:56.789Z".parse().unwrap();
        let timestamp = now.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
        assert_eq!(timestamp, "2026-12-24T12:34:56.789Z");
        assert_eq!(timestamp.len(), 24);
    }
}
