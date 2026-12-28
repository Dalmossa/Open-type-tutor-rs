//! Estado compartilhado da aplicação — o grafo de dependências em Rust.
//!
//! Equivalente Rust de `buildNestProviders(dataSource)` + `nestTokens.ts` da
//! referência: **um único lugar** registra use cases, repositórios e portas
//! (ADR-024 — a classe de bug "rota registrada em um root e não no outro"
//! fica estruturalmente impossível). Handlers extraem fatias via
//! [`axum::extract::State`]; o `Router` inteiro recebe um [`AppState`]
//! clonável (campos caros já são `Arc`).
//!
//! Os use cases são síncronos (ADR-029 item 7 / ADR-030 — rusqlite sobre
//! `Arc<Mutex<Connection>>`); chamados diretamente nos handlers assíncronos,
//! exatamente como a referência chama better-sqlite3 síncrono dentro do
//! Nest. Sem `spawn_blocking`: a referência não tem, e o gatilho de revisão
//! são os benchmarks do F5 (gatilho do ADR-030).
//!
//! `StartFirstSession` **não** está aqui: a referência não o roteia em
//! nenhuma controller (verificado em `nestRuntime.ts`/controllers) —
//! paridade de contrato manda não montar o que não existe na borda.

use std::sync::Arc;

use application::ports::TokenService;
use application::use_cases::{
    AbandonTypingSession, AdminResetUserPassword, CheckErgonomicSafety, ConfirmPasswordReset,
    GetAdminSettings, GetDashboardHabits, GetDashboardMastery, GetDashboardProximity, GetLesson,
    GetLessonPacingStatus, GetLessonPerformance, GetNextPedagogicalLesson, GetPracticeStatus,
    GetReinforcementLesson, GetUser, GetUserKeyPerformance, GetUserProgress, ListLessons, Login,
    PauseTypingSession, RefreshToken, RegisterUser, RequestPasswordReset, ResetProgress,
    ResumeTypingSession, StartTypingSession, SubmitProgressCard, SubmitTypingSession,
    UpdateAdminSettings, UpdateUserLayout,
};
use infrastructure::auth::InMemoryRateLimiter;
use infrastructure::transaction::SqliteTransactionManager;

/// Grafo completo — um campo por caso de uso/serviço (rastreável 1:1 contra
/// `nestTokens.ts` da referência).
#[derive(Clone)]
pub struct AppState {
    // Auth (US-001/US-002 + recuperação RN16/RN17)
    pub register_user: Arc<RegisterUser>,
    pub login: Arc<Login>,
    pub refresh_token: Arc<RefreshToken<SqliteTransactionManager>>,
    pub request_password_reset: Arc<RequestPasswordReset>,
    pub confirm_password_reset: Arc<ConfirmPasswordReset<SqliteTransactionManager>>,
    pub admin_reset_user_password: Arc<AdminResetUserPassword<SqliteTransactionManager>>,

    // Usuário (RN16/RN17 posse)
    pub get_user: Arc<GetUser>,
    pub update_user_layout: Arc<UpdateUserLayout>,

    // Lições
    pub list_lessons: Arc<ListLessons>,
    pub get_lesson: Arc<GetLesson>,

    // Sessões
    pub start_session: Arc<StartTypingSession>,
    pub pause_session: Arc<PauseTypingSession>,
    pub resume_session: Arc<ResumeTypingSession>,
    pub abandon_session: Arc<AbandonTypingSession>,
    pub submit_session: Arc<SubmitTypingSession>,

    // Pedagógico (RN23–RN29)
    pub get_next_pedagogical_lesson: Arc<GetNextPedagogicalLesson>,
    pub get_reinforcement_lesson: Arc<GetReinforcementLesson>,
    pub submit_progress_card: Arc<SubmitProgressCard>,
    pub check_ergonomic_safety: Arc<CheckErgonomicSafety>,

    // Progresso (RN31–RN36)
    pub get_user_progress: Arc<GetUserProgress>,
    pub reset_progress: Arc<ResetProgress>,
    pub get_user_key_performance: Arc<GetUserKeyPerformance>,
    pub get_practice_status: Arc<GetPracticeStatus>,
    pub get_lesson_performance: Arc<GetLessonPerformance>,
    pub get_lesson_pacing_status: Arc<GetLessonPacingStatus>,

    // Dashboard (RN34/RN35/RN37)
    pub get_dashboard_habits: Arc<GetDashboardHabits>,
    pub get_dashboard_mastery: Arc<GetDashboardMastery>,
    pub get_dashboard_proximity: Arc<GetDashboardProximity>,

    // Admin (RN34)
    pub get_admin_settings: Arc<GetAdminSettings>,
    pub update_admin_settings: Arc<UpdateAdminSettings>,

    // Portas de infraestrutura
    pub token_service: Arc<dyn TokenService>,
    pub rate_limiter: Arc<InMemoryRateLimiter>,

    /// `NODE_ENV != 'production'` — controla o `devToken` do
    /// forgot-password (ADR-013: e-mail transacional fora de escopo).
    pub is_development: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rnf02_state_e_clonavel() {
        // AppState é Clone (todos os campos Arc) — o State do axum clona
        // por request sem custo relevante.
        fn assert_clone<T: Clone>() {}
        assert_clone::<AppState>();
    }
}
