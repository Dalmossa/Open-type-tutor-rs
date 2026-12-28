//! Composition root — equivalente Rust de `buildNestProviders(dataSource)`
//! (`nestRuntime.ts` da referência, ADR-024).
//!
//! **Um único lugar** registra repositórios, casos de uso e portas. A
//! referência consolidate quatro cópias do grafo em uma porque a divergência
//! entre elas era silenciosa (404 em 6 rotas com a suíte verde); aqui a
//! mesma regra vale: `main.rs` (produção) e os testes de contrato constroem
//! o estado **desta** função, nunca de uma montagem paralela.
//!
//! Os repositórios compartilham **uma** conexão SQLite
//! (`Arc<Mutex<Connection>>`, ADR-030 — chamadas síncronas, WAL); o
//! `InMemoryNGramRepository` é construído uma vez (cache de ~800k
//! substrings, custo único por instância — comentário do próprio módulo).

use std::sync::Arc;

use application::ports::{TokenService, TransactionalTokenService};
use application::use_cases::{
    AbandonTypingSession, AdminResetUserPassword, CheckErgonomicSafety, ConfirmPasswordReset,
    GetAdminSettings, GetDashboardHabits, GetDashboardMastery, GetDashboardProximity, GetLesson,
    GetLessonPacingStatus, GetLessonPerformance, GetNextPedagogicalLesson, GetPracticeStatus,
    GetReinforcementLesson, GetUser, GetUserKeyPerformance, GetUserProgress, ListLessons, Login,
    PauseTypingSession, RefreshToken, RegisterUser, RequestPasswordReset, ResetProgress,
    ResumeTypingSession, StartTypingSession, SubmitProgressCard, SubmitTypingSession,
    SubmitTypingSessionDeps, UpdateAdminSettings, UpdateUserLayout,
};
use infrastructure::ngrams::InMemoryNGramRepository;
use infrastructure::repositories::SharedConnection;
use infrastructure::repositories::admin_settings::SqliteAdminSettingsRepository;
use infrastructure::repositories::daily_metrics_aggregate::SqliteDailyMetricsAggregateRepository;
use infrastructure::repositories::key_mastery_transition::SqliteKeyMasteryTransitionRepository;
use infrastructure::repositories::key_performance::SqliteKeyPerformanceRepository;
use infrastructure::repositories::lesson::SqliteLessonRepository;
use infrastructure::repositories::password_reset_token::SqlitePasswordResetTokenRepository;
use infrastructure::repositories::practice_pacing::SqlitePracticePacingRepository;
use infrastructure::repositories::progress::SqliteProgressRepository;
use infrastructure::repositories::progress_card::SqliteProgressCardRepository;
use infrastructure::repositories::typing_session::SqliteTypingSessionRepository;
use infrastructure::repositories::user::SqliteUserRepository;
use infrastructure::repositories::user_profile::SqliteUserProfileRepository;

use crate::state::AppState;

/// Monta o grafo completo a partir da conexão compartilhada — a função é o
/// único ponto de wiring do rewrite.
pub fn build_state(
    conn: SharedConnection,
    token_service: Arc<dyn TokenService>,
    transactional_token_service: Arc<dyn TransactionalTokenService>,
    is_development: bool,
    n_gram_repository: Arc<InMemoryNGramRepository>,
) -> AppState {
    // Repositórios — um Arc por trait de domínio, todos sobre a mesma
    // conexão (ADR-030).
    let user_repository = Arc::new(SqliteUserRepository::new(conn.clone()));
    let profile_repository = Arc::new(SqliteUserProfileRepository::new(conn.clone()));
    let lesson_repository = Arc::new(SqliteLessonRepository::new(conn.clone()));
    let session_repository = Arc::new(SqliteTypingSessionRepository::new(conn.clone()));
    let key_performance_repository = Arc::new(SqliteKeyPerformanceRepository::new(conn.clone()));
    let progress_repository = Arc::new(SqliteProgressRepository::new(conn.clone()));
    let progress_card_repository = Arc::new(SqliteProgressCardRepository::new(conn.clone()));
    let pacing_repository = Arc::new(SqlitePracticePacingRepository::new(conn.clone()));
    let aggregate_repository = Arc::new(SqliteDailyMetricsAggregateRepository::new(conn.clone()));
    let mastery_transition_repository =
        Arc::new(SqliteKeyMasteryTransitionRepository::new(conn.clone()));
    let settings_repository = Arc::new(SqliteAdminSettingsRepository::new(conn.clone()));
    let token_repository = Arc::new(SqlitePasswordResetTokenRepository::new(conn.clone()));
    let transaction_manager =
        infrastructure::transaction::SqliteTransactionManager::new(conn.clone());

    AppState {
        register_user: Arc::new(RegisterUser::new(
            user_repository.clone(),
            Arc::new(infrastructure::auth::BcryptPasswordHasher),
            Arc::new(infrastructure::auth::AuthPasswordValidator),
        )),
        login: Arc::new(Login::new(
            user_repository.clone(),
            Arc::new(infrastructure::auth::BcryptPasswordHasher),
            token_service.clone(),
        )),
        refresh_token: Arc::new(RefreshToken::new(
            token_service.clone(),
            transactional_token_service.clone(),
            transaction_manager.clone(),
        )),
        request_password_reset: Arc::new(RequestPasswordReset::new(
            user_repository.clone(),
            token_repository.clone(),
            Arc::new(infrastructure::auth::Sha256TokenHasher),
            std::env::var("WEB_BASE_URL").unwrap_or_else(|_| "http://localhost:3002".to_string()),
            Arc::new(infrastructure::auth::email_sender::SmtpEmailSender::from_env()),
            is_development,
        )),
        confirm_password_reset: Arc::new(ConfirmPasswordReset::new(
            Arc::new(infrastructure::auth::BcryptPasswordHasher),
            Arc::new(infrastructure::auth::Sha256TokenHasher),
            transaction_manager.clone(),
        )),
        admin_reset_user_password: Arc::new(AdminResetUserPassword::new(
            Arc::new(infrastructure::auth::BcryptPasswordHasher),
            transaction_manager,
        )),
        get_user: Arc::new(GetUser::new(
            user_repository.clone(),
            profile_repository.clone(),
        )),
        update_user_layout: Arc::new(UpdateUserLayout::new(profile_repository.clone())),
        list_lessons: Arc::new(ListLessons::new(
            lesson_repository.clone(),
            profile_repository.clone(),
        )),
        get_lesson: Arc::new(GetLesson::new(lesson_repository.clone())),
        start_session: Arc::new(StartTypingSession::new(
            session_repository.clone(),
            lesson_repository.clone(),
            profile_repository.clone(),
            pacing_repository.clone(),
            settings_repository.clone(),
        )),
        pause_session: Arc::new(PauseTypingSession::new(session_repository.clone())),
        resume_session: Arc::new(ResumeTypingSession::new(session_repository.clone())),
        abandon_session: Arc::new(AbandonTypingSession::new(session_repository.clone())),
        submit_session: Arc::new(SubmitTypingSession::new(SubmitTypingSessionDeps {
            session_repository: session_repository.clone(),
            key_performance_repository: key_performance_repository.clone(),
            progress_repository: progress_repository.clone(),
            lesson_repository: lesson_repository.clone(),
            pacing_repository: pacing_repository.clone(),
            aggregate_repository: aggregate_repository.clone(),
            user_profile_repository: profile_repository.clone(),
            mastery_transition_repository: mastery_transition_repository.clone(),
            admin_settings_repository: settings_repository.clone(),
        })),
        get_next_pedagogical_lesson: Arc::new(GetNextPedagogicalLesson::new(
            progress_card_repository.clone(),
            lesson_repository.clone(),
        )),
        get_reinforcement_lesson: Arc::new(GetReinforcementLesson::new(
            profile_repository.clone(),
            key_performance_repository.clone(),
            n_gram_repository,
        )),
        submit_progress_card: Arc::new(SubmitProgressCard::new(
            progress_card_repository.clone(),
            lesson_repository.clone(),
        )),
        check_ergonomic_safety: Arc::new(CheckErgonomicSafety),
        get_user_progress: Arc::new(GetUserProgress::new(
            progress_repository.clone(),
            lesson_repository.clone(),
        )),
        reset_progress: Arc::new(ResetProgress::new(
            session_repository.clone(),
            key_performance_repository.clone(),
            progress_card_repository.clone(),
            progress_repository.clone(),
            profile_repository.clone(),
            aggregate_repository.clone(),
            mastery_transition_repository.clone(),
        )),
        get_user_key_performance: Arc::new(GetUserKeyPerformance::new(
            profile_repository.clone(),
            key_performance_repository.clone(),
        )),
        get_practice_status: Arc::new(GetPracticeStatus::new(
            pacing_repository.clone(),
            settings_repository.clone(),
        )),
        get_lesson_performance: Arc::new(GetLessonPerformance::new(session_repository.clone())),
        get_lesson_pacing_status: Arc::new(GetLessonPacingStatus::new(
            pacing_repository.clone(),
            settings_repository.clone(),
        )),
        get_dashboard_habits: Arc::new(GetDashboardHabits::new(
            profile_repository.clone(),
            aggregate_repository.clone(),
        )),
        get_dashboard_mastery: Arc::new(GetDashboardMastery::new(
            profile_repository.clone(),
            key_performance_repository.clone(),
            mastery_transition_repository.clone(),
        )),
        get_dashboard_proximity: Arc::new(GetDashboardProximity::new(
            profile_repository.clone(),
            key_performance_repository.clone(),
        )),
        get_admin_settings: Arc::new(GetAdminSettings::new(settings_repository.clone())),
        update_admin_settings: Arc::new(UpdateAdminSettings::new(settings_repository)),
        token_service,
        rate_limiter: Arc::new(infrastructure::auth::InMemoryRateLimiter::new()),
        is_development,
    }
}
