//! Entidades do domínio — port de `src/domain/entities/` (F1.1).

pub mod admin_settings;
pub mod daily_metrics_aggregate;
pub mod key_mastery_transition;
pub mod key_performance;
pub mod keystroke_event;
pub mod lesson;
pub mod password_reset_token;
pub mod practice_pacing_state;
pub mod progress;
pub mod progress_card;
pub mod refresh_token;
pub mod session_metrics;
pub mod typing_session;
pub mod user;
pub mod user_profile;

pub use admin_settings::{
    AdminSettings, AdminSettingsDto, AdminSettingsProps, ResolvedAdminSettings,
};
pub use daily_metrics_aggregate::{
    DailyMetricsAggregate, DailyMetricsAggregateInternal, DailyMetricsAggregateProps,
};
pub use key_mastery_transition::{
    KeyMasteryTransition, KeyMasteryTransitionDto, KeyMasteryTransitionProps,
};
pub use key_performance::{
    KeyAttempt, KeyPerformance, KeyPerformanceDto, KeyPerformanceInternal, KeyPerformanceProps,
    MasteryState,
};
pub use keystroke_event::{EventType, KeystrokeEvent, KeystrokeEventProps};
pub use lesson::{Lesson, LessonDifficulty, LessonDto, LessonProps, LessonType};
pub use password_reset_token::{PasswordResetToken, PasswordResetTokenProps};
pub use practice_pacing_state::{
    PacingParams, PracticePacingState, PracticePacingStateProps, default_pacing_params,
    to_pacing_params,
};
pub use progress::{Progress, ProgressDto, ProgressProps};
pub use progress_card::{ProgressCard, ProgressCardDto, ProgressCardProps};
pub use refresh_token::RefreshToken;
pub use session_metrics::{SessionMetrics, SessionMetricsDto, SessionMetricsProps};
pub use typing_session::{
    CreateTypingSessionProps, SessionState, TypingSession, TypingSessionProps,
};
pub use user::{User, UserProps, UserRole};
pub use user_profile::{UserProfile, UserProfileProps};
