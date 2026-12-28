//! `infrastructure` — implementações concretas do OpenType Tutor (F3).
//!
//! Port de `src/infrastructure/` da referência: SQLite (rusqlite, schema e
//! seeds idênticos aos da referência — ADR-027), auth (bcrypt 12 rounds,
//! JWT HS256, refresh rotativo), rate limiter e repositórios. Depende dos
//! contratos de `domain` (e, a partir dos repositórios, dos ports de
//! `application` quando necessário).

pub mod auth;
pub mod config;
pub mod database;
pub mod logger;
pub mod ngrams;
pub mod repositories;
pub mod seeds;
pub mod transaction;
