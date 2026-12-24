//! `infrastructure` — implementações concretas do OpenType Tutor.
//!
//! Camadas futuras (F3): `database` (repositórios SQLite + migrações + seeds do
//! currículo e do corpus de 500 frases), `auth` (bcrypt 12 rounds, JWT HS256,
//! refresh rotativo, hash SHA-256 de tokens), `rate_limit`, `logger`.
//! Depende dos contratos definidos em `domain`/`application` (DIP).
