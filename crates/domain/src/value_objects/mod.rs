//! Value objects do domínio — port de `src/domain/value-objects/`.
//!
//! Imutáveis, validados na criação, igualdade por valor, serialização como o
//! valor primitivo (paridade com o `toJSON`/`JSON.stringify` da referência).

pub mod email;
pub mod layout;
pub mod pedagogical_phase;
pub mod session_id;
pub mod timezone;

pub use email::Email;
pub use layout::Layout;
pub use pedagogical_phase::PedagogicalPhase;
pub use session_id::SessionId;
pub use timezone::{DEFAULT_TIMEZONE, Timezone};
