//! Rate limiting na borda — espelho de `middlewares/rateLimitMiddleware.ts`
//! + o wiring de `nestRuntime.ts` (políticas de `rateLimitParams.ts`).
//!
//! Paridades travadas (e2e `fullFlow.test.ts`):
//! - **responde antes do caso de uso** — "mesmo com a senha certa, quem está
//!   bloqueado não entra": o middleware roda como `route_layer`, o handler
//!   nem é alcançado;
//! - **`Retry-After` em segundos** (`ceil(retryAfterMs / 1000)`), header
//!   presente na resposta 429;
//! - **código `TOO_MANY_REQUESTS`** com a mensagem do catálogo ("Muitas
//!   tentativas de login. Tente novamente mais tarde");
//! - **chave = `{prefixo}:{ip}`** — login e refresh têm buckets separados
//!   (trocar as políticas entre si é mutação documentada no ADR-024);
//! - **ip ausente ⇒ `"unknown"`** (paridade do `req.ip ?? 'unknown'`).
//!
//! Políticas (rateLimitParams.ts): login 10 req / 15 min; refresh 30 req /
//! 15 min. O limiter é o [`InMemoryRateLimiter`] do F3 (janela fixa).

use std::sync::Arc;

use application::ports::RateLimiter;
use axum::extract::Request;
use axum::extract::connect_info::ConnectInfo;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::net::SocketAddr;

use crate::error::ApiError;
use crate::error_codes::find_by_error_code;

/// Política de rate limit — espelho de `RateLimitPolicy` da referência.
#[derive(Debug, Clone)]
pub struct RateLimitPolicy {
    pub key_prefix: &'static str,
    pub max_attempts: i64,
    pub window_ms: i64,
}

/// Políticas de produção — paridade de `rateLimitParams.ts`.
pub const LOGIN_POLICY: RateLimitPolicy = RateLimitPolicy {
    key_prefix: "login",
    max_attempts: 10,
    window_ms: 900_000,
};

pub const REFRESH_POLICY: RateLimitPolicy = RateLimitPolicy {
    key_prefix: "refresh",
    max_attempts: 30,
    window_ms: 900_000,
};

// Novas políticas para fluxos de recuperação de senha — desvios documentados em ADR-033.
// Referência original: login 10/15min, refresh 30/15min.
// Aplicação: forgot-password 5/15min, reset-password 10/15min.
// Mensagem diferenciada para não confundir com errors de login.
pub const FORGOT_POLICY: RateLimitPolicy = RateLimitPolicy {
    key_prefix: "forgot_password",
    max_attempts: 5,
    window_ms: 900_000,
};

pub const RESET_POLICY: RateLimitPolicy = RateLimitPolicy {
    key_prefix: "reset_password",
    max_attempts: 10,
    window_ms: 900_000,
};

/// Estado mínimo do middleware (limiter + política).
#[derive(Clone)]
pub struct RateLimitState {
    pub limiter: Arc<dyn RateLimiter>,
    pub policy: RateLimitPolicy,
}

/// Middleware de rate limit — fabrique por rota com a política adequada
/// (`route_layer` em `/auth/login` e `/auth/refresh`, como o `app.use` da
/// referência).
pub async fn rate_limit(
    axum::extract::State(state): axum::extract::State<RateLimitState>,
    request: Request,
    next: Next,
) -> Response {
    let client_id = client_id(&request);
    let key = format!("{}:{}", state.policy.key_prefix, client_id);

    let decision = state
        .limiter
        .consume(&key, state.policy.max_attempts, state.policy.window_ms);

    if decision.allowed {
        return next.run(request).await;
    }

    // Paridade: Retry-After em segundos (ceil) + catálogo TOO_MANY_REQUESTS.
    let retry_after_seconds = (decision.retry_after_ms as f64 / 1000.0).ceil() as i64;
    let catalog = find_by_error_code("TOO_MANY_REQUESTS");
    let (status, message) = catalog
        .map(|entry| (entry.status_code, entry.message))
        .unwrap_or((
            429,
            "Muitas tentativas de login. Tente novamente mais tarde",
        ));

    let message = match state.policy.key_prefix {
        "forgot_password" | "reset_password" => "Muitas tentativas. Tente novamente mais tarde",
        _ => message,
    };
    let api_error = ApiError::new("TOO_MANY_REQUESTS", message, status);
    let mut response = api_error.into_response();
    response.headers_mut().insert(
        axum::http::header::RETRY_AFTER,
        axum::http::HeaderValue::from_str(&retry_after_seconds.to_string())
            .expect("segundo inteiro cabe no header"),
    );
    response
}

/// IP do cliente — `ConnectInfo` quando o server foi montado com
/// `into_make_service_with_connect_info` (produção); `"unknown"` quando não
/// há (testes via `oneshot`), paridade do `req.ip ?? 'unknown'`.
fn client_id(request: &Request) -> String {
    request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|connect| connect.0.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::ports::RateLimitDecision;
    use axum::routing::post;
    use std::sync::Mutex;

    /// Limiter de teste com decisão programável.
    struct ScriptedLimiter {
        decisions: Mutex<Vec<bool>>,
        retry_ms: Mutex<i64>,
    }

    impl RateLimiter for ScriptedLimiter {
        fn consume(&self, _key: &str, _limit: i64, _window_ms: i64) -> RateLimitDecision {
            let allowed = self
                .decisions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .pop()
                .unwrap_or(true);
            RateLimitDecision {
                allowed,
                retry_after_ms: *self.retry_ms.lock().unwrap_or_else(|p| p.into_inner()),
            }
        }
    }

    fn scripted_state(allowed: bool, retry_ms: i64) -> RateLimitState {
        RateLimitState {
            limiter: Arc::new(ScriptedLimiter {
                decisions: Mutex::new(vec![allowed]),
                retry_ms: Mutex::new(retry_ms),
            }),
            policy: LOGIN_POLICY.clone(),
        }
    }

    /// Router mínimo: middleware + handler que responde 200 — exercita o
    /// middleware do jeito que a produção monta (route_layer), sem construir
    /// `Next` na mão (a API não expõe construtor público).
    fn router_with(state: RateLimitState) -> axum::Router {
        axum::Router::new()
            .route("/auth/login", post(|| async { "ok" }))
            .route_layer(axum::middleware::from_fn_with_state(state, rate_limit))
    }

    async fn post_login(router: axum::Router) -> axum::response::Response {
        use tower::ServiceExt;

        let request = Request::builder()
            .method("POST")
            .uri("/auth/login")
            .body(axum::body::Body::empty())
            .unwrap();
        router.oneshot(request).await.unwrap()
    }

    #[tokio::test]
    async fn rnf06_bloqueado_responde_429_com_retry_after() {
        // Paridade do e2e: 429 + Retry-After + código do catálogo — e o
        // handler NÃO é alcançado (200 nunca aparece).
        let response = post_login(router_with(scripted_state(false, 1_500))).await;
        assert_eq!(response.status(), 429);
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::RETRY_AFTER)
                .unwrap(),
            "2" // ceil(1500/1000)
        );
    }

    #[tokio::test]
    async fn rnf06_liberado_segue_para_o_handler() {
        let response = post_login(router_with(scripted_state(true, 0))).await;
        assert_eq!(response.status(), 200);
    }

    #[test]
    fn rnf06_politicas_paridade_com_rate_limit_params() {
        assert_eq!(LOGIN_POLICY.key_prefix, "login");
        assert_eq!(LOGIN_POLICY.max_attempts, 10);
        assert_eq!(LOGIN_POLICY.window_ms, 900_000);
        assert_eq!(REFRESH_POLICY.key_prefix, "refresh");
        assert_eq!(REFRESH_POLICY.max_attempts, 30);
        assert_eq!(REFRESH_POLICY.window_ms, 900_000);
    }

    #[test]
    fn rnf06_ip_ausente_vira_unknown() {
        // Paridade do `req.ip ?? 'unknown'` (testes oneshot não têm
        // ConnectInfo).
        let request = Request::builder()
            .method("POST")
            .uri("/auth/login")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(client_id(&request), "unknown");
    }
}
