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

| M4 (F2.3) | **Cluster de sessão portado**: `sessionCommand` (assertSessionOwner + applySessionTransition com erro codificado), StartTypingSession (RN33 break/new-block + override de admin settings), Pause/Resume/Abandon (esqueleto comum via macro: not-found → posse → transição → save), CheckErgonomicSafety (RN28 prioritário), StartFirstSession (gate de check-in + RN25), **SubmitTypingSession** (RN14 idempotente, RN13, RN09/RN10 com baseline de mastery + timeline ADR-020, RN33/RN34 pacing, RN35/RN37 agregado no dia local do fuso do perfil, RN22 fora do agregado; quirk do duplo cálculo preservado; ordem de inserção das teclas preservada). 9 dobras in-memory espelhando os `InMemory*Repository` da referência. 25 testes do cluster + 20 de Submit + 5 de StartFirst. | **361 testes** · fmt ✓ · clippy 0 ✓ · release ✓ | `8b51006` + testes |

| M5 (F2 completo) | **Camada de application completa**: F2.3 sessões (start/pause/resume/abandon/submit/first/check-in + `sessionCommand`), F2.4 lições/progresso/pacing (12 use cases: ListLessons, GetLesson, GetNextPedagogicalLesson, GetReinforcementLesson com fallback RN23, GetPracticeStatus/GetLessonPacingStatus RN33/RN34, GetLessonPerformance RN32, GetUserProgress, GetUserKeyPerformance, SubmitProgressCard RN26(d) fail-closed, ResetProgress RN31, UpdateUserLayout), F2.5 dashboard/admin/usuário (GetDashboardHabits RN34/RN35/RN37 com janelas 30/90/7d e `shiftLocalDate` em aritmética UTC, GetDashboardMastery, GetDashboardProximity RN36, GetAdminSettings com fallback-fábrica, UpdateAdminSettings parcial, GetUser RN16/RN17). Testes portados: SubmitProgressCard (7), GetNextPedagogicalLesson (7), GetReinforcementLesson (3), ResetProgress (4), dashboard (6) + transições/start/check-in (21). Testes de referência remanescentes listados no BACKLOG-RS. | **400 testes** · fmt ✓ · clippy 0 ✓ · release ✓ | `ff299ef`…`19d44cb` |

| M6 (F3 parcial) | **Infraestrutura — schema, seeds e corpus de n-gramas**: `0001_schema.sql` consolidado das 17 migrações TypeORM (dump do banco vivo da referência — tabelas/colunas/constraints/defaults/índices idênticos), **teste de paridade de DDL contra o banco vivo** (read-only, via `OPENTYPE_REF_DB`) verde; seeds gerados do banco vivo (107 lições: 27 sem fase + 80 com fase; admin_settings default) com `INSERT OR IGNORE`; `open()` cria diretório/WAL/migração/seed — abrir o banco da referência é no-op (caminho de importação D1 preservado). Corpus de 500 frases pt-BR gerado verbatim do `phraseCorpus.ts` + `normalize_ascii` (mapa estático Latin-1, travado por teste de propriedade ASCII) + `InMemoryNGramRepository` completo (cache de ~800k substrings, word lists com duplicatas fiéis, frases ABNT2-only, ranking por cobertura, fallback LCG, teto 100). Insight de paridade registrado: o teto de 100 é o que mantém a asserção de ordenação da referência válida. | **420 testes** · fmt ✓ · clippy 0 ✓ · release ✓ | `176c6ac` + `e4b4aeb` |

| M7 (F3 completo) | **Infraestrutura completa — repositórios, auth, config e logger**: 12 repositórios SQLite sobre `Arc<Mutex<Connection>>` (ADR-030: chamadas síncronas + WAL + recuperação de envenenamento via `into_inner`; gatilho de revisão = benchmarks F5). Semânticas de paridade portadas do TypeORM + dump do banco vivo: `save()` = upsert `ON CONFLICT`; key_performance/progress preservam `id` via chave natural (`existing?.id ?? row.id`); typing_sessions `ORDER BY id ASC`; key_mastery_transition append-only `ORDER BY date ASC, id ASC`; progress_cards latest `ORDER BY date DESC` (tiebreak `id DESC` documentado); password_reset_tokens usa `tokenHash` como `id` + carimba `createdAt` a cada save (comportamento real do `toRow` da referência) + `rehydrate` na leitura (token expirado é fato, não erro de repositório — senão virava 500 em vez de 401); admin_settings singleton `id=1` com `updatedAt` em formato TypeORM `YYYY-MM-DD HH:MM:SS` (divergência registrada: o repo da referência escreve ISO, o seed vivo está em formato TypeORM — instrução do escopo F3 seguiu o seed); JSON camelCase com ordem de inserção ADR-029; booleanos 0/1. **Auth (ADR-028):** bcrypt 12 verificando hash `$2b$` real do bcryptjs da referência (custo confirmado no campo do hash); JWT HS256 (jsonwebtoken 12 **exige provider explícito — `rust_crypto`**; segredo vazio falha o boot, paridade do `jsonwebtoken` npm); refresh 30d com `jti` UUIDv4, rotação, revogação por jti e por usuário (em memória — limitação herdada documentada); `TokenVerifyError{Expired, Invalid}` com mapeamento path→codes documentado para F4; SHA-256 com golden vector da referência (`ee168b02…`); rate limiter janela fixa (count antes da decisão, `retry_after = max(0, …)`). **Config/logger:** parser puro de `PORT`/`DB_PATH`/`JWT_SECRET`/`CORS_ORIGINS` com semântica `??` estrita (vazio passa — divergência consciente: `PORT` inválido falha o boot em vez do `NaN` do JS); logger tracing com `RUST_LOG` > padrão (debug fora de produção, info em produção), `init` idempotente. | **513 testes** (285 domain + 115 application + 113 infrastructure) · fmt ✓ · clippy 0 ✓ · release ✓ (24,8s) | `0cf14f0` + `b788c13` |

| M8 (F4 completo) | **Apresentação completa — contrato REST idêntico**: 26 rotas nos 10 controllers da referência (`/auth/*`, `/users/*`, `/lessons/*`, `/sessions/*`, `/me/*` pedagogical+progress+dashboard, `/admin/*`, `/health`) com mesmos métodos/status (register 201; demais 200); `StartFirstSession` **não** roteado (verificado: a referência não o expõe — paridade de contrato manda). **Error mapping (RNF02):** catálogo `ERROR_CODES` espelhado literalmente (27 códigos travados por teste); `DomainError` mantém mensagem própria + status do catálogo; `UseCaseError::Token` mapeia o caminho de **refresh** (`REFRESH_TOKEN_EXPIRED`/`INVALID_REFRESH_TOKEN` — decisão do port F3 cumprida); storage/port nunca vazam (500 INTERNAL, detalhe só no log). **Validators (ADR-011):** equivalente Zod com `zodErrorMap` pt-BR (issues acumulados como `safeParse`; strict = `unrecognized_keys` — PRD §13.1; paths `keystrokes.N.campo`; exceção `DEAD_KEY_COMPOSE` TASK-084). **Descoberta de paridade:** JSON malformado e body >1mb respondem **500 INTERNAL** (não 400/413) — erros do body-parser não são `HttpException` nem têm `.code`, o filtro da referência cai em INTERNAL (verificado no node da referência; nenhum teste da referência trava o comportamento). **Guards:** Bearer com prefixo exigido (mutação 3 do ADR-024), `TOKEN_EXPIRED`/`INVALID_TOKEN`, admin 403/401; ordem tower corrigida (última `route_layer` é a mais externa). **Rate limit:** login 10/15min e refresh 30/15min como route layers — respondem **antes** do use case (paridade do e2e), `Retry-After = ceil(ms/1000)`, chave `prefixo:ip` com fallback `unknown`. **Composition root único** (`composition.rs` + binário fino — ADR-024 Rust): main lê env, abre SQLite (WAL/migrate/seed), serve em `PORT` (default 3000) com `ConnectInfo`; CORS só com `CORS_ORIGINS`. **Deps verificadas (Lei 5/ADR-025, 2026-12-24):** axum 0.8.9 (docs.rs: sintaxe `{id}`, `serve`, re-export `ServiceExt`), tower-http 0.7.1 cors (http ^1 = compatível), tokio 1.55.0, chrono 0.4.46. Smoke test do binário release: health → register → login → /users/me com Bearer ✓. | **628 testes** (285 domain + 115 application + 113 infrastructure + 41 server unit + 74 server contract) · fmt ✓ · clippy 0 ✓ · release ✓ (30,8s) | `245fa6f` + `f309b9f` |

| M9 (F5 completo) | **Paridade e benchmarks — contrato provado idêntico e mais rápido que a referência**. **F5.1** `fullFlow` e2e portado (`crates/server/tests/fullflow.rs`, 6 testes): fluxo completo + RN14 idempotente + RNF08 refresh + RN16/RN17 + wiring do rate limit (app isolado por cenário, 429+Retry-After) + as 6 rotas recuperadas (admin settings/lesson pacing com SQLite real); o teste estrutural TOKENS↔providers vira "nenhuma rota morta" (grafo único por construção). **F5.2** Harness A/B `scripts/ab_parity.py` (stdlib pura): mesmas requisições contra a referência (rodada do fonte via tsx, Node 24/ABI 137 — o `dist/` commitado é anterior ao ADR-024; cópia do banco, D1) e o Rust release; **42/42 passos em paridade**, reforço comparado às cegas (fallback `Math.random`/LCG). Apanhou **3 bugs reais**, corrigidos: (1) RN14 f64 de 17 dígitos reload 1 ulp acima → `arbitrary_precision` + `ExactF64` (**ADR-031**); (2) `timezone` faltando no `PATCH /users/me` (a anotação TS do controller mente em runtime — o wire real é o `UserProfileDTO`); (3) máscara de teste por `Value` re-parseado (o `fullFlow` comparava f64 lossy igual nos dois corpos). **F5.3/F5.4** Benchmarks autocannon (mesma máquina, i7-1165G7): **RNF06 submit p95 18,5ms ATENDIDO** (referência 67,0ms → Rust **3,6× mais rápida**; **ADR-030 mantido**, sem `spawn_blocking`); **RNF11 dashboard p95 4,7ms ATENDIDO** (365 agregados; pré-computação ADR-020 lê ≤90 por request). **ADR-032** registra o desvio de data do cartão (D4): port em UTC vs fuso do servidor na referência — o campo está **fora do wire** (helper de domínio), zero impacto de paridade de API; alternativas de uma linha ficam para o usuário decidir. Deps do bench verificadas (Lei 5): autocannon 9 (JS puro, sem módulo nativo). | **638 testes** (285 domain + 115 application + 117 infrastructure + 41 server unit + 6 fullflow + 74 contract) · fmt ✓ · clippy 0 ✓ · release ✓ | `78d23cd` + `8f7e3ac` + `d047787` + `82f70c4` + `dde35cb` |
| M10 (F6 completo) | **Integração web × API Rust — cutover verificado**. O app web existente (Next.js, repo de referência *read-only*) foi apontado para a API Rust **sem editá-lo**: o default `BACKEND_URL` já é `http://localhost:3000` (`.env.example` + `next.config.ts`), então o cutover é subir a API Rust na 3000 (**D3 confirmado**) — `JWT_SECRET` (env, gerado inline, nunca impresso), `DB_PATH` temporário (D1: dados de smoke, não o banco real) e `CORS_ORIGINS` para a origem do web. **Smoke em dois níveis** (`scripts/web-smoke/`, `d6fdabf`): (1) `api-flows.mjs` (sem deps) — **68/68** verificações de contrato dos fluxos do `UI-UX-SRD.md` (§5 auth, §6 área do aluno), direto na API **e** via proxy `/api` do web; (2) `browser-smoke.mjs` (`puppeteer-core` + Chrome do sistema, sem download de Chromium) — dirige o web real headless (registro via server action → cookies httpOnly `ott_access`/`ott_refresh` → navegação por /app, dashboard, lessons, progress, profile) capturando console/pageerror/requestfailed/≥400: **zero erros reais**. Caminho de sucesso do admin verificado à parte (promoção via SQL no DB temp → GET/PATCH `/admin/settings` **200**; o 403 de não-admin já sai no api-flows). **Achados de cutover:** (a) o **rate limiter de login (10/15min/IP)** é exaurido por execuções repetidas de smoke mesmo IP — reiniciar a API entre runs (em memória por processo); é o rate limiter funcionando (paridade F4), documentado no README do smoke; (b) **`/app/session` não existe no web** — a SRD §3.2 lista a rota, mas a tela de digitação vive dentro de `/app/lessons` (`TypingInterface`/`useTypingSession`); o smoke navega pelas rotas reais; (c) **favicon 404** (o web não versiona `favicon.ico`) — ruído cosmético pré-existente, filtrado do veredito; (d) server-action POSTs em `/app/*` (sessão/refresh) funcionam (200); (e) auth é cookie httpOnly setado por server action (JS não lê) — o smoke autentica pelo fluxo real de registro. **Nenhum código Rust mudou** (só integração) — workspace segue 638 testes, fmt/clippy-0/release verdes. | **638 testes** (inalterado — F6 não toca Rust) · fmt ✓ · clippy 0 ✓ · release ✓ · smoke API 68/68 ✓ · smoke browser zero erros ✓ | `d6fdabf` |

## Números medidos

### Ambiente (bench F5.3/F5.4 — mesma máquina para Rust e referência)

| Componente | Especificação |
|---|---|
| CPU | 11th Gen Intel Core i7-1165G7 @ 2.80GHz (8 núcleos lógicos) — mesmo modelo do baseline do `BENCH_ENV.md` |
| RAM | 7.5 GiB |
| SO | Linux 7.3.5-070305-generic |
| Rust | release (otimizado) · rusqlite 0.44 bundled (WAL) · axum 0.8.9 · tokio 1.55 |
| Referência | NestJS 12 + better-sqlite3 (Node 24.21.0 / ABI 137) · tsx a partir do fonte |
| Ferramenta | autocannon 9 (10 conexões, 10s) · p95 calculado à mão (metodologia `BENCH_ENV.md`) |

### RNF06 — submit (1500 eventos, ~150KB)

| Métrica | Rust (axum/rusqlite) | Referência (mesma máquina) |
|---|---|---|
| **p95** | **18,5ms** ✅ (alvo ≤150ms) | **67,0ms** |
| média | 14,4ms | 37,6ms |
| p50 / p90 / p97.5 / p99 | 14,0 / 17,0 / 19,0 / 21,0ms | 35,0 / 64,0 / 71,0 / 75,0ms |
| requisições (10s) | 6720 (672 rps) | 2619 (262 rps) |
| throughput | 280 KiB/s | 142 KiB/s |
| non-2xx | 0 | 0 |
| submit frio (cálculo completo) | 21,7ms | 41,0ms |
| RSS pico (VmHWM) | 164,5 MiB | 57,3 MiB |

**Veredito: RNF06 ATENDIDO** (p95 18,5ms ≤ 150ms, 0 non-2xx). Rust é **3,6× mais rápido** que a referência na mesma máquina (p95) e 2,6× em throughput.

**ADR-030 (rusqlite síncrono): MANTIDO.** O gatilho de revisão era "regressão contra a referência sob concorrência" — não há: o Rust está 3,6× **abaixo** da referência. `spawn_blocking` não é necessário.

**Achado (RSS):** o pico do Rust (164,5 MiB) é ~3× o da referência (57,3 MiB), dominado pelo cache de n-gramas (~800k substrings) construído **eager** no composition root mesmo para rotas que não o usam (submit); a referência constrói sob demanda. Não viola RNF (os alvos são latência). Otimização futura possível: lazy init do cache — registrado, não corrigido (fora do escopo F5).

### RNF11 — dashboard (1 ano de dados)

| Métrica | Rust |
|---|---|
| **p95** | **4,7ms** ✅ (alvo ≤500ms) |
| média | 1,9ms |
| p50 / p90 / p97.5 / p99 | 2,0 / 3,0 / 5,0 / 7,0ms |
| requisições (10s) | 45341 (4123 rps) |
| throughput | 37,0 MiB/s |
| non-2xx | 0 |
| RSS pico (VmHWM) | 149,8 MiB |

**Veredito: RNF11 ATENDIDO** (p95 4,7ms ≤ 500ms — ~100× de folga). A pré-computação (ADR-020) faz o trabalho: a rota lê ≤90 `DailyMetricsAggregate` (janela de tendência) independentemente do tamanho do histórico (365 agregados semeados).

**Nota de paridade:** o `bench:dashboard` da referência semeia 500 *sessões* — que o dashboard não lê (só lê agregados) — medindo um dashboard de agregados vazios; o próprio `BENCH_ENV.md` registra RNF11 como "Pendente implementação". Aqui o seed são os 365 agregados diários que o PRD/`BENCH_ENV.md` descrevem (chaves de data no fuso local do perfil, RN37) — o pior caso real.

### Paridade de contrato (F5.2)

**42/42 passos em paridade** (harness A/B `scripts/ab_parity.py`): health, auth (register/login/refresh/rotacionar), recuperação de senha (forgot/reset/devToken), usuários (me/layout), lições (lista/detalhe/filtros), sessões (start/pause/resume/submit + RN14 idempotente + posse RN17), reforço (comparação às cegas), progresso, key-performance, practice-status, lesson-pacing, lessons-performance, pedagógica, dashboard ×3, ergonômico, admin settings (get/patch/validação/403/401), guards anônimos. Três bugs reais corrigidos no caminho (M9 + ADR-031).

### Web smoke (F6 — cutover web × API Rust)

| Verificação | Resultado |
|---|---|
| Fluxos de API (`api-flows.mjs`, direto 3000 + proxy 3002/api) | **68/68** ✓, 0 falhas |
| Browser headless (`browser-smoke.mjs`: registro → /app → 5 páginas) | **zero** console/network errors reais |
| Admin settings GET/PATCH (como admin, após promoção) | **200** ✓ |
| Admin como não-admin | **403 FORBIDDEN** ✓ |
| Cutover | web roda contra a API Rust na 3000 (**D3 confirmado**) |

Erros capturados e **filtrados como benignos** (não são regressão de contrato): favicon 404 (o web não versiona `favicon.ico` — pré-existente, cosmético) e 1 server-action POST `ERR_ABORTED` cancelado pela própria navegação do smoke (`postData:[]`). Auth é cookie httpOnly (server actions) — o smoke autentica pelo fluxo real de registro, não injetando cookie. **Cutover completo com dados reais de usuário continua esperando o D1** (importação do banco da referência — o smoke usou DB temporário fresh).

### Rate limit recuperação de senha (RN41, proposta)
- Políticas `FORGOT_POLICY` (5/15min) e `RESET_POLICY` (10/15min) implementadas nas rotas `/auth/forgot-password` e `/auth/reset-password`
- Chave de limite por IP usando `resolve_ip()` com `TRUSTED_PROXY_IP` e `X-Forwarded-For`
- Limites isolados por cliente verdadeiro quando há proxy; múltiplos clientes atrás do mesmo proxy têm buckets separados
- Resposta 429 diferenciada para forgot/reset (já diferenciada para login)
- Testes: `cargo test --workspace` sem falhas; clippy sem avisos
- Estratégia validada: origem não confiável ignora header; proxy confiável retorna IP real; dois clientes têm limites separados
