//! Traits de repositório — port de `src/domain/repositories/` (apenas interfaces;
//! implementações vivem em `infrastructure`, F3). Síncronas por decisão ADR-029
//! (item 7): a referência é `async` só por convenção TS; `better-sqlite3` é síncrono.
