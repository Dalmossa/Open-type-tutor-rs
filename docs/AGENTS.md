# AGENTS.md — OpenType Tutor

Compact operational guide. Every line below is something an agent would likely miss or get wrong without prior context.

## Developer commands

| Command | What it does |
|---|---|
| `npm run dev` | API hot reload (`tsx watch src/main-nest.ts`) + UI `dev:web` |
| `npm run dev:api` | API on port 3001 (`PORT=3001 npm run dev`) |
| `npm run dev:web` | UI web (`next dev`) — atalho para `npm --prefix web run dev` |
| `npm run build` / `npm start` | Compiles to `dist/` / runs `dist/main-nest.js` |
| `npm run lint` | ESLint strict + `eslint-plugin-boundaries`; fails if warnings > 40 |
| `npm run lint:fix` | Lint + prettier auto-fix |
| `npm run typecheck` | `tsc --noEmit` + `tsc -p tsconfig.bench.json` (covers `src/` **and** `bench/`) |
| `npm run test` | Vitest once — **does not** apply coverage thresholds |
| `npm run test:coverage` | Vitest + coverage v8 — **applies** tiered thresholds (the CI runs this) |
| `npm run migrate` | Applies migrations (schema + seed) via `tsx src/infrastructure/database/migrate.ts` |
| `npm run bench` / `bench:dashboard` / `bench:cena-a` | autocannon benchmarks (RNF06 / RNF11 / cena A) |
| `npm --prefix web run <lint|typecheck|test|build|dev>` | UI gates — CI **does not** run web/ gates |

**Order of gate: `lint → typecheck → test`**, then bench. CI only runs backend — web/ is not buildado/lintado/testado no CI. If you changed UI, run its gates manually.

**No dev env needed:** `npm run dev` (API 3000) + `npm run dev:web` (Next 3001, rewrites `/api/*` → localhost:3000).

## Composition root — single source of truth

`src/nestRuntime.ts` is the **only** place the dependency graph is mounted. It exports:

- `buildNestProviders(dataSource)` — the graph: repos, use cases, `TOKENS.*`
- `createNestApp(dataSource, options?)` — full `INestApp` with providers, `AppExceptionFilter`, global pipes (json/urlencoded), CORS, rate limit. Calls `app.init()` but **not** `listen()`.
- `createRuntimeDataSource()` — production `DataSource` with `runMigrations()`.

`src/main-nest.ts` is a thin 21-line entrypoint: `createRuntimeDataSource()` → `createNestApp()` → `listen(PORT)`. It does **not** mount anything.

**Why this matters:** Before ADR-024 there were four copies of the same graph (`main-nest.ts`, `composition-root.ts`, `e2e/fullFlow.test.ts`, `bench/benchHarness.ts`). Now there is one — it is impossible to exercise an app different from what prod raises.

Rule: **when adding a route, use case, or repo — edit only `buildNestProviders` in `src/nestRuntime.ts` and the token in `src/presentation/nest/nestTokens.ts`. No second root exists to forget.**

## Import convention

- `tsconfig` is `module: NodeNext` → **every relative import needs the `.js` extension**: `import { X } from './foo.js'`. Without it the build breaks.
- `@/*` alias → `src/*` exists in tsconfig and vitest, but **is not used anywhere in `src/`** (0 occurrences). Prefer relative paths.

## Lint — clean code + boundary rules

| Layer | Can import | Cannot import |
|---|---|---|
| `domain/*` | `domain`, `shared` | `application`, `infrastructure`, `presentation`, `express`, `typeorm`, `bcrypt`, `jsonwebtoken`, `zod`, `pino` |
| `application/*` | `application`, `domain`, `shared` | `infrastructure`, `presentation`, `express`, `typeorm`, `bcrypt`, `jsonwebtoken`, `pino` |
| `infrastructure/*` | `domain`, `application`, `shared`, `bcrypt`, `jsonwebtoken`, `typeorm`, `better-sqlite3` | `presentation`, `express` |
| `presentation/*` | `express`, `zod`, `@nestjs/common`, `@nestjs/core`, `@nestjs/platform-express` | `infrastructure`, `typeorm`, `bcrypt`, `jsonwebtoken`, `pino` |

**Categories that bypass rules:** `**/*.test.ts`, `bench/`, `scripts/`, `*.config.*`, `*.md`, composition root (`src/nestRuntime.ts` + `src/main-nest.ts`).

**Clean Code limits (warn):** `complexity ≤ 10`, `max-lines ≤ 300`, `max-lines-per-function ≤ 50`, `max-depth ≤ 4`, `max-params ≤ 4`, `no-magic-numbers` (enforceConst; ignores `0`, `1`, `-1`, `2`, `100`, HTTP codes, indices, defaults).

**Ratchet:** `npm run lint` runs with `--max-warnings 40`. New violations break the gate; paid violations may lower the teto. `npm run lint:baseline` runs without the teto to measure. CI executes `npm run lint` — the ratchet always applies.

**Critical ordering detail:** `lint-staged` runs `prettier --write` **then** `eslint --fix`. Reversing this (linter sees pre‑formatted file) lets violations slide because `max-lines` / `max-lines-per-function` measure line count and a reformat can add lines without changing logic. The current order is the only one that lets the linter see the final file.

**Exemptions (Clean Code off by file):** migrations/seeds/corpus (`max-lines`, `max-lines-per-function`, `no-magic-numbers off`); `*.test.ts` (`no-magic-numbers`, `max-lines`, `max-lines-per-function` off but `complexity` and `max-params` valido); composition root (`max-lines` off — wiring bootstrap); `src/domain/config/**` (`no-magic-numbers` off — parâmetros do próprio remédio).

## Typecheck

`npm run typecheck` = `tsc --noEmit` **and** `tsc -p tsconfig.bench.json`. Bench is **not** covered by `tsconfig.json` (`rootDir: "./src"`, include only `src/`); `tsconfig.bench.json` extends the main config and includes `src`/`bench`/`types`. Both must pass.

## Migrations — dual list, 13‑digit timestamps

`src/infrastructure/database/data-source.ts` maintains **two** lists:

- `SCHEMA_MIGRATIONS` — schema only, no seed. Used by `createTestDataSource()`.
- `ALL_MIGRATIONS` — schema + seed. Used by `createDataSource()` (runtime, boot, `npm run migrate`, bench).

**Every schema migration must be in **both** lists.** Diverging breaks the runtime without breaking the suite (tests use `SCHEMA_MIGRATIONS`, real DB uses `ALL_MIGRATIONS`).

**TypeORM orders by `parseInt(nomeDaClasse.slice(-13), 10)`** — not by array order. A 14‑digit suffix (e.g. `1700000000010`) parses as `7000000000010`. Do **not** rename classes to reorder — TypeORM matches by `name`, so a later re‑execution would duplicate columns.

**Never create a migration 016 that depends on tables created by 013, 011, or 010** — the suffix ordering means it would run before them.

**Parity test:** the `describe ADR-002/ADR-005 - paridade entre ALL_MIGRATIONS e SCHEMA_MIGRATIONS` in `data-source.test.ts` compares the resulting `sqlite_master` after both lists run. It bars regression.

## Test guidelines

- Vitest, `include: src/**/*.test.ts`, `environment: node`. Web uses `jsdom` + `web/test/setup.ts`.
- Coverage thresholds **by glob** (`CONSTITUTION.md` §7): `test:coverage` applies: `domain` 90/90/90 · `shared` 85/100/70 · `application` 80/80/75 · `infrastructure` 75/75/75 · `presentation` 70/70/60, global piso 60. `src/main-nest.ts` is **excluded** (covered by e2e). Baselines only go down — below baseline blocks only new or worsened code.
- **Mutation testing principle:** before marking a test covered, revert the implementation and verify it fails. The `Bearer ` prefix case: a 5‑char token makes `slice(7)` return `""` and the 401 comes from the empty check, not the prefix requirement — the test passed with the guard broken.
- Test naming: `RNxx - descrição` (rastreável ao PRD). Run focused: `npx vitest run -t "RN14"` or `npx vitest run src/domain/entities/User.test.ts`.
- Two testing datasources (in `src/infrastructure/database/testing.ts`):
  - `createTestDataSource()` — only `SCHEMA_MIGRATIONS`, no seed
  - `createSeededTestDataSource()` — all migrations, with seed
  - Both must produce the **same schema** — verified by the paridade describe in `data-source.test.ts`.

## Env & ports

| Variable | Where | Default |
|---|---|---|
| `PORT` | API | `3000` |
| `DB_PATH` | `databaseParams.ts` | `./data/opentype.sqlite` (pasta `data/` é gitignored) |
| `JWT_SECRET` | `infrastructure/auth/secrets.ts` | `dev-secret-change-in-production` — **obrigatório em produção** |
| `CORS_ORIGINS` | `main-nest.ts` | vazio = CORS desligado (lista separada por vírgula) |
| `BACKEND_URL` | `web/next.config.ts` + `web/services/api-client.ts` | `http://localhost:3000` |
| `NEXT_PUBLIC_API_URL` | `web/services/api-client.ts` (build-time) | vazio = usar o rewrite `/api` do Next |

**If `NEXT_PUBLIC_API_URL` is set**, the browser calls the backend directly (requires `CORS_ORIGINS`). Not optional under load: the Next rewrite is the bottleneck (RNF06 — p95 ~40 ms direto vs ~4,8 s via proxy). Backend and Next dispute port 3000 in dev; Next auto-increments. If using `dev:api` (port 3001), point `BACKEND_URL=http://localhost:3001`.

## Domain rules (PRD RN01–RN40 / RNF01–RNF11)

- **RN09/RN10 mastery:** `accuracy ≥ 0.95` **AND** `attempts ≥ 30` **AND** `avgLatency ≤ 500ms`, for 3 **consecutive** approved sessions → `MASTERED`; 3 non‑approved → regression. Two counters (`consecutiveMasterySessions`, `regressionSessions`) never rise together. `KeyAccuracy = 1 − ErrorRate` (RN20).
- **RN12** `CORRECTION` conserta erro existente, nunca cria novo.
- **RN14** submit idempotente: sessão `COMPLETED` devolve resultado cacheado.
- **RN16/RN17** auth extrai `userId` do JWT; posse checada no use case (`SESSION_NOT_OWNED`, `PROFILE_NOT_OWNED`).
- **RN19** desempate de arredondamento dos pools: `WEAK > CONSOLIDATING > MASTERED`.
- **RN21** `FinalUncorrectedErrors = max(0, TotalErrors − CorrectedErrors)`.
- **RN22** sessão `< 3000ms` **ou** `< 5` caracteres → `insufficient-data`, sem WPM.
- **RN33/RN34** pacing: 15 min de prática → pausa ≥ 3 min; macro-pausa de 3h a cada 3 lições.

**Never hardcode** these values — edit the central parameter file: `src/domain/config/adaptiveParams.ts` or `src/domain/config/authParams.ts`.

## Policy de idioma (ADR-011)

- `message` de erro, log para humano e conteúdo de lição em **pt-BR**.
- `code` de erro, identificadores, rotas e commits em **inglês**.
- Catálogo `code→message` em `src/shared/errors/ERROR_CODES.ts` (fonte: PRD §28.5) — **não** faça string de erro inline no controller.
- Validação Zod passa por `parseSchema` de `presentation/validation/zodErrorMap.ts` (error map pt-BR) — **não** use `schema.parse` direto, ou a resposta vira inglês.

## Protocolo de Comunicação

O agente deve se comunicar **apenas em português (pt-BR)** dentro deste repositório, conforme as seguintes regras:

1. **Respostas em pt-BR** — todos os textos, explicações, mensagens e saídas devem estar em português brasileiro, a menos que esteja citando código, rotas, IDs ou erro `code` (ver regra 3).
2. **Código/identificadores em inglês** — nomes de rotas, códigos de erro, identificadores, commits e tipos de manutenção permanecem em inglês, conforme a política ADR-011.
3. **Catálogo de erros** — use sempre os códigos e mensagens do `ERROR_CODES.ts`; não traduza `code` nem crie strings de erro inline.
4. **Contexto técnico** — quando for necessário usar termos técnicos em inglês (ex: `rootDir`, `module`, `typecheck`, `lint`, `nestRuntime`), mantenha-os em inglês por serem conceitos de ecossistema.
5. **Tradução de conceitos de domínio** — regra de negócio, regras de domínio (RN01–RN40) e mensagens de erro para humanos devem estar em pt-BR.
6. **Exceções técnicas** — logs, comandos de shell e configurações técnicas podem misturar inglês quando for a nomenclatura oficial do sistema/ferramenta, mas a explicação humana deve ser em pt-BR.

Essas regras garantem que o agente seja compreendido por usuários brasileiros mantendo a consistência com o código e a arquitetura do projeto.

## Gotchas (hard‑won)

1. **No `passwordHash` in DTO** — exclusão explícita no mapeamento entidade→DTO (CONSTITUTION §4).
2. **`DomainError` vs `AppError`** — regra de negócio vs mapeamento HTTP (presentation). `toAppError` faz a ponte; Nest usa `AppExceptionFilter` sobre ele.
3. **JWT payload** — só `userId`; nunca email, hash ou token em log.
4. **SQLite** — WAL ligado e `busy_timeout` de 5 s (`databaseParams.ts`). Risco de write-lock no submit concorrente (TASK-054) já mitigado. Migrations rodam no boot, mas em produção pede `PRAGMA journal_mode` e `synchronize: false` (já é o default).
5. **`DELETE /me/progress`** (ResetProgress) existe só no Nest — a UI não chama. Não há mais pilha Express para sincronizar; registre o use case em `buildNestProviders`.
6. **UI web é MVC de apresentação (ADR-018)** — fluxo: `web/app/` (views) → `web/controllers/` → `web/services/` → REST. **Nenhuma RN no cliente**: RN14, RN22, RN13 dead-key e RN16/17 ficam no backend. Modelos em `web/models/` são DTOs, nunca entidades de domínio.
7. **Import relacional com `.js`** — `module: NodeNext` obriga a extensão `.js` em imports relativos; sem isso o build quebra.
8. **`max-params ≤ 4`** — controller construtores têm no máximo 4 parâmetros. Split por política de acesso (um controller por família de rota) resolve isso sem objeto de guards.

## Commits

- Husky `commit-msg` roda commitlint (Conventional Commits).
- Tipos permitidos: `feat fix refactor test docs chore perf build ci revert style`.
- Subject ≤ 72 chars, header ≤ 100, sem caps no início.
- `lint-staged` roda `prettier --write` + `eslint --fix` nos staged — e `prettier --write` também em `*.md`, que **reformata tabelas gigantes** de `PRD.md`/`BACKLOG.md`; revise o diff antes de commitá-las.
- Não há `.prettierrc` (defaults).

## Referências úteis

| Arquivo | Uso |
|---|---|
| `PRD.md` | Fonte da verdade: RN01–RN40, RNF01–RNF11, catálogo de erros |
| `SRD.md` | Container de requisitos: modelos de sistema (Mermaid), especificação de interface, assunções (ADR-015) |
| `ADR.md` | Decisões técnicas (ADR-001 a ADR-024) |
| `CONSTITUTION.md` | Princípios de engenharia (TDD, SDD, fronteiras, segurança) |
| `BACKLOG.md` | Tarefas executáveis com rastreabilidade a PRD/ADR |
| `AGENTS.md` | Este arquivo — notas operacionais para agentes |
| `UI-UX-SRD.md` | especificação de UI/UX da web |

### Pendências atuais

1. **Página Admin `/app/admin` (TASK-110)** — protected by role `admin` for managing pacing settings (RN33/RN34).
2. **Fluxo "Esqueci minha senha" (TASK-111)** — completo flow de recuperação de senha via `POST /auth/forgot-password` + `POST /auth/reset-password`.
3. **Documentação (TASK-112)** — atualizar `AGENTS.md`, `ADR.md`, `CONSTITUTION.md`, `README.md`, `UI-UX-SRD.md` com novas funcionalidades.

### Checklist de PR/merge

- [ ] `npm run lint && npm run typecheck && npm run test && npm run test:coverage` verde
- [ ] Ratchet de warnings não subiu (atual: 40/40 — teto nunca sobe sem justificativa)
- [ ] `git log --oneline -5` mostra commits convencionais
- [ ] Diff de `AGENTS.md` revisado (tabelas grandes reformatadas por prettier)