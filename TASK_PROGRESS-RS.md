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

| M2 (F1) | **F1 completo — núcleo de domínio portado**: 14 entidades (`User`, `UserProfile`, `TypingSession` com máquina de estados + RN14 idempotente, `Lesson`, `KeyPerformance` com motor de mastery RN04–RN10, `Progress`, `ProgressCard`, `PracticePacingState` RN33/RN34, `DailyMetricsAggregate` RN35, `AdminSettings`, `PasswordResetToken`, `KeystrokeEvent`, `SessionMetrics` RN21/RN22, `KeyMasteryTransition`), 5 VOs (`Email`, `Layout`, `SessionId`, `Timezone` RN37, `PedagogicalPhase`), erros (`DomainError` 14 códigos + `ValidationError` + `RepoError`), config (`AdaptiveParams` espelhando `adaptiveParams.ts`), 13 traits de repositório (síncronas, ADR-029 item 7) e 6 engines (`MetricsEngine` RN01–RN03/RN12/RN21/RN22, `AdaptiveLessonEngine` RN19/RN23 com ordem de soma FP preservada, `MasteryProximityIndex` RN36, `LessonPerformanceEngine` RN32, `ProgressionEngine` PRD §23, `PedagogicalProgressionEngine` RN24–RN29 com RN28 prioritária). ADR-029 registrada (exceções de dependência do domínio + convenções de port: clock injetado, `js_round`, `toISOString`, ordem de inserção, tipos numéricos). Desvio documentado D4 (data do cartão em UTC). | **285 testes** · fmt ✓ · clippy 0 ✓ · release ✓ | `b4e957a`…`94f1905` (10 commits) |

| M3 (F2.1+F2.2) | **Camada de application — ports + auth**: ports síncronos (`PasswordHasher`/`PasswordValidator`, `TokenService` com claims e `TokenVerifyError`→`TOKEN_EXPIRED`/`INVALID_TOKEN` na borda, `TokenHasher` determinístico — bcrypt salgado quebraria `find_by_token_hash`, `RateLimiter`); `UseCaseError` agregando Validation/Domain/Storage/Port/Token com o mapeamento `toAppError.ts` documentado; 6 use cases de auth portados 1:1 (US-001 registro; US-002 login com erro idêntico para email inexistente × senha errada; rotação de refresh com revogação por `jti`; forgot-password com resposta igual nos dois casos e `devToken` omitido em prod; reset com erros codificados inválido/expirado/usado; reset admin revogando **todas** as sessões do usuário). Dobros de teste compartilhados espelhando os da referência. | **314 testes** (285 domain + 29 application) · fmt ✓ · clippy 0 ✓ · release ✓ | `0b28de4` |

## Números medidos

(nenhum ainda — benchmarks RNF06/RNF11 chegam no F5)
