# BACKLOG-RS — plano de execução do rewrite em Rust

Rastreabilidade: cada item referencia as regras do `docs/PRD.md` (RN01–RN40, RNF01–RNF11) e as decisões de `ADR-RS.md`. Fluxo de trabalho herdado da referência (`docs/README.md` "Contribuindo" + `docs/CONSTITUTION.md`): **spec-first, TDD (RED→GREEN→REFACTOR), testes nomeados `RNxx - descrição`, gate completo antes de commit**.

Ordem dos gates (todo commit): `cargo fmt --check` → `cargo clippy --all-targets` (zero warnings) → `cargo test` → `cargo build --release`.

---

## F0 — Fundação (este marco)

- [x] `git init` (branch `main`)
- [x] `.gitignore` (target/, dados SQLite locais)
- [x] Workspace cargo com 4 crates (`domain`, `application`, `infrastructure`, `server`) — scaffold sem dependências (ADR-026)
- [x] `ADR-RS.md` com ADR-025…028 (stack, boundaries, SQLite, paridade)
- [x] `AGENTS.md` raiz (guia operacional do rewrite)
- [ ] Verificar doc oficial das versões candidatas antes do primeiro uso de cada crate (ADR-025) — **pendente até F1/F3/F4**
- [ ] `docs/LICENSE` copiado para a raiz com o repositório

## F1 — Núcleo de domínio (port puro, sem I/O)

Fonte de verdade: `docs/PRD.md` + engines da referência (`src/domain/services/*.ts`) + `src/domain/RN09-Mastery.md`. Meta: paridade dos ~664 testes da referência (camada de domínio pesa no limiar de cobertura ≥90% — `docs/CONSTITUTION.md` §7).

- [x] **F1.1** Entidades e value objects: `User`, `UserProfile`, `TypingSession`, `Lesson`, `KeyPerformance`, `Progress`, `ProgressCard`, `PracticePacingState`, `DailyMetricsAggregate`, `AdminSettings`, `PasswordResetToken`, `KeystrokeEvent`, `SessionMetrics`, `KeyMasteryTransition`; VOs `Email`, `Layout` (ABNT2/US-INTERNATIONAL), `Timezone`, `SessionId`, `PedagogicalPhase` — RN01–RN08, RN16–RN18
- [x] **F1.2** `MetricsEngine` (WPM, precisão, latência por tecla; erros finais `max(0, errors − corrections)` RN21; dead-keys do primeiro compose ao último keydown) — RN19–RN22
- [x] **F1.3** Motor adaptativo + mastery: `WeakKeyScore`, pesos neural-like, pools de reforço (arredondamento determinístico por maior resto, desempate `WEAK > CONSOLIDATING > MASTERED` RN19), `AdaptiveLessonEngine`, `MasteryProximityIndex`; 3 sessões aprovadas consecutivas (≥95% precisão, ≥30 tentativas, latência ≤500ms), regressão após 3 não aprovadas — RN09/RN10 (`src/domain/RN09-Mastery.md`)
- [x] **F1.4** Progressão: `ProgressionEngine`, `PedagogicalProgressionEngine`, `LessonPerformanceEngine`, fases pedagógicas, pacing ergonômico (15 min prática → pausa ≥3 min, RN33/RN34) — RN23–RN34
- [x] **F1.5** Agregações de dashboard: heatmap por tecla, tendência por período, agregação diária no fuso local (RN34–RN37), `DailyMetricsAggregate`
- [x] **F1.6** Erros de domínio (`DomainError` + subclasses) e config de parâmetros adaptativos (`adaptiveParams`, `authParams`, `timeUnits`) — paridade com `src/domain/config/`

## F2 — Application (casos de uso + DTOs)

- [x] **F2.1** Ports: `IPasswordHasher`, `IPasswordValidator`, `ITokenService`, `ITokenHasher`, `IRateLimiter`
- [x] **F2.2** Auth: `RegisterUser`, `Login`, `RefreshToken`, `RequestPasswordReset`, `ConfirmPasswordReset`, `AdminResetUserPassword` — RN01–RN05
- [x] **F2.3** Sessões: `StartTypingSession`, `StartFirstSession`, `PauseTypingSession`, `ResumeTypingSession`, `SubmitTypingSession` (idempotente RN14; descarte de dados insuficientes RN22), `AbandonTypingSession` — RN11–RN22
- [x] **F2.4** Lições/progresso: `ListLessons`, `GetLesson`, `GetNextPedagogicalLesson`, `GetReinforcementLesson`, `GetLessonPacingStatus`, `GetLessonPerformance`, `GetUserProgress`, `GetUserKeyPerformance`, `SubmitProgressCard`, `GetPracticeStatus`, `CheckErgonomicSafety`, `ResetProgress`, `UpdateUserLayout` — RN23–RN34
- [x] **F2.5** Dashboard/admin/usuário: `GetDashboardHabits`, `GetDashboardMastery`, `GetDashboardProximity`, `GetAdminSettings`, `UpdateAdminSettings`, `GetUser` — RN33–RN40

- **Rate limit recuperação de senha**: políticas `FORGOT_POLICY` (5/15min) e `RESET_POLICY` (10/15min) nas rotas `/auth/forgot-password` e `/auth/reset-password`; chave por IP com `resolve_ip()` considerando `TRUSTED_PROXY_IP` e `X-Forwarded-For`; resposta 429 diferenciada.

- [ ] **F2.6** Repositórios in-memory (dobros de teste espelhando os `InMemory*Repository` da referência) + DTOs de resposta

> **Testes de referência ainda não portados** (produção já portada; cobertura via harness A/B do F5 + portar quando houver budget): `GetUserProgress.test.ts`, `GetUserKeyPerformance.test.ts`, `GetLesson.test.ts`, `PracticePacing.test.ts` (GetPracticeStatus/GetLessonPacingStatus), `GetDashboard*.test.ts` (versões compactas já portadas), `AdminSettings.test.ts`, `SubmitTypingSessionCompose.test.ts`, `nest-app.test.ts`/`fullFlow.test.ts` (e2e — cobertos pelo parity F5).

## F3 — Infrastructure (SQLite, auth, rate limit)

- [x] **F3.1** Migrações SQL reproduzindo o schema final das 17 migrações da referência (`0001_schema.sql`, ADR-027) + verificação de paridade com `data/opentype.sqlite` da referência; extensão própria `0002_refresh_tokens.sql` (revogação persistida, ADR-034) aplicada depois de `0001`, sem alterar nenhum objeto da referência e preservando a importação do banco vivo
- [x] **F3.2** Seeds: currículo pedagógico (`pedagogicalCurriculum`) + corpus de 500 frases ASCII (`frases-motivacionais.md` → `phraseCorpus.ts`)
- [x] **F3.3** 13 repositórios SQLite (interface ↔ implementação), incluindo `phraseCorpus` e datas/horas no formato da referência — corpus de 500 frases + `InMemoryNGramRepository` (F3.4 da execução: `normalize_ascii`, cache de ~800k substrings, word lists verbatim, fallback de combinações via LCG, teto de 100) + **13 repositórios SQLite sobre `Arc<Mutex<Connection>>` (ADR-030)**: user, user_profile, practice_pacing, typing_session, key_performance, progress, lesson, progress_card, daily_metrics_aggregate, key_mastery_transition, admin_settings, password_reset_token, **refresh_token** (ADR-034)
  - Formatos verificados no banco vivo (dump 2026-12-24): datas ISO com `Z` (exceto `admin_settings.updatedAt` = formato TypeORM `YYYY-MM-DD HH:MM:SS`); JSON camelCase em metrics/keystrokes/targetKeys/keysPracticed/keyCounts/insecureKeys; booleanos 0/1
  - Insight de paridade: o teste "ordena frases por cobertura" da referência só vale porque o teto de 100 corta antes das palavras — portado com o teto fiel
- [x] **F3.4** Auth: `BcryptPasswordHasher` (12 rounds — **verifica hash `$2b$` real gerado pelo bcryptjs da referência**), `JwtTokenService` (HS256 jsonwebtoken 12 + `rust_crypto`, access 15m/refresh 30d rotativo, **revogação persistida em SQLite** via `RefreshTokenRepository` — ADR-034; `ConfirmPasswordReset` e `AdminResetUserPassword` revogam todas as sessões do usuário), `Sha256TokenHasher` (golden vector da referência), `AuthPasswordValidator` (UTF-16 min 8), `InMemoryRateLimiter` (janela fixa, paridade exata) — ADR-028 validado
- [x] **F3.5** Logger estruturado (tracing env-filter; `RUST_LOG` > padrão dev/prod) + leitura de env (`PORT`, `DB_PATH`, `JWT_SECRET`, `CORS_ORIGINS`) com parser puro testável; `JWT_SECRET` obrigatório fora de development, ≥ 32 bytes e ≠ fallback dev (RNF08, ADR-034)

## F4 — Presentation (axum, contrato idêntico)

- [x] **F4.1** Rotas: `/auth/*`, `/users/*`, `/lessons/*`, `/sessions/*`, `/me/*`, `/me/dashboard/*`, `/admin/*`, `/health` — mesmos métodos/status da referência (26 rotas; `StartFirstSession` **não** roteado — a referência não o expõe em nenhuma controller)
- [x] **F4.2** Validators com mapas de mensagem pt-BR (equivalente Zod→serde; ADR-011) + `zodErrorMap` paridade (issues acumulados como `safeParse`; descoberta: JSON malformado/>1mb ⇒ **500 INTERNAL**, não 400/413 — erros do body-parser não são `HttpException` nem têm `.code`; verificado no node da referência)
- [x] **F4.3** Guards Bearer + admin; posse/autorização nos use cases (RN16/RN17) — ordem das camadas invertida vs. registro (tower: última `route_layer` é a mais externa) equivalendo a `@UseGuards(AuthGuard, AdminGuard)`
- [x] **F4.4** Error mapping: `DomainError`→HTTP com `ERROR_CODES` da referência e formato RNF02; rate limit middleware (login 10/15min, refresh 30/15min; `Retry-After`; responde antes do use case)
- [x] **F4.5** Composition root único no binário (ADR-024 equivalente) + CORS (só com `CORS_ORIGINS` não vazio; métodos GET/POST/PATCH/DELETE; maxAge 3600)

## F5 — Paridade e benchmarks

- [x] **F5.1** e2e `fullFlow` paridade (HTTP→use case→domínio→repo→SQLite), espelhando `src/e2e/fullFlow.test.ts` — `crates/server/tests/fullflow.rs` (6 testes): fluxo completo + RN14 + RNF08 + RN16/RN17 + wiring do rate limit (app isolado por cenário) + as 6 rotas recuperadas (admin settings/lesson pacing com SQLite real). O teste estrutural TOKENS↔providers vira "nenhuma rota morta" (grafo único por construção). Fixture espelha o banco de teste da referência (só migrações + a lição fixture).
- [x] **F5.2** Harness A/B: `scripts/ab_parity.py` (stdlib pura) — mesmas requisições contra a referência (rodada do fonte via tsx, Node 24/ABI 137; cópia do banco — D1) e o Rust (release); diff JSON com normalização explícita; reforço comparado **às cegas** (fallback `Math.random`/LCG). **42/42 passos em paridade.** Apanhou 3 bugs reais (corrigidos): RN14 f64 de 17 dígitos (ADR-031), `timezone` faltando no `PATCH /users/me`, e a máscara de teste por `Value` re-parseado.
- [x] **F5.3** RNF06: submit `p95 ≤ 150ms` (1500 eventos) — **ATENDIDO: p95 18,5ms** (Rust, `bench/submit.mjs` + autocannon 9, 10 conexões/10s, 0 non-2xx). Mesma máquina: referência **67,0ms** → Rust **3,6× mais rápida**; **ADR-030 mantido** (sem regressão, sem `spawn_blocking`).
- [x] **F5.4** RNF11: dashboard `p95 ≤ 500ms` (1 ano de dados) — **ATENDIDO: p95 4,7ms** (365 agregados diários, `bench/dashboard.mjs`, 4.123 req/s, 0 non-2xx). A pré-computação (ADR-020) faz o trabalho: lê ≤90 agregados por request.

## F6 — Integração com a web existente

- [x] **F6.1** Apontar `web/.env` (`BACKEND_URL`) para a API Rust; smoke dos fluxos de `docs/UI-UX-SRD.md` — o web **não** foi editado (repo de referência read-only): o default `BACKEND_URL` já é `http://localhost:3000` (`.env.example` + `next.config.ts`), então o cutover é subir a API Rust na 3000 (D3 confirmado) e passá-lo explícito via env. Smoke em `scripts/web-smoke/`: **`api-flows.mjs` 68/68** (contrato dos fluxos §5/§6, direto + via proxy `/api` do web) e **`browser-smoke.mjs`** (Chrome headless: registro via server action → cookies httpOnly → navegação pela área do aluno) com **zero console/network errors reais**. Fluxo admin verificado à parte (promoção + GET/PATCH `/admin/settings` 200).
- [x] **F6.2** Registro desta fase em `TASK_PROGRESS-RS.md` com números medidos — marco **M10** + status de cutover + achados (rate limiter de login, `/app/session` inexistente, favicon).
