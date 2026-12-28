//! Teste e2e `fullFlow` — port de `src/e2e/fullFlow.test.ts` da referência (F5.1).
//!
//! Fluxo completo HTTP→Router→Use Case→Domínio→Repositório→SQLite sobre o
//! **app de produção** (`server::create_app` + `server::composition::build_state`,
//! a lição do ADR-024: e2e sobre app de montagem paralela testava app que não
//! sobe). O mapeamento dos `describe` da referência:
//!
//! | `fullFlow.test.ts` (vitest)                  | aqui (rust)                                  |
//! |----------------------------------------------|----------------------------------------------|
//! | describe "Fase 7 — fluxo completo" (4 `it` com estado compartilhado) | um `#[tokio::test]` sequencial (estado compartilhado entre as seções — em Rust, testes paralelos não compartilham `let` do describe) |
//! | describe "rate limit montado no app de runtime" (app isolado por `it`) | um `#[tokio::test]` por cenário, cada um com ctx próprio (limitador por app, como na referência) |
//! | describe "paridade TOKENS ↔ buildNestProviders" | `nenhuma_rota_morta_*` — ver a nota no teste: em Rust o grafo é único (`build_state`), então o invariante portável é "nenhuma rota 404" |
//! | describe "as 6 rotas recuperadas"            | `admin_settings_e_lesson_pacing_no_app_de_runtime` (seqüência única, estado compartilhado como na referência) |
//!
//! Diferença de fixture deliberada: o `createTestDataSource` da referência roda
//! **só migrações** (a 013 semeia `admin_settings`; as 107 lições do banco vivo
//! não existem no banco de teste) e salva UMA lição fixture — por isso
//! `lessonList[0]` é a fixture. Este ctx espelha: `migrate` sem `seed` + a
//! mesma lição fixture (`1f0a1f2b-…`). O caminho com as 107 lições seeded fica
//! coberto pela suíte de contrato (`contract.rs`) e pelo harness A/B.

use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use application::ports::{TokenService, TransactionalTokenService};
use domain::entities::{Lesson, LessonDifficulty, LessonProps, LessonType};
use domain::repositories::LessonRepository;
use domain::value_objects::{Layout, SessionId};
use infrastructure::auth::JwtTokenService;
use infrastructure::ngrams::InMemoryNGramRepository;
use infrastructure::repositories::lesson::SqliteLessonRepository;
use infrastructure::repositories::new_shared_connection;
use infrastructure::repositories::refresh_token::SqliteRefreshTokenRepository;
use server::composition::build_state;
use server::create_app;

const TEST_SECRET: &str = "test-secret-opentype-tutor-32bytes!!";
/// Mesma lição fixture do `fullFlow.test.ts` da referência.
const LESSON_ID: &str = "1f0a1f2b-cbd0-4c8a-9f45-3d3b1c2f4e5a";
const KEYS: [&str; 6] = ["a", "s", "d", "f", "g", "h"];

/// Fixture de keystrokes idêntica à da referência — 7 eventos (6 caracteres +
/// 1 correção); métricas esperadas: typed 6, correct 5, incorrect 1,
/// correctedErrors 1, finalUncorrected 0, accuracy 5/6.
fn keystroke_fixture() -> Value {
    json!([
        { "expectedKey": "a", "physicalKey": "KeyA", "logicalKey": "a", "eventType": "CORRECT", "timestampMs": 100, "latencyMs": 120 },
        { "expectedKey": "s", "physicalKey": "KeyS", "logicalKey": "s", "eventType": "CORRECT", "timestampMs": 250, "latencyMs": 110 },
        { "expectedKey": "d", "typedKey": "f", "physicalKey": "KeyD", "logicalKey": "d", "eventType": "INCORRECT", "timestampMs": 400, "latencyMs": 140 },
        { "expectedKey": "d", "physicalKey": "KeyD", "logicalKey": "d", "eventType": "CORRECTION", "timestampMs": 550 },
        { "expectedKey": "f", "physicalKey": "KeyF", "logicalKey": "f", "eventType": "CORRECT", "timestampMs": 700, "latencyMs": 130 },
        { "expectedKey": "g", "physicalKey": "KeyG", "logicalKey": "g", "eventType": "CORRECT", "timestampMs": 850, "latencyMs": 120 },
        { "expectedKey": "h", "physicalKey": "KeyH", "logicalKey": "h", "eventType": "CORRECT", "timestampMs": 1000, "latencyMs": 125 },
    ])
}

/// Repositório de n-gramas compartilhado entre os testes do processo (corpo
/// estático, imutável após construído — só `GetReinforcementLesson` consulta).
fn shared_n_gram_repository() -> Arc<InMemoryNGramRepository> {
    static REPO: OnceLock<Arc<InMemoryNGramRepository>> = OnceLock::new();
    REPO.get_or_init(|| Arc::new(InMemoryNGramRepository::new()))
        .clone()
}

/// Contexto de teste — banco em memória + app de produção + acesso SQL bruto
/// (a promoção a admin do describe "6 rotas recuperadas" usa
/// `UPDATE users SET role='admin'`, como `adminDataSource.query(...)` da
/// referência — o papel viaja no JWT, então a promoção vem ANTES do login).
struct Ctx {
    app: Router,
    conn: infrastructure::repositories::SharedConnection,
    #[allow(dead_code)]
    token_service: Arc<JwtTokenService>,
}

impl Ctx {
    /// Banco só com migrações + a lição fixture — espelho do
    /// `createTestDataSource` + `lessonRepository.save(...)` da referência.
    fn new_with_fixture() -> Self {
        let ctx = Self::new(false);
        let lesson = Lesson::create(LessonProps {
            id: Some(SessionId::parse(LESSON_ID).expect("uuid fixture")),
            level: 1,
            title: "Introdução à linha inicial".to_string(),
            content: "asdf jkl;".to_string(),
            target_keys: KEYS.iter().map(|key| key.to_string()).collect(),
            difficulty: LessonDifficulty::Guided,
            r#type: LessonType::Introduction,
            layout: Layout::create("ABNT2").expect("layout"),
            pedagogical_phase: None,
            lesson_in_phase: None,
        })
        .expect("lição fixture válida");
        SqliteLessonRepository::new(ctx.conn.clone())
            .save(&lesson)
            .expect("salvar lição fixture");
        ctx
    }

    /// Banco com migrações + seeds (107 lições + admin_settings) — para o
    /// describe de admin settings, onde a asserção é sobre a linha do SQLite.
    fn new_seeded() -> Self {
        Self::new(true)
    }

    fn new(seeded: bool) -> Self {
        let conn = rusqlite::Connection::open_in_memory().expect("banco em memória");
        infrastructure::database::migrate(&conn).expect("schema");
        if seeded {
            infrastructure::database::seed(&conn).expect("seeds");
        }
        let shared = new_shared_connection(conn);
        let refresh_repo = Arc::new(SqliteRefreshTokenRepository::new(shared.clone()));
        let token_service =
            Arc::new(JwtTokenService::new(TEST_SECRET, refresh_repo).expect("segredo de teste"));
        let token_service_as_dyn: Arc<dyn TokenService> = token_service.clone();
        let transactional_token_service_as_dyn: Arc<dyn TransactionalTokenService> =
            token_service.clone();
        let state = build_state(
            shared.clone(),
            token_service_as_dyn,
            transactional_token_service_as_dyn,
            true,
            shared_n_gram_repository(),
        );
        Self {
            app: create_app(state, &[]),
            conn: shared,
            token_service,
        }
    }

    /// `UPDATE users SET role='admin' WHERE email=?` — equivalente do
    /// `adminDataSource.query(...)` da referência.
    fn promote_admin(&self, email: &str) {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.execute(
            "UPDATE users SET role = 'admin' WHERE email = ?1",
            rusqlite::params![email],
        )
        .expect("promover admin");
    }

    async fn send(&self, request: axum::extract::Request<Body>) -> Resp {
        let response = self.app.clone().oneshot(request).await.expect("oneshot");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Resp {
            status,
            body,
            headers,
        }
    }

    fn request(
        &self,
        method: Method,
        uri: &str,
        bearer: Option<&str>,
        body: Option<Value>,
    ) -> axum::extract::Request<Body> {
        let mut builder = axum::extract::Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(bearer) = bearer {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
        }
        let body = match body {
            Some(value) => Body::from(serde_json::to_vec(&value).expect("json")),
            None => Body::empty(),
        };
        builder.body(body).expect("request")
    }

    async fn get(&self, uri: &str, bearer: Option<&str>) -> Resp {
        let request = self.request(Method::GET, uri, bearer, None);
        self.send(request).await
    }

    async fn post(&self, uri: &str, bearer: Option<&str>, body: Value) -> Resp {
        let request = self.request(Method::POST, uri, bearer, Some(body));
        self.send(request).await
    }

    async fn patch(&self, uri: &str, bearer: Option<&str>, body: Value) -> Resp {
        let request = self.request(Method::PATCH, uri, bearer, Some(body));
        self.send(request).await
    }

    async fn register(&self, name: &str, email: &str, password: &str) -> Resp {
        self.post(
            "/auth/register",
            None,
            json!({ "name": name, "email": email, "password": password }),
        )
        .await
    }

    async fn login(&self, email: &str, password: &str) -> Resp {
        self.post(
            "/auth/login",
            None,
            json!({ "email": email, "password": password }),
        )
        .await
    }
}

struct Resp {
    status: StatusCode,
    body: Value,
    headers: HeaderMap,
}

impl Resp {
    fn error_code(&self) -> &str {
        self.body["error"]["code"].as_str().unwrap_or("")
    }
}

// ---------------------------------------------------------------------------
// describe "Fase 7 — fluxo completo HTTP→Controller→Use Case→Domain→Repository→Database"
//
// Os quatro `it` da referência compartilham estado (`accessToken`,
// `refreshToken`, `sessionId`, `firstSubmitBody`) e rodam em sequência — em
// Rust uma sequência de `it` com estado vira um teste sequencial com seções.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn full_flow_registro_login_licoes_sessao_submit_progresso_reforco() {
    let ctx = Ctx::new_with_fixture();

    // --- Seção 1: registro → login → perfil → lições → sessão → digitação →
    // --- submit → progresso → reforço (o `it` principal da referência).

    let registration = ctx
        .register("Ana", "ana.fase7@email.com", "senha-segura-123")
        .await;
    assert_eq!(
        registration.status,
        StatusCode::CREATED,
        "registro: {}",
        registration.body
    );
    assert!(registration.body.get("userId").is_some(), "userId presente");

    let login = ctx.login("ana.fase7@email.com", "senha-segura-123").await;
    assert_eq!(login.status, StatusCode::OK, "login: {}", login.body);
    let access_token = login.body["accessToken"]
        .as_str()
        .expect("accessToken")
        .to_string();
    let refresh_token = login.body["refreshToken"]
        .as_str()
        .expect("refreshToken")
        .to_string();
    assert!(!access_token.is_empty());
    assert!(!refresh_token.is_empty());

    let profile = ctx.get("/users/me", Some(&access_token)).await;
    assert_eq!(profile.status, StatusCode::OK);
    assert_eq!(profile.body["name"], "Ana");
    assert_eq!(profile.body["email"], "ana.fase7@email.com");
    // RN16: o hash de senha nunca vaza — nem como campo, nem em string.
    assert!(profile.body.get("passwordHash").is_none());
    assert!(!profile.body.to_string().contains("passwordHash"));

    let lessons = ctx.get("/lessons?level=1", Some(&access_token)).await;
    assert_eq!(lessons.status, StatusCode::OK);
    let lesson_list = lessons.body.as_array().expect("lista de lições");
    assert!(!lesson_list.is_empty());
    // Banco de teste só com a fixture (espelho da referência): a primeira é ela.
    assert_eq!(lesson_list[0]["id"], LESSON_ID);
    assert_eq!(lesson_list[0]["layout"], "ABNT2");

    let start = ctx
        .post(
            "/sessions",
            Some(&access_token),
            json!({ "lessonId": LESSON_ID }),
        )
        .await;
    assert_eq!(start.status, StatusCode::CREATED, "start: {}", start.body);
    assert_eq!(start.body["state"], "RUNNING");
    let session_id = start.body["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_string();

    // A referência dorme 3100ms entre start e submit (activeDurationMs ≥ 3000
    // para WPM significativo). O port não tem clock injetado na borda — o
    // sleep mantém a paridade de condição de corrida.
    tokio::time::sleep(std::time::Duration::from_millis(3100)).await;

    let submit = ctx
        .post(
            &format!("/sessions/{session_id}/submit"),
            Some(&access_token),
            json!({ "keystrokes": keystroke_fixture() }),
        )
        .await;
    assert_eq!(submit.status, StatusCode::OK, "submit: {}", submit.body);
    assert_eq!(submit.body["sessionId"], session_id);
    assert_eq!(submit.body["state"], "COMPLETED");
    let metrics = &submit.body["metrics"];
    assert_eq!(metrics["charactersTyped"], 6);
    assert_eq!(metrics["correctCharacters"], 5);
    assert_eq!(metrics["incorrectCharacters"], 1);
    assert_eq!(metrics["correctedErrors"], 1);
    assert_eq!(metrics["finalUncorrectedErrors"], 0);
    // accuracy = 5/6 (tolerância de ponto flutuante, como toBeCloseTo).
    let accuracy = metrics["accuracy"].as_f64().expect("accuracy");
    assert!(
        (accuracy - 5.0 / 6.0).abs() < 1e-9,
        "accuracy {accuracy} ≠ 5/6"
    );
    assert!(metrics["activeDurationMs"].as_i64().expect("duração") >= 3000);
    assert!(metrics["grossWpm"].as_f64().expect("wpm") >= 0.0);
    let first_submit_body = submit.body.clone();

    // RN14: re-submit da sessão completada devolve o MESMO corpo (idempotente).
    let resubmit = ctx
        .post(
            &format!("/sessions/{session_id}/submit"),
            Some(&access_token),
            json!({ "keystrokes": keystroke_fixture() }),
        )
        .await;
    assert_eq!(resubmit.status, StatusCode::OK);
    assert_eq!(resubmit.body, first_submit_body, "RN14: corpo idêntico");

    let progress = ctx.get("/me/progress", Some(&access_token)).await;
    assert_eq!(progress.status, StatusCode::OK);
    assert_eq!(progress.body["currentLevel"], 1);
    assert_eq!(progress.body["completedLessons"], 1);

    let reinforcement = ctx
        .get("/me/reinforcement-lesson", Some(&access_token))
        .await;
    assert_eq!(
        reinforcement.status,
        StatusCode::OK,
        "reforço: {}",
        reinforcement.body
    );
    assert_eq!(reinforcement.body["type"], "REINFORCEMENT");
    assert_eq!(reinforcement.body["difficulty"], "REINFORCEMENT");
    assert_eq!(reinforcement.body["level"], 1);
    assert_eq!(reinforcement.body["layout"], "ABNT2");
    assert!(
        reinforcement.body["targetKeys"]
            .as_array()
            .is_some_and(|keys| !keys.is_empty()),
        "targetKeys não vazio"
    );

    // --- Seção 2: RNF08 — refresh rotaciona e o access novo autentica.

    let refresh = ctx
        .post(
            "/auth/refresh",
            None,
            json!({ "refreshToken": refresh_token }),
        )
        .await;
    assert_eq!(refresh.status, StatusCode::OK, "refresh: {}", refresh.body);
    let fresh_access = refresh.body["accessToken"]
        .as_str()
        .expect("accessToken novo")
        .to_string();
    assert!(!fresh_access.is_empty());

    let me = ctx.get("/users/me", Some(&fresh_access)).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["email"], "ana.fase7@email.com");

    // --- Seção 3: RN16 — rota autenticada sem token → 401 (guard real).

    let no_token = ctx.get("/users/me", None).await;
    assert_eq!(no_token.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_token.error_code(), "UNAUTHORIZED");

    // --- Seção 4: RN17 — sessão alheia não pode ser submetida (dois usuários).

    let second = ctx
        .register("Bruno", "bruno.fase7@email.com", "outra-senha-456")
        .await;
    assert_eq!(second.status, StatusCode::CREATED);
    let second_login = ctx.login("bruno.fase7@email.com", "outra-senha-456").await;
    assert_eq!(second_login.status, StatusCode::OK);
    let second_token = second_login.body["accessToken"]
        .as_str()
        .expect("token Bruno")
        .to_string();

    let submit_alien = ctx
        .post(
            &format!("/sessions/{session_id}/submit"),
            Some(&second_token),
            json!({ "keystrokes": keystroke_fixture() }),
        )
        .await;
    assert_eq!(submit_alien.status, StatusCode::FORBIDDEN);
    assert_eq!(submit_alien.error_code(), "SESSION_NOT_OWNED");
}

// ---------------------------------------------------------------------------
// describe "ADR-013/ADR-024 — o rate limit está montado no app de runtime".
//
// Cada cenário sobe o PRÓPRIO app (ctx novo): o limitador é por instância e a
// chave compõe política + IP — compartilhar o ctx consumiria o orçamento de
// login em ordens diferentes conforme o teste que roda primeiro (a referência
// comments idem: "a forma mais fácil de ter um teste de rate limit que passa
// por acidente").
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rate_limit_bloqueia_login_com_429_apos_10_tentativas() {
    let ctx = Ctx::new_seeded();

    for attempt in 0..10 {
        let res = ctx.login("rate-login@email.com", "errada-123").await;
        // 401 = credencial recusada pelo caso de uso (limitador deixou passar);
        // 429 antecipado quebraria a premissa do teste seguinte.
        assert!(
            res.status == StatusCode::UNAUTHORIZED || res.status == StatusCode::TOO_MANY_REQUESTS,
            "tentativa {}: status {}",
            attempt + 1,
            res.status
        );
        if res.status == StatusCode::TOO_MANY_REQUESTS {
            break;
        }
    }

    let blocked = ctx.login("rate-login@email.com", "errada-123").await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.error_code(), "TOO_MANY_REQUESTS");
    // O limitador responde ANTES do caso de uso; o Retry-After diz quando.
    assert!(blocked.headers.contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn rate_limit_nao_limita_register() {
    let ctx = Ctx::new_seeded();

    for attempt in 0..12 {
        let res = ctx
            .register(
                &format!("Carga {attempt}"),
                &format!("carga-{attempt}@email.com"),
                "senha-segura",
            )
            .await;
        // Limitar o cadastro bloquearia o usuário legítimo, não o abuso — o
        // limite fica só no login (onde há tentativa de credencial).
        assert_ne!(
            res.status,
            StatusCode::TOO_MANY_REQUESTS,
            "registro {attempt}"
        );
        assert_eq!(
            res.status,
            StatusCode::CREATED,
            "registro {attempt}: {}",
            res.body
        );
    }
}

#[tokio::test]
async fn rate_limit_refresh_tem_politica_proprias_mais_folgada() {
    let ctx = Ctx::new_seeded();

    let registered = ctx
        .register("Refresh", "rate-refresh@email.com", "senha-segura")
        .await;
    assert_eq!(registered.status, StatusCode::CREATED);
    let logged_in = ctx.login("rate-refresh@email.com", "senha-segura").await;
    assert_eq!(logged_in.status, StatusCode::OK);

    // O token é reencadeado a cada uso (RNF08 rotaciona e revoga o anterior),
    // como um cliente real faz — reusar o mesmo mediria a rotação, não a
    // política de rate limit.
    let mut current = logged_in.body["refreshToken"]
        .as_str()
        .expect("refreshToken")
        .to_string();
    for attempt in 0..10 {
        let res = ctx
            .post("/auth/refresh", None, json!({ "refreshToken": current }))
            .await;
        // Passadas as 10 (orçamento do LOGIN), o refresh ainda tem folga —
        // se as políticas estivessem trocadas, aqui viria 429.
        assert_eq!(
            res.status,
            StatusCode::OK,
            "refresh {}: {}",
            attempt + 1,
            res.body
        );
        current = res.body["refreshToken"]
            .as_str()
            .expect("novo refreshToken")
            .to_string();
    }

    let after_login_budget = ctx
        .post("/auth/refresh", None, json!({ "refreshToken": current }))
        .await;
    assert_eq!(after_login_budget.status, StatusCode::OK);
}

// ---------------------------------------------------------------------------
// describe "ADR-024 — paridade entre TOKENS e buildNestProviders".
//
// Na referência este era um teste ESTRUTURAL (todo token tem provider; todo
// provider tem token) porque o grafo vivia em dois lugares e a divergência
// era silenciosa. Em Rust o grafo é único (`build_state` é a única lista —
// a classe de bug não existe por construção). O invariante portável é o
// efeito que o teste protegia: **nenhuma rota morta** — toda rota do contrato
// responde algo (401 quando protegida, nunca 404 por wiring faltando).
// ---------------------------------------------------------------------------

#[tokio::test]
async fn nenhuma_rota_morta_toda_rota_do_contrato_responde_algo() {
    let ctx = Ctx::new_seeded();

    // Rotas públicas (sem guard): resolvem no use case — 4xx de validação/
    // credencial, nunca 404 de wiring.
    let public = [
        ("/health", Method::GET),
        ("/auth/register", Method::POST),
        ("/auth/login", Method::POST),
        ("/auth/refresh", Method::POST),
        ("/auth/forgot-password", Method::POST),
        ("/auth/reset-password", Method::POST),
    ];
    for (uri, method) in public {
        let request = ctx.request(method, uri, None, Some(json!({})));
        let res = ctx.send(request).await;
        assert_ne!(
            res.status,
            StatusCode::NOT_FOUND,
            "rota pública morta: {uri} → 404 (wiring faltando)"
        );
    }

    // Rotas protegidas: sem token → 401 do guard (rota casada + guard montado).
    // Um 404 aqui seria wiring faltando — exatamente a classe do incidente
    // ADR-024 (6 rotas registradas só no root Express).
    let protected = [
        ("/users/me", Method::GET),
        ("/lessons", Method::GET),
        (&format!("/lessons/{LESSON_ID}"), Method::GET),
        ("/sessions", Method::POST),
        ("/me/progress", Method::GET),
        ("/me/reinforcement-lesson", Method::GET),
        ("/me/key-performance", Method::GET),
        ("/me/practice-status", Method::GET),
        ("/me/lessons/performance", Method::GET),
        ("/me/lesson-pacing", Method::GET),
        ("/me/pedagogical-lesson", Method::GET),
        ("/me/dashboard/habits", Method::GET),
        ("/me/dashboard/mastery", Method::GET),
        ("/me/dashboard/proximity", Method::GET),
        ("/admin/settings", Method::GET),
        ("/auth/admin/reset-user-password", Method::POST),
    ];
    for (uri, method) in protected {
        let request = ctx.request(method, uri, None, Some(json!({})));
        let res = ctx.send(request).await;
        assert_eq!(
            res.status,
            StatusCode::UNAUTHORIZED,
            "rota protegida sem guard ou morta: {uri} → {}",
            res.status
        );
    }
}

// ---------------------------------------------------------------------------
// describe "ADR-024 — as 6 rotas recuperadas respondem no app de runtime".
//
// Admin settings + lesson pacing com o caso de uso E o repositório reais
// sobre o SQLite — a asserção é sobre o valor que saiu do banco, não sobre o
// status. Seqüência única (estado compartilhado como na referência): a
// promoção a admin vem ANTES do login (o papel viaja no JWT).
// ---------------------------------------------------------------------------

#[tokio::test]
async fn admin_settings_e_lesson_pacing_no_app_de_runtime() {
    let ctx = Ctx::new_seeded();

    let registered = ctx
        .register("Root", "root.admin@email.com", "senha-segura-123")
        .await;
    assert_eq!(registered.status, StatusCode::CREATED);
    // O `role` viaja no JWT — a promoção tem que vir ANTES do login. Um token
    // já emitido continua dizendo "user" mesmo depois do UPDATE.
    ctx.promote_admin("root.admin@email.com");
    let admin_login = ctx.login("root.admin@email.com", "senha-segura-123").await;
    assert_eq!(admin_login.status, StatusCode::OK);
    let admin_token = admin_login.body["accessToken"]
        .as_str()
        .expect("token admin")
        .to_string();

    let comum = ctx
        .register("Comum", "comum.rn34@email.com", "senha-segura-123")
        .await;
    assert_eq!(comum.status, StatusCode::CREATED);
    let user_login = ctx.login("comum.rn34@email.com", "senha-segura-123").await;
    assert_eq!(user_login.status, StatusCode::OK);
    let user_token = user_login.body["accessToken"]
        .as_str()
        .expect("token comum")
        .to_string();

    // GET /admin/settings — corpo exato (a linha semeada pelo seed/013 e o
    // fallback do caso de uso devolvem o mesmo corpo; o que distingue é o
    // PATCH abaixo).
    let settings = ctx.get("/admin/settings", Some(&admin_token)).await;
    assert_eq!(settings.status, StatusCode::OK);
    assert_eq!(
        settings.body,
        json!({
            "macroBreakEnabled": true,
            "macroLessonsThreshold": 3,
            "macroBreakDurationMs": 10800000,
            "microBlockDurationMs": 900000,
            "microBreakDurationMs": 180000,
        }),
        "settings iniciais: {}",
        settings.body
    );

    // PATCH persiste e o GET seguinte lê o valor novo do banco (não do objeto
    // do caso de uso): um GET novo, com o mesmo estado, devolve o gravado.
    let patched = ctx
        .patch(
            "/admin/settings",
            Some(&admin_token),
            json!({ "macroLessonsThreshold": 9, "macroBreakDurationMs": 7200000 }),
        )
        .await;
    assert_eq!(patched.status, StatusCode::OK);
    assert_eq!(patched.body["macroLessonsThreshold"], 9);

    let reread = ctx.get("/admin/settings", Some(&admin_token)).await;
    assert_eq!(reread.status, StatusCode::OK);
    assert_eq!(reread.body["macroLessonsThreshold"], 9);
    assert_eq!(reread.body["macroBreakDurationMs"], 7200000);
    // PATCH não é PUT: os campos não enviados sobrevivem.
    assert_eq!(reread.body["microBlockDurationMs"], 900000);

    // PATCH rejeita threshold negativo com 422, sem gravar.
    let invalid = ctx
        .patch(
            "/admin/settings",
            Some(&admin_token),
            json!({ "macroLessonsThreshold": -1 }),
        )
        .await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid.error_code(), "VALIDATION_ERROR");

    // Usuário comum não entra em /admin/settings — 403 no app de runtime
    // (o incidente do ADR-024 item 2 foi rota de admin sem guard respondendo
    // 200 para anônimo).
    let forbidden = ctx.get("/admin/settings", Some(&user_token)).await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
    assert_eq!(forbidden.error_code(), "FORBIDDEN");

    // Sem token, /admin/settings é 401 e não 403.
    let anonymous = ctx.get("/admin/settings", None).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!(anonymous.error_code(), "UNAUTHORIZED");

    // GET /me/lesson-pacing — caso de uso real sobre o SQLite real. Reseta as
    // settings para os defaults antes (o PATCH anterior modificou o banco
    // compartilhado), como a referência faz.
    let reset = ctx
        .patch(
            "/admin/settings",
            Some(&admin_token),
            json!({
                "macroBreakEnabled": true,
                "macroLessonsThreshold": 3,
                "macroBreakDurationMs": 10800000,
                "microBlockDurationMs": 900000,
                "microBreakDurationMs": 180000,
            }),
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK);

    let pacing = ctx.get("/me/lesson-pacing", Some(&user_token)).await;
    assert_eq!(pacing.status, StatusCode::OK);
    // Usuário novo: nada de pacing gravado → estado zerado em memória. O
    // corpo inteiro é a asserção — um `200 {}` passaria num teste de status.
    assert_eq!(
        pacing.body,
        json!({
            "lessonsSinceMacroBreak": 0,
            "macroLessonsThreshold": 3,
            "macroBreakEnabled": true,
            "macroBreakDurationMs": 10800000,
            "macroBreakRequired": false,
            "macroBreakRemainingMs": 0,
            "nextAvailableAt": null,
        }),
        "lesson-pacing: {}",
        pacing.body
    );

    // GET /me/lesson-pacing é 401 sem token, no app de runtime.
    let pacing_anonymous = ctx.get("/me/lesson-pacing", None).await;
    assert_eq!(pacing_anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!(pacing_anonymous.error_code(), "UNAUTHORIZED");
}
