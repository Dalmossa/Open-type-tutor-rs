# AGENTS.md — OpenType Tutor (rewrite em Rust)

Backend Rust do OpenType Tutor (treinador de digitação adaptativo). Reescrita completa do backend de referência em NestJS/TypeScript, mantendo **contrato REST idêntico**, **mesmo schema SQLite** e **compatibilidade de credenciais** (ADR-025…028 em `ADR-RS.md`). A web Next.js existente continua consumindo esta API — nenhuma mudança nela.

Responda sempre em português do Brasil. Conteúdo de lição, mensagens de erro ao cliente e logs legíveis por humanos em **pt-BR** (ADR-011); identificadores, rotas, campo `code` de erro e mensagens de commit em **inglês**.

## Ordem de leitura antes de qualquer mudança

1. `docs/PRD.md` — RN01–RN40 e RNF01–RNF11: fonte única de regras de negócio e do catálogo de erros (§28.5). Sem rastreabilidade no PRD, não entra código em `domain`/`application`.
2. `docs/CONSTITUTION.md` — princípios: regra de dependência, SDD, TDD por tier, segurança, formato de erro RNF02, DoD.
3. `ADR-RS.md` — decisões do rewrite (stack, boundaries por crate, SQLite, paridade). `docs/ADR.md` (ADR-001…024) é o histórico da implementação de referência: ADRs são imutáveis; decisão nova = entrada nova em `ADR-RS.md`.
4. `BACKLOG-RS.md` — fases F0–F6 com o estado atual; `docs/SRD.md` e `docs/UI-UX-SRD.md` para interfaces.
5. Referência funcional: `/run/media/dalmo/Dados-Externo/Documentos/Projetos/Open-type-tutor-py` (backend TS + `web/`). **Somente leitura** — é a régua de paridade, não se edita nada nela.

## Regras duras

- **Boundary por crate (ADR-026):** `domain` não depende de ninguém (zero deps de runtime; `thiserror` é a única exceção declarada); `application` só de `domain`; `infrastructure` só dos contratos; `server` de todos. Violação não compila — não contorne com `path` extra ou re-exports.
- **TDD com nome RN:** cada regra de domínio nasce de teste falho nomeado `RNxx - descrição` (ex.: `RN14 - submit de sessão já completada não reprocessa`). RED→GREEN→REFACTOR; teste vermelho legítimo é evidência.
- **Contrato intocado:** rotas, payloads, status e códigos de erro idênticos à referência (ADR-028). Divergência é bug de port. Erro sempre `{ "error": { "code", "message" } }`, mensagem pt-BR do catálogo — nunca stack trace nem mensagem de lib vazando.
- **Segredos:** `JWT_SECRET` só por ambiente; proibido hash/senha/token em log, erro ou arquivo versionado. `data/*.sqlite` fica fora do git.
- **Verificar antes de adotar (ADR-025):** crate novo entra no `Cargo.toml` só no épico em que será usado, com versão confirmada (`cargo search`/`Cargo.lock`) e doc oficial daquela versão consultada antes do código. Nunca assuma assinatura de memória.
- **Schema igual ao da referência (ADR-027):** tabelas/colunas idênticas; o banco vivo da referência deve ser importável sem transformação. Mudança de schema = decisão nova em `ADR-RS.md`.

**Toda mudança de comportamento, rota ou variável atualiza a documentação na mesma branch.** Quando for introduzido um novo flag, rota, variável de ambiente ou mudança de lógica, a documentação correspondente (BACKLOG-RS.md, TASK_PROGRESS-RS.md, ADR-RS.md, README.md, PRD.md, AGENTS.md) deve ser atualizada na mesma branch antes do commit. Isso garante rastreabilidade e evita que documentação fique desatualizada em relação ao código.

## Comandos

```bash
# gates (ordem obrigatória antes de commit)
cargo fmt --check
cargo clippy --all-targets     # zero warnings
cargo test                     # por crate: cargo test -p domain / -p application / -p infrastructure / -p server
cargo build --release

# um teste específico (nome RN)
cargo test -p domain rn14

# referência funcional (somente leitura)
# /run/media/dalmo/Dados-Externo/Documentos/Projetos/Open-type-tutor-py
```

## Estrutura

```
Cargo.toml            # workspace (4 crates)
crates/domain/        # F1 — entidades, VOs, engines, traits de repo, erros (puro)
crates/application/   # F2 — use cases, DTOs, ports
crates/infrastructure/# F3 — SQLite/rusqlite, migrações, seeds, bcrypt, JWT, rate limit
crates/server/        # F4 — axum, validators, guards, error mapping + bin (composition root único)
ADR-RS.md             # ADR-025+ (decisões do rewrite)
BACKLOG-RS.md         # fases F0–F6
docs/                 # documentação da referência (PRD/SRD/CONSTITUTION/ADR/DESIGN/UI-UX-SRD/corpus)
```

## Convenções

- Commits conventional em inglês: `tipo(escopo): resumo` (`feat`, `fix`, `refactor`, `test`, `docs`, `chore`, `perf`, `build`, `ci`), subject ≤ 72; no corpo, rastreie qual RN/RNF o commit implementa.
- Branch curta por feature, trunk-based simples (merge frequente).
- `Cargo.lock` é comitado (binário final); `target/` e `data/*.sqlite` não.
- Números medidos (benchmarks, paridade) vão para `TASK_PROGRESS-RS.md` junto do marco.
