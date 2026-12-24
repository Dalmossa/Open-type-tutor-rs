//! Entidades do domínio — port de `src/domain/entities/` (F1.1/F1.2).

pub mod keystroke_event;
pub mod session_metrics;
pub mod typing_session;
pub mod user;
pub mod user_profile;

pub use keystroke_event::{EventType, KeystrokeEvent, KeystrokeEventProps};
pub use session_metrics::{SessionMetrics, SessionMetricsDto, SessionMetricsProps};
pub use typing_session::{
    CreateTypingSessionProps, SessionState, TypingSession, TypingSessionProps,
};
pub use user::{User, UserProps, UserRole};
pub use user_profile::{UserProfile, UserProfileProps};
