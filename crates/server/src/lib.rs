//! `server` — apresentação HTTP (axum) + composition root do OpenType Tutor.
//!
//! Camadas futuras (F4): `routes` (auth, users, lessons, sessions, me, dashboard,
//! admin, password-reset, health), `validators` (mapas de mensagem pt-BR — ADR-011),
//! `guards` (Bearer + admin), `error_mapping` (formato `{ "error": { "code",
//! "message" } }`, RNF02). O binário (`main.rs`) monta o grafo de dependências
//! num único composition root (equivalente Rust do ADR-024 da referência).
