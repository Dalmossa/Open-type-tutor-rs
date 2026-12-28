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

## ADR-031 — Parse de f64 com arredondamento correto (`arbitrary_precision` + `ExactF64`)

- **Status:** aceita (2026-12-25, F5 — corrigiu divergência apanhada pelo harness A/B)
- **Contexto:** o harness A/B (F5.2) apanhou que o re-submit de uma sessão COMPLETED (RN14) devolvia um corpo **1 ulp acima** do submit fresco em `metrics.averageLatencyMs`: `745/6` serializa como `124.16666666666667` (17 dígitos) e o parser de `f64` default do `serde_json` **acumula dígitos** (não é corretamente arredondado) — o reload caía em `...69`. O `JSON.parse` do JS é exato, e o RN14 exige que o reload devolva o MESMO corpo do submit fresco (contrato: "re-submit idêntico"). O teste `fullFlow` havia **mascarado** a divergência: comparava `Value` re-parseado, e ambos os corpos caíam no mesmo `f64` lossy.
- **Decisão:** habilitar a feature **`arbitrary_precision`** do `serde_json` (unificada no workspace — um único build) para que `Value::Number` guarde o texto original e `as_f64()` converta com arredondamento correto (verificado contra `str::parse` em 14 casos: 17 dígitos, exponencial, 2^53+1, subnormal, MAX). Somar o newtype **`ExactF64`** (em `infrastructure::repositories`) que roteia os campos `f64` de rows JSON por `Value` + `as_f64()`, aplicado aos quatro campos fracionários de `typing_sessions.metrics` (`accuracy`, `grossWpm`, `netWpm`, `averageLatencyMs`).
- **Escopo do fix:** `typing_sessions.metrics` é o **único** site de `f64` parseado de texto JSON no repositório — os demais `f64` (`daily_metrics_aggregate.totalLatencyMs`, `key_performances.*`) são **colunas SQL**, onde o `rusqlite` converte o double do SQLite sem texto envolvido (exato por construção). Por isso o `ExactF64` é cirúrgico, não global.
- **Efeito colateral (desejado):** o parse de `Value` nos testes fica exato também — a máscara do `fullFlow` desaparece (a asserção RN14 volta a ser honesta).
- **Consequências:** a feature é unificada no workspace (todos os crates veem o mesmo `serde_json`); a **serialização não muda** (`f64` continua via `parity_f64`/`serialize_f64` — o wire não é tocado); o parse de campos `f64` tipados **fora** do `ExactF64` permanece o parser default (só o metrics precisa de exatiedade — documentado no newtype). Performance: `arbitrary_precision` afeta o parse de números em `Value`/deserialização; o caminho quente do submit desserializa structs tipadas (inteiros) direto — medido no RNF06: p95 18,5ms (vs 67,0ms da referência na mesma máquina), **sem regressão**.
- **Alternativas rejeitadas:** (a) extração manual do token numérico do JSON (scanner de texto à mão — mais código autoral, mais risco); (b) mudar o formato de armazenamento dos `f64` (violaria a paridade de schema do ADR-027 e a importação D1 — o banco da referência tem números em formato JS); (c) `spawn_blocking` (não relacionado — o problema é parse, não concorrência).

## ADR-032 — Data do "Cartão de Progresso": UTC no port vs fuso do servidor na referência (D4)

- **Status:** aceita como default de trabalho (2026-12-25, F5 — resolve o D4 de `DECISIONS-PENDENTES.md`; o usuário pode sobrepor)
- **Contexto:** a referência formata a data do cartão em `ProgressCard.toProgressCardString()` com `date.toLocaleDateString('pt-BR')` — isto usa o **fuso do servidor** (não determinístico entre deploys). O port (`to_progress_card_string`, em `domain::entities::ProgressCard`) formata em **UTC** (`DD/MM/YYYY`), estável e testável. O D4 registrou a questão e ofereceu o fuso do usuário como alternativa de uma linha.
- **Decisão:** **manter UTC.** Fundamento:
  1. **Determinismo/testabilidade** — o fuso do servidor varia entre deploys (era justamente o motivo do D4 sair dele); os 3 testes de `to_progress_card_string` dependem de output estável.
  2. **O campo NÃO está no wire** — `to_progress_card_string`/`toProgressCardString` é um helper de domínio; não integra nenhum DTO de resposta (verificado: usado só no `domain` + os próprios testes; a aplicação/servidor não o chamam; o harness A/B não o compara). O `ProgressCardDTO` serve a data crua (ISO), igual à referência. **Zero impacto na paridade de API.**
  3. **O formato é preservado** — `DD/MM/YYYY` (estilo pt-BR) idêntico; o que difere é apenas a referência de fuso.
- **Desvio documentado (conforme o constraint F5):** referência = fuso do **servidor**; port = **UTC**. Efeito colateral: cartões criados perto da meia-noite no fuso do usuário podem mostrar o dia UTC adjacente no texto colável (o DTO mantém o ISO completo — a informação não se perde).
- **Alternativas (mudança de uma linha, se o usuário preferir):** (a) fuso do servidor via `chrono::Local` (paridade exata com a referência, mas importa o não-determinismo e torna os testes dependentes de TZ); (b) fuso do **usuário** via `UserProfile.timezone`/`Timezone` já carregado (sugestão do D4 — melhor que a referência, mas diverge mais dela). Nenhuma das duas foi adotada sem decisão do usuário.
- **Consequências:** a paridade de API é intacta (campo fora do wire); o desvio de fuso fica registrado e reversível; o D4 permanece aberto **apenas** para a escolha de fuso (servidor vs usuário vs UTC), não para a paridade de contrato.

## ADR-033: rate limit na recuperação de senha
- Status: proposta
- Decisão: 5 (forgot) e 10 (reset) requisições por 15 min; resposta 429.
- Desvio: a referência não limita essas rotas (ADR-028).
- Pendência: validar a chave do limite atrás do proxy do Next.js.
- Estratégia de IP: web (Open-type-tutor-py/web) deve enviar header `X-Forwarded-For` contendo o IP do cliente como último valor recebido do proxy reverso. O backend resolve usando `resolve_ip()`: se `TRUSTED_PROXY_IP` bate com o IP da conexão, usa o último IP da string `X-Forwarded-For` (último da cadeia de proxies = cliente real); se não bate, usa IP direto da conexão. Isso isola limites por cliente verdadeiro quando há proxy, e permite que múltiplos clientes atrás do mesmo proxy tenham buckets separados.

## ADR-034 — Revogação persistida de refresh tokens e `JWT_SECRET` obrigatório (correção de R-01/R-02)

- **Status:** aceita (2026-12-27, correção dos riscos críticos do `AUDIT_REPORT.md`)
- **Contexto:** o port herdou da referência um `HashSet` de `jti` revogados em memória (`RevocationState`) e o fallback público `FALLBACK_DEV_SECRET` quando `JWT_SECRET` não está definido. Consequências confirmadas no audit: (R-01, **CRITICAL**) um restart do processo ressuscita todos os refresh tokens revogados por rotação ou reset de senha; (R-02, **CRITICAL**) um deploy sem `JWT_SECRET` assina tokens com string pública conhecida. Além disso, `ConfirmPasswordReset` (fluxo "esqueci a senha") não revogava refresh tokens, ao contrário de `AdminResetUserPassword`.
- **Decisão:**
  1. **Fonte da verdade no SQLite:** nova migração `0002_refresh_tokens.sql` cria `refresh_tokens (id, userId, jti, expiresAt, revoked, createdAt)` com `UNIQUE (userId, jti)` e índices em `userId`/`revoked`. `0001_schema.sql` **permanece idêntico** ao dump da referência (ADR-027 intacto): o banco vivo importa sem transformação e `migrate()` aplica `0001` + `0002` de forma idempotente. O teste `schema_pareia_com_o_banco_da_referencia_quando_disponivel` passa a tolerar **exatamente** os 3 objetos extras de `0002`, sem alterar nenhum objeto da referência.
  2. **Domínio + porta (ADR-026):** entidade `RefreshToken` (`create`/`rehydrate`/`revoke`, sem revalidar expiração no `rehydrate` — o JWT decide `REFRESH_TOKEN_EXPIRED` vs `INVALID_REFRESH_TOKEN`, ordem idêntica à referência) e trait `RefreshTokenRepository` (`save`, `find_by_jti`, `revoke`, `revoke_all_for_user`), implementada por `SqliteRefreshTokenRepository`. `TokenService` passou a retornar `Result` nas revogações: falha de persistência **fecha o acesso** (fail-closed), nunca revogação silenciosa.
  3. **`JwtTokenService`:** recebe `Arc<dyn RefreshTokenRepository>` (composition root único, `main.rs`; injetado em testes via `new`/`from_env`). `sign_refresh_token` persiste o `jti` **antes** de devolver o token; `verify_refresh_token` consulta `revoked`/`expiresAt`/`userId` no banco (falha de leitura ⇒ `Invalid`); `revoke_refresh_token` e `revoke_all_refresh_tokens_for_user` gravam `revoked = 1`. `ConfirmPasswordReset` recebe `Arc<dyn TokenService>` e revoga todas as sessões do usuário — paridade com `AdminResetUserPassword`, sem dependência de `infrastructure` em `application`.
  4. **`JWT_SECRET` (RNF08):** `MIN_JWT_SECRET_BYTES = 32` (HS256 = 256 bits), `FALLBACK_DEV_SECRET` com 32 bytes aceito **apenas** com `NODE_ENV=development`. Fora de development, `jwt_secret()`/`JwtTokenService::from_env` exigem `JWT_SECRET` definido, ≥ 32 bytes e ≠ fallback; `EnvConfig::from_env` replica a validação em `NODE_ENV=production`. Mensagens de erro nunca ecoam o valor do segredo; nenhum token ou segredo é logado.
- **Consequências:**
  - **Contrato REST intacto (ADR-028):** nenhuma rota, payload, status ou código de erro mudou; refresh revogado/ausente ⇒ `401 INVALID_REFRESH_TOKEN`, expirado ⇒ `401 REFRESH_TOKEN_EXPIRED` (PRD §28.5).
  - **Segurança:** restart não revive tokens revogados; troca de senha por admin **e** por "esqueci a senha" expulsa sessões antigas; deploy sem segredo forte falha no boot em vez de assinar com fallback público.
  - **Compatibilidade (D1):** tokens emitidos **antes** da migração `0002` não têm registro e são recusados (fail-closed) no `/auth/refresh`; access tokens continuam válidos até expirar (15 min), e novo login emite refresh já persistido. Comportamento intencional e documentado.
  - **Testes:** entidade (4), repositório SQLite com reabertura de arquivo (6), `JwtTokenService` com restart/segredo (16+), `ConfirmPasswordReset` (1), config (1), E2E HTTP `login → forgot/reset → /auth/refresh 401 INVALID_REFRESH_TOKEN` + checagem da coluna `revoked` + rotação + restart do app sobre arquivo SQLite (2), paridade de schema (`OPENTYPE_REF_DB`).
  - **Fora de escopo (registrado, não corrigido):** R-05 — rate limiter permanece em memória (reinicia com o processo, igual à referência, ADR-033).

## ADR-WEB-001: manter o frontend em Next.js
- Status: aceita
- Contexto: a API foi reescrita em Rust; a web consome o mesmo contrato REST.
- Decisão: manter Next.js. Não reescrever a interface agora.
- Motivos: a interface já existe; reescrever custa tempo e traz risco em
  teclado, acentos, gráficos e acessibilidade.
- Custo aceito: tipos duplicados entre Rust e TypeScript.
- Revisar se: compartilhar os motores de métricas no navegador virar
  requisito, ou se aprender frontend em Rust virar objetivo do projeto.
