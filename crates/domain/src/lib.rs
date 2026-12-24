//! `domain` — lógica de negócio pura do OpenType Tutor (RN01–RN40 do `docs/PRD.md`).
//!
//! Port fiel da camada `src/domain/` da implementação de referência
//! (NestJS/TypeScript). Regra de boundary (ADR-026): nenhuma dependência de
//! I/O, rede, HTTP ou runtime assíncrono; apenas computação pura (ADR-029).
//!
//! Convenções de port (ADR-029): relógio injetado nos métodos que na referência
//! leem `Date.now()`/`new Date()`; `js_round` para o arredondamento do JS;
//! contagens/durações inteiras, taxas/scores `f64`; ordem de inserção preservada
//! onde é semântica (arrays) e determinística onde não é (mapas).
//!
//! Mensagens de erro/validação em pt-BR (ADR-011); identificadores em inglês.

pub mod config;
pub mod entities;
pub mod errors;
pub mod math;
pub mod repositories;
pub mod services;
pub mod value_objects;
pub mod wire;
