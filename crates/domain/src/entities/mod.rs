//! Entidades do domínio — port de `src/domain/entities/` (F1.1/F1.2).

pub mod key_performance;
pub mod keystroke_event;
pub mod lesson;
pub mod progress;
pub mod progress_card;
pub mod session_metrics;
pub mod typing_session;
pub mod user;
pub mod user_profile;

pub use key_performance::{
    KeyAttempt, KeyPerformance, KeyPerformanceDto, KeyPerformanceInternal, KeyPerformanceProps,
    MasteryState,
};
pub use keystroke_event::{EventType, KeystrokeEvent, KeystrokeEventProps};
pub use lesson::{Lesson, LessonDifficulty, LessonProps, LessonType};
pub use progress::{Progress, ProgressDto, ProgressProps};
pub use progress_card::{ProgressCard, ProgressCardDto, ProgressCardProps};
pub use session_metrics::{SessionMetrics, SessionMetricsDto, SessionMetricsProps};
pub use typing_session::{
    CreateTypingSessionProps, SessionState, TypingSession, TypingSessionProps,
};
pub use user::{User, UserProps, UserRole};
pub use user_profile::{UserProfile, UserProfileProps};
