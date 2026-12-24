# ADR-RS — decisões arquiteturais do rewrite em Rust

Numeração continuada: `docs/ADR.md` contém ADR-001…ADR-024 da implementação de referência (NestJS/TypeScript, imutáveis — ver README da referência). Este arquivo continua a numeração a partir de **ADR-025** com as decisões do rewrite em Rust. Quando uma decisão Rust superar outra, cria-se nova entrada aqui; nada é reescrito.

---

## ADR-025 — Stack do rewrite em Rust

- **Status:** aceita (2026-12-24)
- **Contexto:** reescrever o backend do OpenType Tutor em Rust mantendo contrato REST idêntico, mesmo schema SQLite e compatibilidade de credenciais (hashes bcrypt e JWT existentes devem continuar válidos). A política do projeto (herdada da referência) exige versão exata verificada e doc oficial daquela versão consultada antes do uso de cada crate.
- **Decisão — stack propuesta (versões verificadas em 2026-12-24 via `cargo search`/crates.io):**

  | Papel | Crate | Versão | Observação |
  | --- | --- | --- | --- |
  | HTTP | `axum` | 0.8.9 | mesma major do `slimcode` (experiência local) |
  | Runtime | `tokio` | 1.55.0 | subset de features por crate |
  | SQLite | `rusqlite` | 0.44.0 | modelo síncrono = paridade com `better-sqlite3` da referência; feature `bundled` |
  | Senhas | `bcrypt` | 0.19.3 | 12 rounds; hashes `$2b$` compatíveis com `bcryptjs` da referência |
  | JWT | `jsonwebtoken` | 12.0.0 | HS256, access 15m / refresh 30d rotativo — **API da v12 a confirmar na doc oficial antes do primeiro uso** |
  | Erros | `thiserror` | 2.0.24 | única dependência permitida em `domain` (derive, zero runtime) |
  | Logs | `tracing` + `tracing-subscriber` | 0.1.45 / 0.3.24 | paridade estruturada com `pino` |
  | Tempo/fuso | `chrono` + `chrono-tz` | 0.4.46 / 0.10.4 | agregação diária no fuso local do usuário (RN34–RN37) |
  | CORS | `tower-http` | 0.7.1 (candidata) | **compatibilidade com axum 0.8.9 a confirmar na doc oficial** |

- **Regra de entrada:** nenhum crate acima entra em `Cargo.toml` antes do épico em que será usado; cada entrada exige a versão exata no `Cargo.lock` e a doc oficial daquela versão consultada (anotar aqui ou no commit). Versões são candidatas até essa consulta.
- **Consequências:** binário único, RSS baixo (alvo herdado: `< 30 MB`), paridade de contrato viável; `rusqlite` síncrono exige decisão em F3 sobre `spawn_blocking` vs. chamada direta nos handlers (a referência era síncrona — paridade favorece simplicidade).

## ADR-026 — Estrutura do workspace e boundaries por crate

- **Status:** aceita (2026-12-24)
- **Contexto:** a referência impõe a regra de dependência (`presentation → application → domain ← infrastructure`) com `eslint-plugin-boundaries`; violação quebra o build. Em Rust, o equivalente mais forte é **boundary por crate**: o compilador/cargo recusam dependências entre crates não declaradas.
- **Decisão:** workspace com 4 crates:
  - `crates/domain` — entidades, value objects, engines (`MetricsEngine`, `AdaptiveLessonEngine`, `ProgressionEngine`, `PedagogicalProgressionEngine`, `LessonPerformanceEngine`, `MasteryProximityIndex`), traits de repositório, erros, config. **Zero dependências de runtime** (exceção: `thiserror`).
  - `crates/application` — use cases + DTOs + ports (hasher, token service, rate limiter). Depende só de `domain`.
  - `crates/infrastructure` — SQLite + migrações + seeds, auth (bcrypt/JWT), rate limit, logger. Depende dos contratos de `domain`/`application`.
  - `crates/server` — axum (rotas, validators, guards, error mapping) + **composition root único no binário** (equivalente Rust do ADR-024). Depende de todos.
- **Consequências:** violação de boundary não compila — gate de arquitetura grátis; testes do domínio rodam sem banco nem rede (paridade com os ~664 testes da referência, nomeados `RNxx - descrição`).

## ADR-027 — SQLite: mesmo schema, migrações e seeds reproduzidos

- **Status:** aceita (2026-12-24)
- **Contexto:** a referência tem 17 migrações TypeORM (schema + seeds do currículo pedagógico + corpus de 500 frases normalizadas ASCII) e um banco vivo em `data/opentype.sqlite` na pasta de referência.
- **Decisão:** reproduzir o schema final como migrações SQL versionadas aplicadas pelo `rusqlite` no boot (ou em comando `migrate` dedicado — decidir em F3); seeds do currículo e do corpus entrarem como dados versionados. O schema deve ser **idêntico ao da referência** (mesmas tabelas/colunas), permitindo anexar/importar o `opentype.sqlite` existente sem transformação — dados de usuário preservados.
- **Consequências:** paridade de dados testável (mesmo fixture no banco TS e no Rust); qualquer desvio de schema é bug de port, não decisão de redesign.

## ADR-028 — Paridade de contrato e estratégia de benchmark

- **Status:** aceita (2026-12-24)
- **Contexto:** a web Next.js existente deve continuar funcionando contra a API Rust; os NFRs (RNF06 submit `p95 ≤ 150ms` com 1500 eventos; RNF11 dashboard `p95 ≤ 500ms` com 1 ano de dados) foram medidos na referência com autocannon (`docs/BENCH_ENV.md`).
- **Decisão:**
  1. **Contrato idêntico:** mesmas rotas, payloads, códigos de erro e formato `{ "error": { "code", "message" } }` (RNF02); catálogo de erros do `docs/PRD.md` §28.5 é a fonte única; mensagens em pt-BR (ADR-011).
  2. **Credenciais compatíveis:** hashes bcrypt existentes e access/refresh tokens HS256 continuam válidos após o swap (mesmo segredo via `JWT_SECRET`).
  3. **Parity test:** harness que dispara as mesmas requisições contra a API de referência (build `dist/` da pasta de referência) e contra a API Rust, comparando respostas JSON (F5).
  4. **Benchmark comparável:** autocannon (ferramenta HTTP agnóstica de stack) apontado para a API Rust, mesma metodologia do `docs/BENCH_ENV.md` (F5).
- **Consequências:** qualquer divergência de contrato é detectada por teste, não por inspeção; a web não muda no rewrite.

## ADR-029 — Dependências do domínio e convenções de port (refina ADR-026)

- **Status:** aceita (2026-12-24, noite de port F1)
- **Contexto:** o domínio da referência consome built-ins do runtime Node (`Date`, `Intl`, `crypto.randomUUID`, regex nativo, `Math`). Rust não tem equivalentes built-in; portar com "zero dependências" forçaria reimplementar infra de data/UUID/regex no domínio — mais risco de divergência do que a própria dependência.
- **Decisão — o crate `domain` pode usar apenas crates de computação pura (zero I/O, zero rede, zero banco, zero runtime assíncrono):**
  - `thiserror` 2.0.24 — derives de erro;
  - `uuid` 1.30.0 (feature `v4`) — geração/validação de `SessionId` (equivalente a `crypto.randomUUID`);
  - `chrono` 0.4.46 + `chrono-tz` 0.10.4 — datas e validação/conversão de fusos IANA (equivalente a `Date`/`Intl`);
  - `serde` 1.0.230 (feature `derive`, **apenas `Serialize`**) — DTOs de resposta; parsing de wire (Deserialize) permanece no crate `server`;
  - `regex` 1.13.2 — validação de `Email` e `SessionId` com as **mesmas expressões** da referência (paridade exata de semântica; reimplementação manual rejeitada por risco de divergência sutil).
  Versões verificadas em 2026-12-24 via `cargo search` (crates.io); doc oficial de cada versão a consultar no commit de entrada (regra ADR-025).
- **Convenções de port (herdadas do próprio código da referência):**
  1. **Relógio injetado** nos métodos que na referência leem `new Date()`/`Date.now()` internamente (`TypingSession`, `KeyPerformance`, `Progress`, `ProgressCard`, `recencyScore`). Chamadores de produção passam `Utc::now()`; testes passam clock fixo. Mesma convenção que a referência já usa em `PracticePacingState` e `PasswordResetToken` ("Relógio sempre injetado nos métodos — testável sem espera real"). Comportamento observável idêntico.
  2. **`Math.round` JS** ≠ `f64::round` Rust para negativos (JS arredonda para +∞: `round(-2.5) = -2`). Helper `js_round(x) = (x + 0.5).floor()` no domínio; todos os usos da referência são em valores não-negativos (WPM, latência).
  3. **`toISOString` JS** = `YYYY-MM-DDTHH:mm:ss.sssZ` (sempre milissegundos + `Z`). Serializer dedicado nos DTOs (`to_rfc3339_opts(SecondsFormat::Millis, true)`), nunca o Serialize default do chrono.
  4. **Ordem de soma de ponto flutuante** preservada nos pools do `AdaptiveLessonEngine` (WEAK, CONSOLIDATING, LEARNING, MASTERED, UNKNOWN — a ordem de inserção do `Map` da referência, com comentário explícito no código: "mesma sequência de ponto flutuante").
  5. **Ordem de iteração**: `keysPracticed` (array — ordem semântica) vira `Vec<String>` com ordem de inserção (JS `Set` preserva inserção; `HashSet` não); `keyCountsByKey` (objeto JSON — ordem não semântica) vira `BTreeMap<String, i64>` (determinístico); o harness de paridade (F5) compara JSON **parseado**, não string bruta.
  6. **Tipos numéricos**: contagens/durações/WPM arredondado = inteiros (`i64`); taxas/scores/latências médias fracionárias = `f64`. Motivo: paridade de serialização JSON (JS nunca emite `42.0`; Rust em `f64` inteiro emitiria).
  7. **Port de repositório síncrono**: as interfaces viram traits síncronas (`Result<..., RepoError>`). A referência é `async` só por convenção TS — `better-sqlite3` é síncrono; nenhum ganho real de async se perdido.
  8. **Erros**: `DomainError` (enum com os 14 códigos do catálogo + mensagem portada) e `ValidationError` (invariante de entidade — na referência é `Error` cru, mapeado para 500 INTERNAL por `toAppError.ts`; **não** confundir com `VALIDATION_ERROR` 422, que é espaço do Zod na borda).
- **Consequências:** boundary segue valendo (domínio continua sem I/O); a lista de exceções é fechada — crate fora dela no domínio exige ADR nova.

## ADR-030 — Concorrência do rusqlite: chamadas síncronas sobre conexão compartilhada

- **Status:** aceita (2026-12-24, F3 — pré-requisito do F4)
- **Contexto:** o F4 liga handlers async (axum/tokio); o `rusqlite` é síncrono. Opções: (a) chamadas síncronas diretas nos handlers; (b) `spawn_blocking` por operação; (c) pool de conexões/thread dedicado. A referência (`better-sqlite3`) é integralmente síncrona e cumpre RNF06/RNF11.
- **Decisão:** **chamadas síncronas**. Uma única `Connection` (WAL) compartilhada via `Arc<Mutex<Connection>>`; repositórios trancam por operação e recuperam envenenamento (`into_inner`) — cada statement SQLite é atômico por si, e um panic em uma operação não pode derrubar o processo. Fundamento: operações locais são de microssegundos a milissegundos; a referência prova que o modelo síncrono cumpre os NFRs; `spawn_blocking` adiciona overhead e complexidade por chamada sem ganho medido.
- **Gatilho de revisão:** se os benchmarks do F5 (RNF06 submit `p95 ≤ 150ms` com 1500 eventos; RNF11 dashboard `p95 ≤ 500ms`) mostrarem regressão contra a referência sob concorrência, migrar os handlers para `tokio::task::spawn_blocking` — os repositórios já são síncronos, a migração é mecânica (sem mudança de API).
- **Consequências:** handlers bloqueiam o worker tokio durante chamadas ao banco (aceitável na escala local do produto); gravador único (WAL: leitores concorrentes + 1 gravador), com o `Mutex` serializando o acesso na aplicação.
