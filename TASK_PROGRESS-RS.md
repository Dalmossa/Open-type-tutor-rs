# TASK_PROGRESS-RS — marcos do rewrite em Rust

Registro de marcos, evidências (gates) e números medidos. Convenção herdada da referência: cada marco referencia RN/RNF e o commit correspondente.

## Marcos

| Marco | Conteúdo | Gates | Commit |
|---|---|---|---|
| M1 (F0) | Fundação: `git init` (main); `.gitignore`; workspace cargo com 4 crates (`domain`, `application`, `infrastructure`, `server`) sem dependências — boundary por crate declarado em `ADR-RS.md` (ADR-025…028); `AGENTS.md` raiz; `BACKLOG-RS.md` (fases F0–F6 com rastreabilidade RN); `LICENSE` (ISC) copiado da referência; `docs/` importado intacto como fonte de verdade (PRD RN01–RN40, SRD, ADR-001…024, CONSTITUTION, DESIGN, UI-UX-SRD, corpus) | fmt ✓ · clippy 0 ✓ · test 8 suítes ✓ · release ✓ | `ad16252` (docs) + `6787117` (scaffold) |

## Decisões autônomas tomadas (reversíveis — revisar de manhã)

1. **OpenSpec não adotado neste repositório.** O usuário ofereceu; a governança nativa (`docs/PRD.md` + `BACKLOG-RS.md` + `ADR-RS.md` + `CONSTITUTION.md`) já cumpre o papel de spec-driven sem duplicar fontes. Se o usuário preferir OpenSpec, migramos os itens do `BACKLOG-RS.md` para `openspec/changes/` (esforço pequeno, nada de código perdido).
2. **Dependências de crate entram no épico em que serão usadas** (padrão slimcode): F0 não declara path deps entre crates — o lint `cargo::unused_dependencies` (warn por padrão no rustc 1.100) é gate de zero warnings. Cada `Cargo.toml` tem comentário indicando o épico de entrada.
3. **Convenção de nomes de teste RN em Rust:** função `snake_case` (`rn14_submit_de_sessao_ja_completada_nao_reprocessa`) + doc comment com a descrição completa em pt-BR (Rust não permite espaço em identificadores). Equivalente ao `RNxx - descrição` da referência.
4. **Versões candidatas da stack verificadas em 2026-12-24 via `cargo search` (crates.io):** axum 0.8.9, tokio 1.55.0, rusqlite 0.44.0, bcrypt 0.19.3, jsonwebtoken 12.0.0, thiserror 2.0.24, tracing 0.1.45, tracing-subscriber 0.3.24, chrono 0.4.46, chrono-tz 0.10.4, tower-http 0.7.1 (candidata). **Ainda falta consultar a doc oficial de cada versão antes do primeiro uso** (regra ADR-025) — feito no épico de cada crate.

## Números medidos

(nenhum ainda — benchmarks RNF06/RNF11 chegam no F5)
