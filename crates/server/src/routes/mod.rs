//! Rotas HTTP — montagem do `Router` espelhando os controllers da
//! referência (`src/presentation/nest/*Controller.ts`).
//!
//! Paridade de montagem (ADR-024):
//! - **política de acesso no nível da rota/grupo**, nunca por handler —
//!   `/auth/admin/reset-user-password` fica num grupo só seu com
//!   auth+admin (o defecto de escalonamento do ADR-024 era rota admin dentro
//!   do mount público de `/auth`);
//! - **rate limit em `/auth/login` e `/auth/refresh`** como camada nas duas
//!   rotas (o `app.use` do nestRuntime), com políticas distintas;
//! - **fallback 404** com o corpo do catálogo (`NOT_FOUND` "Rota não
//!   encontrada") — paridade do filtro de exceção para rota inexistente.
//!
//! `StartFirstSession` não é roteado: a referência não o expõe em nenhuma
//! controller (verificado em `nestRuntime.ts`).

pub mod admin;
pub mod auth;
pub mod health;
pub mod lessons;
pub mod me;
pub mod sessions;
pub mod users;

use axum::Router;
use axum::middleware;
use axum::routing::{get, post};

use crate::error::ApiError;
use crate::guards::{admin_guard, auth_guard};
use crate::rate_limit::{
    FORGOT_POLICY, LOGIN_POLICY, REFRESH_POLICY, RESET_POLICY, RateLimitState, rate_limit,
};
use crate::state::AppState;

/// Monta o router completo — o equivalente Rust de `createNestApp` (sem
/// CORS/limit de body, que `create_app` em `lib.rs` adiciona por cima).
pub fn router(state: AppState) -> Router {
    // Camadas com estado capturado na construção (equivalente aos guards do
    // `@UseGuards` no nível da classe).
    let auth_layer = middleware::from_fn_with_state(state.clone(), auth_guard);
    let login_limit = middleware::from_fn_with_state(
        RateLimitState {
            limiter: state.rate_limiter.clone(),
            policy: LOGIN_POLICY,
        },
        rate_limit,
    );
    let refresh_limit = middleware::from_fn_with_state(
        RateLimitState {
            limiter: state.rate_limiter.clone(),
            policy: REFRESH_POLICY,
        },
        rate_limit,
    );
    let forgot_limit = middleware::from_fn_with_state(
        RateLimitState {
            limiter: state.rate_limiter.clone(),
            policy: FORGOT_POLICY,
        },
        rate_limit,
    );
    let reset_limit = middleware::from_fn_with_state(
        RateLimitState {
            limiter: state.rate_limiter.clone(),
            policy: RESET_POLICY,
        },
        rate_limit,
    );

    // Públicas: auth básico, recuperação de senha e health.
    let public = Router::new()
        .route("/health", get(health::health))
        .route("/auth/register", post(auth::register))
        .route("/auth/login", post(auth::login).route_layer(login_limit))
        .route(
            "/auth/refresh",
            post(auth::refresh).route_layer(refresh_limit),
        )
        .route(
            "/auth/forgot-password",
            post(auth::forgot_password).route_layer(forgot_limit),
        )
        .route(
            "/auth/reset-password",
            post(auth::reset_password).route_layer(reset_limit),
        );

    // Rotas de admin (reset de senha + settings) — grupo só seu com
    // auth+admin (ADR-024: política de acesso por construção, não por
    // método; o mount `/admin` da referência também carrega os dois guards).
    let admin = Router::new()
        .route(
            "/auth/admin/reset-user-password",
            post(auth::admin_reset_user_password),
        )
        .route(
            "/admin/settings",
            get(admin::settings).patch(admin::update_settings),
        )
        // ORDEM: em tower a última `route_layer` é a mais externa —
        // auth_guard precisa rodar ANTES de admin_guard (que pressupõe o
        // papel populado), equivalendo a `@UseGuards(AuthGuard, AdminGuard)`
        // da referência.
        .route_layer(middleware::from_fn(admin_guard))
        .route_layer(auth_layer.clone());

    // Autenticadas (AuthGuard no nível do grupo).
    let protected = Router::new()
        .route("/users/me", get(users::get_me).patch(users::update_layout))
        .route("/lessons", get(lessons::list))
        .route("/lessons/{id}", get(lessons::get_by_id))
        .route("/sessions", post(sessions::start))
        .route("/sessions/{sessionId}/pause", post(sessions::pause))
        .route("/sessions/{sessionId}/resume", post(sessions::resume))
        .route("/sessions/{sessionId}/abandon", post(sessions::abandon))
        .route("/sessions/{sessionId}/submit", post(sessions::submit))
        .route("/me/pedagogical-lesson", get(me::next_pedagogical_lesson))
        .route("/me/progress-card", post(me::submit_progress_card))
        .route("/me/ergonomic-check", post(me::ergonomic_check))
        .route("/me/progress", get(me::progress).delete(me::reset_progress))
        .route("/me/key-performance", get(me::key_performance))
        .route("/me/practice-status", get(me::practice_status))
        .route("/me/lessons/performance", get(me::lessons_performance))
        .route("/me/lesson-pacing", get(me::lesson_pacing))
        .route("/me/reinforcement-lesson", get(me::reinforcement_lesson))
        .route("/me/dashboard/habits", get(me::dashboard_habits))
        .route("/me/dashboard/mastery", get(me::dashboard_mastery))
        .route("/me/dashboard/proximity", get(me::dashboard_proximity))
        .route_layer(auth_layer);

    Router::<AppState>::new()
        .merge(public)
        .merge(admin)
        .merge(protected)
        .fallback(fallback_not_found)
        .with_state(state)
}

/// Rota inexistente — 404 `NOT_FOUND` "Rota não encontrada" (paridade do
/// `HTTP_CODE_TO_APP_ERROR[404]` do filtro da referência; teste do e2e:
/// "rota inexistente → 404 NOT_FOUND").
async fn fallback_not_found() -> ApiError {
    ApiError::new("NOT_FOUND", "Rota não encontrada", 404)
}
