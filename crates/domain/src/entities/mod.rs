//! Entidades do domínio — port de `src/domain/entities/` (F1.1/F1.2).

pub mod user;
pub mod user_profile;

pub use user::{User, UserProps, UserRole};
pub use user_profile::{UserProfile, UserProfileProps};
