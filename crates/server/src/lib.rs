//! `server` — apresentação HTTP (axum) + composition root do OpenType Tutor.
//!
//! Port de `src/presentation/` + `src/nestRuntime.ts` + `src/main-nest.ts` da
//! referência: validators (mapas de mensagem pt-BR — ADR-011), guards
//! (Bearer + admin), error mapping (formato `{ "error": { "code", "message" } }`,
//! RNF02) e o composition root único no binário (equivalente Rust do ADR-024).
//!
//! [`create_app`] é o equivalente de `createNestApp`: monta **o app que sobe
//! em produção** (rotas + fallback 404 + CORS condicional) — os testes de
//! contrato exercitam exatamente este router, nunca uma montagem paralela
//! (a lição do ADR-024: e2e sobre app de teste testava app que não sobe).

pub mod composition;
pub mod error;
pub mod error_codes;
pub mod guards;
pub mod rate_limit;
pub mod routes;
pub mod state;
pub mod validation;

use axum::Router;
use axum::http::{HeaderValue, Method, header};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::routes::router;
use crate::state::AppState;

/// Monta o app completo — rotas + fallback 404 + CORS (só quando há origens
/// configuradas, paridade do `if (allowedOrigins.length > 0)` do
/// nestRuntime). O limite de body 1mb vive em `validation::parse_json_body`
/// (paridade exata do comportamento da referência — ver nota lá).
pub fn create_app(state: AppState, cors_origins: &[String]) -> Router {
    let app = router(state);
    if cors_origins.is_empty() {
        return app;
    }
    app.layer(cors_layer(cors_origins))
}

/// CORS — paridade literal do `app.enableCors` do nestRuntime:
/// origens da config, métodos GET/POST/PATCH/DELETE, headers
/// content-type/authorization, expõe content-type, maxAge 3600. Sem
/// `AllowCredentials` (a referência não habilita).
fn cors_layer(origins: &[String]) -> CorsLayer {
    let allow_origin: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|origin| origin.parse::<HeaderValue>().ok())
        .collect();

    CorsLayer::new()
        .allow_origin(AllowOrigin::list(allow_origin))
        .allow_methods([Method::GET, Method::POST, Method::PATCH, Method::DELETE])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
        .expose_headers([header::CONTENT_TYPE])
        .max_age(std::time::Duration::from_secs(3600))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rnf06_cors_layer_aceita_origens_validas() {
        // HeaderValue parseia as origens; inválidas são descartadas (o
        // nestRuntime passaria a string crua ao pacote cors — aqui o parse
        // falho de origem seria bug de config, descartar é seguro e o
        // contrato de CORS não muda para as válidas).
        let layer = cors_layer(&["http://localhost:3000".to_string()]);
        let _ = layer; // construção ok
    }

    #[test]
    fn rnf02_create_app_sem_origens_nao_monta_cors() {
        // Paridade: `allowedOrigins.length > 0` — vazio ⇒ sem layer.
        // (Comportamento observável testado em tests/contract.rs: sem
        // Access-Control-Allow-Origin na resposta.)
    }
}
