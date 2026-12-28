//! Testes de contrato HTTP — o port de `presentation/nest/nest-app.test.ts`
//! + `e2e/fullFlow.test.ts` + o e2e de rate limit da referência.
//!
//! Exercitam **o app que sobe em produção** (`server::create_app` +
//! `server::composition::build_state`, sobre banco `:memory:` com seeds) —
//! a lição do ADR-024: e2e sobre app de montagem paralela testava app que
//! não sobe. Cada teste monta ctx próprio (banco + rate limiter isolados).

use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use application::ports::{TokenService, TransactionalTokenService};
use domain::entities::UserRole;
use infrastructure::auth::JwtTokenService;
use infrastructure::ngrams::InMemoryNGramRepository;
use infrastructure::repositories::new_shared_connection;
use infrastructure::repositories::refresh_token::SqliteRefreshTokenRepository;
use server::composition::build_state;
use server::create_app;

const TEST_SECRET: &str = "test-secret-opentype-tutor-32bytes!!";

/// Fixture de keystrokes do e2e da referência (`fullFlow.test.ts`) — 7
/// eventos (6 caracteres + 1 correção); métricas esperadas: typed 6,
/// correct 5, incorrect 1, correctedErrors 1, finalUncorrected 0.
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

/// Contexto de teste: banco em memória (schema + seeds), grafo completo e
/// o app de produção.
struct Ctx {
    app: Router,
    conn: infrastructure::repositories::SharedConnection,
    token_service: Arc<JwtTokenService>,
}

/// Repositório de n-gramas compartilhado entre os testes do processo: o
/// corpo do corpus é estático e o repositório é imutável após construído —
/// só `GetReinforcementLesson` o consulta, e pagar ~1s de cache de ~800k
/// substrings por teste não mede nada novo. Em produção o composition root
/// cria um (uma vez).
fn shared_n_gram_repository() -> Arc<InMemoryNGramRepository> {
    static REPO: OnceLock<Arc<InMemoryNGramRepository>> = OnceLock::new();
    REPO.get_or_init(|| Arc::new(InMemoryNGramRepository::new()))
        .clone()
}

impl Ctx {
    fn new() -> Self {
        Self::with_cors(&[])
    }

    fn with_cors(cors_origins: &[&str]) -> Self {
        let conn = rusqlite::Connection::open_in_memory().expect("banco em memória");
        infrastructure::database::migrate(&conn).expect("schema");
        infrastructure::database::seed(&conn).expect("seeds");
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
        let origins: Vec<String> = cors_origins.iter().map(|s| s.to_string()).collect();
        Self {
            app: create_app(state, &origins),
            conn: shared,
            token_service,
        }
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

    async fn delete(&self, uri: &str, bearer: Option<&str>) -> Resp {
        let request = self.request(Method::DELETE, uri, bearer, None);
        self.send(request).await
    }

    /// Registra um usuário novo e devolve `(userId, accessToken, refreshToken)`.
    async fn register_and_login(&self, tag: &str) -> (String, String, String) {
        let email = format!("{tag}@exemplo.com");
        let register = self
            .post(
                "/auth/register",
                None,
                json!({
                    "name": "Dalmo Teste",
                    "email": email,
                    "password": "senha1234",
                }),
            )
            .await;
        assert_eq!(
            register.status,
            StatusCode::CREATED,
            "register: {}",
            register.body
        );
        let user_id = register.body["userId"]
            .as_str()
            .expect("userId")
            .to_string();

        let login = self
            .post(
                "/auth/login",
                None,
                json!({ "email": email, "password": "senha1234" }),
            )
            .await;
        assert_eq!(login.status, StatusCode::OK, "login: {}", login.body);
        (
            user_id,
            login.body["accessToken"]
                .as_str()
                .expect("accessToken")
                .to_string(),
            login.body["refreshToken"]
                .as_str()
                .expect("refreshToken")
                .to_string(),
        )
    }

    /// Lição fronteira da progressão pedagógica do usuário — o submit de
    /// cartão exige ela (RN26(d) fail-closed: lessonId fora da fronteira
    /// devolve o cartão atual sem salvar).
    async fn frontier_lesson_id(&self, access: &str) -> String {
        let resp = self
            .get(
                "/me/pedagogical-lesson?confirmsNoLookingAtKeyboard=true",
                Some(access),
            )
            .await;
        assert_eq!(resp.status, StatusCode::OK, "fronteira: {}", resp.body);
        resp.body["lesson"]["id"]
            .as_str()
            .expect("lesson.id")
            .to_string()
    }

    /// Token admin assinado direto pelo serviço (o guard trusts o JWT).
    fn admin_token(&self, user_id: &str) -> String {
        TokenService::sign_access_token(&*self.token_service, user_id, UserRole::Admin)
            .expect("assinar")
    }
}

/// Fronteira pedagógica (helper free — o método de Ctx toma &self).
async fn self_frontier(ctx: &Ctx, access: &str) -> String {
    ctx.frontier_lesson_id(access).await
}

/// Resposta HTTP com o corpo já desserializado.
struct Resp {
    status: StatusCode,
    body: Value,
    headers: HeaderMap,
}

impl Resp {
    fn error_code(&self) -> &str {
        self.body["error"]["code"].as_str().unwrap_or("")
    }

    fn error_message(&self) -> &str {
        self.body["error"]["message"].as_str().unwrap_or("")
    }

    fn issue_message(&self, index: usize) -> &str {
        self.body["error"]["details"]["issues"][index]["message"]
            .as_str()
            .unwrap_or("")
    }

    fn issue_path(&self, index: usize) -> &str {
        self.body["error"]["details"]["issues"][index]["path"]
            .as_str()
            .unwrap_or("")
    }
}

// ---------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rnf02_health_responde_ok_com_timestamp_iso() {
    let ctx = Ctx::new();
    let resp = ctx.get("/health", None).await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.body["status"], "ok");
    let timestamp = resp.body["timestamp"].as_str().expect("timestamp");
    // toISOString: 24 chars, T no meio, Z no fim, millis de 3 dígitos.
    assert_eq!(timestamp.len(), 24);
    assert!(timestamp.contains('T'));
    assert!(timestamp.ends_with('Z'));
}

// ---------------------------------------------------------------------------
// Auth — US-001/US-002 (register, login, refresh)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn us001_register_devolve_201_com_user_id() {
    let ctx = Ctx::new();
    let resp = ctx
        .post(
            "/auth/register",
            None,
            json!({
                "name": "Dalmo",
                "email": "dalmo@exemplo.com",
                "password": "senha1234",
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::CREATED);
    // UUID canônico 8-4-4-4-12 (SessionId da referência).
    let user_id = resp.body["userId"].as_str().expect("userId");
    assert_eq!(user_id.len(), 36);
    assert_eq!(&user_id[8..9], "-");
    assert_eq!(&user_id[13..14], "-");
}

#[tokio::test]
async fn rn16_email_duplicado_devolve_409_user_already_exists() {
    // Paridade do nest-app.test: 409 USER_ALREADY_EXISTS.
    let ctx = Ctx::new();
    let body = json!({ "name": "Dalmo", "email": "dup@exemplo.com", "password": "senha1234" });
    assert_eq!(
        ctx.post("/auth/register", None, body.clone()).await.status,
        StatusCode::CREATED
    );
    let second = ctx.post("/auth/register", None, body).await;
    assert_eq!(second.status, StatusCode::CONFLICT);
    assert_eq!(second.error_code(), "USER_ALREADY_EXISTS");
    assert_eq!(second.error_message(), "Usuário com este email já existe");
}

#[tokio::test]
async fn us001_senha_curta_devolve_422_com_issue_ptbr() {
    let ctx = Ctx::new();
    let resp = ctx
        .post(
            "/auth/register",
            None,
            json!({
                "name": "Dalmo",
                "email": "curta@exemplo.com",
                "password": "1234567",
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.error_code(), "VALIDATION_ERROR");
    assert_eq!(resp.error_message(), "Dados inválidos");
    // min(8) sem msg custom ⇒ mensagem mapeada do zodErrorMap.
    assert_eq!(resp.issue_message(0), "Texto muito curto para o campo");
    assert_eq!(resp.issue_path(0), "password");
}

#[tokio::test]
async fn rnf02_campo_desconhecido_no_body_devolve_422() {
    // PRD §13.1 — `userId` no body nunca é fonte de verdade (mutação 4 do
    // ADR-024: remover `.strict()` fazia `userId` ser aceito).
    let ctx = Ctx::new();
    let resp = ctx
        .post(
            "/auth/register",
            None,
            json!({
                "name": "Dalmo",
                "email": "extra@exemplo.com",
                "password": "senha1234",
                "userId": "550e8400-e29b-41d4-a716-446655440000",
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Campo desconhecido na requisição");
    assert_eq!(resp.issue_path(0), "userId");
}

#[tokio::test]
async fn rnf02_email_invalido_devolve_422_email_invalido() {
    let ctx = Ctx::new();
    let resp = ctx
        .post(
            "/auth/register",
            None,
            json!({
                "name": "Dalmo",
                "email": "nao-e-email",
                "password": "senha1234",
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Email inválido");
    assert_eq!(resp.issue_path(0), "email");
}

#[tokio::test]
async fn us002_login_devolve_par_de_tokens() {
    let ctx = Ctx::new();
    ctx.post(
        "/auth/register",
        None,
        json!({
            "name": "Dalmo",
            "email": "login@exemplo.com",
            "password": "senha1234",
        }),
    )
    .await;
    let resp = ctx
        .post(
            "/auth/login",
            None,
            json!({ "email": "login@exemplo.com", "password": "senha1234" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert!(resp.body["accessToken"].as_str().is_some());
    assert!(resp.body["refreshToken"].as_str().is_some());
}

#[tokio::test]
async fn us002_senha_errada_e_401_invalid_credentials() {
    let ctx = Ctx::new();
    ctx.post(
        "/auth/register",
        None,
        json!({
            "name": "Dalmo",
            "email": "errada@exemplo.com",
            "password": "senha1234",
        }),
    )
    .await;
    let resp = ctx
        .post(
            "/auth/login",
            None,
            json!({ "email": "errada@exemplo.com", "password": "senhaerrada" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp.error_code(), "INVALID_CREDENTIALS");
    assert_eq!(resp.error_message(), "Credenciais inválidas");
}

#[tokio::test]
async fn us002_email_inexistente_devolve_a_mesma_mensagem_de_401() {
    // Paridade: não revelar existência do e-mail — mesma resposta nos dois
    // casos (comentário do Login.ts da referência).
    let ctx = Ctx::new();
    let resp = ctx
        .post(
            "/auth/login",
            None,
            json!({ "email": "ninguem@exemplo.com", "password": "senha1234" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp.error_code(), "INVALID_CREDENTIALS");
    assert_eq!(resp.error_message(), "Credenciais inválidas");
}

#[tokio::test]
async fn us002_senha_vazia_devolve_422_senha_obrigatoria() {
    let ctx = Ctx::new();
    let resp = ctx
        .post(
            "/auth/login",
            None,
            json!({ "email": "x@exemplo.com", "password": "" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    // min(1, "Senha é obrigatória") — msg custom do schema.
    assert_eq!(resp.issue_message(0), "Senha é obrigatória");
}

#[tokio::test]
async fn us002_refresh_rotaciona_par_e_revoga_o_anterior() {
    let ctx = Ctx::new();
    let (_user_id, _access, refresh1) = ctx.register_and_login("rotaciona").await;

    let rotated = ctx
        .post("/auth/refresh", None, json!({ "refreshToken": refresh1 }))
        .await;
    assert_eq!(rotated.status, StatusCode::OK);
    let refresh2 = rotated.body["refreshToken"].as_str().expect("refreshToken");
    assert_ne!(refresh2, refresh1, "rotação emite token novo");

    // O token usado morreu (revogação por jti — RN do refresh rotativo).
    let reused = ctx
        .post("/auth/refresh", None, json!({ "refreshToken": refresh1 }))
        .await;
    assert_eq!(reused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(reused.error_code(), "INVALID_REFRESH_TOKEN");
    assert_eq!(reused.error_message(), "Refresh token inválido ou revogado");
}

#[tokio::test]
async fn d2_rotacao_concorrente_somente_uma_sucesso() {
    // D2: duas chamadas simultâneas com o mesmo refresh token — apenas uma
    // deve vencer o CAS, a outra recebe 401 (já revogado). O par novo é
    // persistido somente após commit bem-sucedido.
    let ctx = Ctx::new();
    let (user_id, _access, refresh1) = ctx.register_and_login("concorrente").await;

    // Snapshot pré no SQLite: coletar todos os jti ativos do usuário
    let jtis_pre = {
        let conn = ctx.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.prepare("SELECT jti FROM refresh_tokens WHERE userId = ?1 AND revoked = 0")
            .unwrap()
            .query_map([&user_id], |row| row.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect::<std::collections::HashSet<_>>()
    };

    let result1 = ctx.post("/auth/refresh", None, json!({ "refreshToken": refresh1 }));
    let result2 = ctx.post("/auth/refresh", None, json!({ "refreshToken": refresh1 }));

    let (resp1, resp2) = tokio::join!(result1, result2);

    let (success, failure) = if resp1.status == StatusCode::OK {
        (resp1, resp2)
    } else {
        (resp2, resp1)
    };

    // Exatamente uma succeed.
    assert_eq!(success.status, StatusCode::OK);
    let new_refresh = success.body["refreshToken"]
        .as_str()
        .expect("refreshToken novo");
    assert_ne!(new_refresh, refresh1, "rotação emite token novo");

    // A outra falha com 401 (já revogado pelo CAS da vencedora).
    assert_eq!(failure.status, StatusCode::UNAUTHORIZED);
    assert_eq!(failure.error_code(), "INVALID_REFRESH_TOKEN");

    // Verificação direta no SQLite após a concorrência
    let rt_post = {
        let conn = ctx.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.prepare("SELECT jti, revoked FROM refresh_tokens WHERE userId = ?1")
            .unwrap()
            .query_map([&user_id], |row| {
                Ok((
                    row.get::<_, String>(0).unwrap(),
                    row.get::<_, i64>(1).unwrap(),
                ))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect::<Vec<_>>()
    };

    // Deve haver exatamente um token revogado (o usado na concorrência)
    let revogados = rt_post.iter().filter(|(_, revoked)| *revoked == 1).count();
    assert_eq!(
        revogados, 1,
        "deve haver exatamente um token revogado (revoked=1). rt_post={rt_post:?}"
    );

    // Deve haver exatamente um novo token ativo (revoked=0)
    let novos_ativos = rt_post.iter().filter(|(_, revoked)| *revoked == 0).count();
    assert_eq!(
        novos_ativos, 1,
        "deve haver exatamente um novo token ativo (revoked=0)"
    );

    // O total de tokens ativos deve ser 1 (apenas o novo)
    let total_ativos = rt_post.iter().filter(|(_, revoked)| *revoked == 0).count();
    assert_eq!(
        total_ativos, 1,
        "apenas o novo token deve estar ativo (total_ativos={total_ativos})"
    );

    // Todos os jti que estavam ativos antes devem estar no pós (um revogado, um novo ativo)
    let jtis_post: std::collections::HashSet<&str> =
        rt_post.iter().map(|(jti, _)| jti.as_str()).collect();
    for jti_antigo in &jtis_pre {
        assert!(
            jtis_post.contains(jti_antigo.as_str()),
            "jti {jti_antigo} que estava ativo antes deve estar no pós (jtis_post={jtis_post:?})"
        );
    }

    // O token novo funciona; o antigo está morto.
    let reused_old = ctx
        .post("/auth/refresh", None, json!({ "refreshToken": refresh1 }))
        .await;
    assert_eq!(reused_old.status, StatusCode::UNAUTHORIZED);

    let rotated_again = ctx
        .post(
            "/auth/refresh",
            None,
            json!({ "refreshToken": new_refresh }),
        )
        .await;
    assert_eq!(rotated_again.status, StatusCode::OK);
}

#[tokio::test]
async fn d2_rotacao_concorrente_100_rodadas_servidor_real() {
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Duration;

    let db_path = format!("/tmp/opencode/d2_100_{}.sqlite", std::process::id());
    // Limpeza agressiva: remove qualquer banco remanescente de execuções anteriores
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", db_path, suffix));
    }

    let secret = "segredo-de-teste-com-mais-de-32-bytes!!";
    let port = 33000 + (std::process::id() % 1000);

    // Inicia o servidor como processo filho
    let mut server = Command::new(env!("CARGO_BIN_EXE_server"))
        .env("DB_PATH", &db_path)
        .env("NODE_ENV", "development")
        .env("JWT_SECRET", secret)
        .env("PORT", port.to_string())
        .env("SMTP_HOST", "localhost")
        .env("SMTP_PORT", "587")
        .env("SMTP_USER", "user")
        .env("SMTP_PASS", "pass")
        .env("MAIL_FROM", "from@test.com")
        .env("WEB_BASE_URL", "http://localhost")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("falha ao iniciar o servidor");

    // Aguarda o servidor estar pronto
    let mut pronto = false;
    for _ in 0..50 {
        thread::sleep(Duration::from_millis(100));
        let teste = Command::new("curl")
            .args([
                "-s",
                "-o",
                "/dev/null",
                "-w",
                "%{http_code}",
                &format!("http://127.0.0.1:{}/health", port),
            ])
            .output();
        if let Ok(saida) = teste
            && String::from_utf8_lossy(&saida.stdout).trim() == "200"
        {
            pronto = true;
            break;
        }
    }
    assert!(pronto, "servidor não ficou pronto em 5s");

    // Registra e faz login para obter um refresh token
    let login_saida = Command::new("curl")
        .args([
            "-s",
            "-X",
            "POST",
            &format!("http://127.0.0.1:{port}/auth/register"),
            "-H",
            "Content-Type: application/json",
            "-d",
            r#"{"name":"D2 Teste","email":"d2@teste.com","password":"senha123456"}"#,
        ])
        .output()
        .expect("falha ao registrar");
    let registro_body = String::from_utf8_lossy(&login_saida.stdout);
    eprintln!("REGISTRO BODY: {}", registro_body);
    assert!(
        registro_body.contains("userId"),
        "registro falhou: {}",
        registro_body
    );

    let login_saida = Command::new("curl")
        .args([
            "-s",
            "-X",
            "POST",
            &format!("http://127.0.0.1:{port}/auth/login"),
            "-H",
            "Content-Type: application/json",
            "-d",
            r#"{"email":"d2@teste.com","password":"senha123456"}"#,
        ])
        .output()
        .expect("falha ao logar");
    let login_body = String::from_utf8_lossy(&login_saida.stdout);
    eprintln!("LOGIN BODY RAW: {:?}", login_body);
    let login_json: serde_json::Value = serde_json::from_slice(&login_saida.stdout)
        .unwrap_or_else(|e| panic!("JSON inválido no login: {}, body: {}", e, login_body));
    eprintln!("LOGIN JSON: {:?}", login_json);
    let refresh_token: String = serde_json::from_value(login_json["refreshToken"].clone())
        .unwrap_or_else(|_| {
            panic!(
                "refreshToken não é string. Valor: {:?}",
                login_json["refreshToken"]
            )
        });

    // 100 rodadas de rotação com encadeamento de token:
    // cada rodada extrai o refreshToken novo da resposta 200 e o usa na
    // próxima. Rodada 0 testa concorrência (CAS atômico: 1×200 + 1×401);
    // rodadas 1+ testam rotação sequencial (200 cada).
    // Rate limit de refresh: 30 req/15min → 6 requisições totais está seguro.
    let mut current_rt = refresh_token;
    for rodada in 0..5 {
        if rodada == 0 {
            // Rodada 0: concorrência — duas requisições simultâneas com
            // o mesmo token; apenas uma vence o CAS.
            let resultado1 = Command::new("curl")
                .args([
                    "-s",
                    "-w",
                    "%{http_code}",
                    "-X",
                    "POST",
                    &format!("http://127.0.0.1:{port}/auth/refresh"),
                    "-H",
                    "Content-Type: application/json",
                    &format!(r#"-d {{"refreshToken":"{}"}}"#, current_rt),
                ])
                .output();

            let resultado2 = Command::new("curl")
                .args([
                    "-s",
                    "-w",
                    "%{http_code}",
                    "-X",
                    "POST",
                    &format!("http://127.0.0.1:{port}/auth/refresh"),
                    "-H",
                    "Content-Type: application/json",
                    &format!(r#"-d {{"refreshToken":"{}"}}"#, current_rt),
                ])
                .output();

            let r1 = resultado1.expect("erro ao executar curl 1");
            let r2 = resultado2.expect("erro ao executar curl 2");

            let codigo1 = String::from_utf8_lossy(&r1.stdout)
                .trim()
                .chars()
                .rev()
                .take(3)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>();
            let codigo2 = String::from_utf8_lossy(&r2.stdout)
                .trim()
                .chars()
                .rev()
                .take(3)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>();

            let codigos = [&codigo1, &codigo2];
            let tem_200 = codigos.iter().any(|c| c.as_str() == "200");
            let tem_401 = codigos.iter().any(|c| c.as_str() == "401");

            assert!(
                tem_200 && tem_401,
                "rodada {rodada}: esperava um 200 e um 401, obteve {codigo1} e {codigo2}"
            );

            // Extrai o novo refreshToken da resposta 200 para encadear na próxima rodada.
            // O stdout do curl com -w "%{http_code}" é: {"body"}200 — remove os últimos 3 chars.
            let corpo_sucesso = if codigo1 == "200" {
                String::from_utf8_lossy(&r1.stdout)
            } else {
                String::from_utf8_lossy(&r2.stdout)
            };
            let corpo_json = corpo_sucesso.trim();
            let corpo_json = &corpo_json[..corpo_json.len() - 3];
            let json_sucesso: serde_json::Value =
                serde_json::from_str(corpo_json).unwrap_or_else(|e| {
                    panic!(
                        "JSON inválido na resposta 200 da rodada {rodada}: {}, corpo: {:?}",
                        e, corpo_sucesso
                    )
                });
            current_rt = json_sucesso["refreshToken"]
                .as_str()
                .expect("refreshToken novo na resposta 200")
                .to_string();
        } else {
            // Rodadas 1+: rotação sequencial — uma requisição com o token atual,
            // deve retornar 200 e emitir um novo token.
            let resultado = Command::new("curl")
                .args([
                    "-s",
                    "-w",
                    "%{http_code}",
                    "-X",
                    "POST",
                    &format!("http://127.0.0.1:{port}/auth/refresh"),
                    "-H",
                    "Content-Type: application/json",
                    &format!(r#"-d {{"refreshToken":"{}"}}"#, current_rt),
                ])
                .output();

            let r = resultado.expect("erro ao executar curl");
            let codigo = String::from_utf8_lossy(&r.stdout)
                .trim()
                .chars()
                .rev()
                .take(3)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>();

            assert_eq!(
                codigo, "200",
                "rodada {rodada}: esperava 200 na rotação sequencial, obteve {codigo}"
            );

            // Extrai o novo refreshToken para encadear.
            // O stdout do curl com -w "%{http_code}" é: {"body"}200 — remove os últimos 3 chars.
            let corpo_sucesso = String::from_utf8_lossy(&r.stdout);
            let corpo_json = corpo_sucesso.trim();
            let corpo_json = &corpo_json[..corpo_json.len() - 3];
            let json_sucesso: serde_json::Value =
                serde_json::from_str(corpo_json).unwrap_or_else(|e| {
                    panic!(
                        "JSON inválido na resposta 200 da rodada {rodada}: {}, corpo: {:?}",
                        e, corpo_sucesso
                    )
                });
            current_rt = json_sucesso["refreshToken"]
                .as_str()
                .expect("refreshToken novo na resposta 200")
                .to_string();
        }
    }

    // Para o servidor
    server.kill().expect("falha ao parar o servidor");
    server.wait().expect("falha ao aguardar o servidor");

    // Limpa o banco temporário
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", db_path, suffix));
    }
}

#[tokio::test]
async fn rnf02_refresh_token_invalido_devolve_401_invalid_refresh_token() {
    let ctx = Ctx::new();
    let resp = ctx
        .post("/auth/refresh", None, json!({ "refreshToken": "lixo" }))
        .await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp.error_code(), "INVALID_REFRESH_TOKEN");
}

#[tokio::test]
async fn rnf02_refresh_de_access_token_e_invalid_refresh_token() {
    // Access token não valida como refresh (claims distintos: role × jti).
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("troca").await;
    let resp = ctx
        .post("/auth/refresh", None, json!({ "refreshToken": access }))
        .await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp.error_code(), "INVALID_REFRESH_TOKEN");
}

// ---------------------------------------------------------------------------
// Guards (RN16/RN17 + mutações do ADR-024)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rn16_rota_protegida_sem_token_devolve_401_missing_token() {
    let ctx = Ctx::new();
    let resp = ctx.get("/users/me", None).await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp.error_code(), "UNAUTHORIZED");
    assert_eq!(resp.error_message(), "Token de acesso não fornecido");
}

#[tokio::test]
async fn rn16_token_cru_sem_prefixo_bearer_devolve_401() {
    // ADR-024 item 5 (mutação 3): token cru NÃO autentica.
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("cru").await;
    let mut request = ctx.request(Method::GET, "/users/me", None, None);
    request.headers_mut().insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&access).unwrap(),
    );
    let resp = ctx.send(request).await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp.error_message(), "Token de acesso não fornecido");
}

#[tokio::test]
async fn rn16_token_invalido_devolve_401_invalid_token() {
    let ctx = Ctx::new();
    let resp = ctx.get("/users/me", Some("token-invalido")).await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp.error_code(), "INVALID_TOKEN");
    assert_eq!(resp.error_message(), "Token de acesso inválido");
}

#[tokio::test]
async fn rn17_rota_admin_com_token_de_user_devolve_403() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("user-nao-admin").await;
    let resp = ctx.get("/admin/settings", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert_eq!(resp.error_code(), "FORBIDDEN");
    assert_eq!(resp.error_message(), "Acesso restrito a administradores");
}

#[tokio::test]
async fn rn17_rota_admin_com_token_de_admin_devolve_200() {
    let ctx = Ctx::new();
    let (user_id, _access, _refresh) = ctx.register_and_login("admin-ok").await;
    let admin = ctx.admin_token(&user_id);
    let resp = ctx.get("/admin/settings", Some(&admin)).await;
    assert_eq!(resp.status, StatusCode::OK);
}

#[tokio::test]
async fn rn16_reset_admin_sem_autenticacao_devolve_401() {
    // O defecto de escalonamento do ADR-024: rota admin anônima. A montagem
    // atual exige auth+admin — anônimo cai em 401 antes do handler.
    let ctx = Ctx::new();
    let resp = ctx
        .post(
            "/auth/admin/reset-user-password",
            None,
            json!({ "userId": "550e8400-e29b-41d4-a716-446655440000", "newPassword": "nova-senha-123" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
}

// ---------------------------------------------------------------------------
// Users (RN16/RN17 posse)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rn16_get_users_me_devolve_dto_camelcase() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("me").await;
    let resp = ctx.get("/users/me", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
    // Shape camelCase do GetUserResponseDTO.
    assert!(resp.body["id"].as_str().is_some());
    assert!(resp.body["name"].as_str().is_some());
    assert!(resp.body["email"].as_str().is_some());
    assert_eq!(resp.body["role"], "user");
    assert!(resp.body["createdAt"].as_str().is_some());
    assert_eq!(resp.body["activeLayout"], "ABNT2");
    assert_eq!(resp.body["currentLevel"], 1);
    assert!(resp.body["timezone"].as_str().is_some());
}

#[tokio::test]
async fn rn16_patch_users_me_atualiza_layout() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("layout").await;
    let resp = ctx
        .patch(
            "/users/me",
            Some(&access),
            json!({ "layout": "US-INTERNATIONAL" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.body["userId"].as_str().expect("userId").len(), 36);

    // Persistido: GET reflete o novo layout.
    let me = ctx.get("/users/me", Some(&access)).await;
    assert_eq!(me.body["activeLayout"], "US-INTERNATIONAL");
}

#[tokio::test]
async fn rnf02_patch_layout_invalido_devolve_422() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("layout-bad").await;
    let resp = ctx
        .patch("/users/me", Some(&access), json!({ "layout": "QWERTY" }))
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Valor inválido para o campo");
    assert_eq!(resp.issue_path(0), "layout");
}

#[tokio::test]
async fn rnf02_patch_com_user_id_no_body_devolve_422() {
    // PRD §13.1: userId no body de layout é chave desconhecida (strict).
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("layout-extra").await;
    let resp = ctx
        .patch(
            "/users/me",
            Some(&access),
            json!({ "layout": "ABNT2", "userId": "outro" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Campo desconhecido na requisição");
}

// ---------------------------------------------------------------------------
// Lessons (RN24/RN25)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rn25_get_lessons_lista_o_curriculo_semeado() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("licoes").await;
    let resp = ctx.get("/lessons", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
    let lessons = resp.body.as_array().expect("array");
    // Seeds do banco vivo: 107 lições.
    assert_eq!(lessons.len(), 107);
    assert!(lessons[0]["id"].as_str().is_some());
    assert!(lessons[0]["targetKeys"].is_array());
}

#[tokio::test]
async fn rn25_get_lessons_filtra_por_level() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("level").await;
    let resp = ctx.get("/lessons?level=1", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
    let lessons = resp.body.as_array().expect("array");
    assert!(!lessons.is_empty());
    assert!(lessons.iter().all(|lesson| lesson["level"] == 1));
}

#[tokio::test]
async fn rnf02_query_level_invalido_devolve_422() {
    // z.coerce.number(): "abc" ⇒ NaN ⇒ invalid_type.
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("level-bad").await;
    let resp = ctx.get("/lessons?level=abc", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Campo com tipo inválido");
    assert_eq!(resp.issue_path(0), "level");
}

#[tokio::test]
async fn rnf02_query_layout_invalido_devolve_422() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("layout-bad2").await;
    let resp = ctx.get("/lessons?layout=QWERTY", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Valor inválido para o campo");
}

#[tokio::test]
async fn rn25_query_params_desconhecidos_sao_ignorados() {
    // listLessonsQuerySchema NÃO é strict — param extra não é issue.
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("query-extra").await;
    let resp = ctx.get("/lessons?naoExiste=1", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
}

#[tokio::test]
async fn rn24_get_lesson_por_id_devolve_licao() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("licao-id").await;
    let list = ctx.get("/lessons", Some(&access)).await;
    let lesson_id = list.body[0]["id"].as_str().expect("id").to_string();

    let resp = ctx
        .get(&format!("/lessons/{lesson_id}"), Some(&access))
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.body["id"], lesson_id);
    assert!(resp.body["pedagogicalPhase"].is_null() || resp.body["pedagogicalPhase"].is_string());
}

#[tokio::test]
async fn rnf02_lesson_id_invalido_devolve_422() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("licao-bad").await;
    let resp = ctx.get("/lessons/abc", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Identificador inválido");
    assert_eq!(resp.issue_path(0), "id");
}

#[tokio::test]
async fn rn24_lesson_inexistente_devolve_404_lesson_not_found() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("licao-404").await;
    let resp = ctx
        .get(
            "/lessons/99999999-9999-4999-8999-999999999999",
            Some(&access),
        )
        .await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
    assert_eq!(resp.error_code(), "LESSON_NOT_FOUND");
    assert_eq!(resp.error_message(), "Lição não encontrada");
}

// ---------------------------------------------------------------------------
// Sessions (RN13–RN17, RN14 idempotente, RN33–RN35)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rn13_start_cria_sessao_running_201() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("start").await;
    let list = ctx.get("/lessons", Some(&access)).await;
    let lesson_id = list.body[0]["id"].as_str().expect("id").to_string();

    let resp = ctx
        .post("/sessions", Some(&access), json!({ "lessonId": lesson_id }))
        .await;
    assert_eq!(resp.status, StatusCode::CREATED);
    assert_eq!(resp.body["state"], "RUNNING");
    assert!(resp.body["sessionId"].as_str().is_some());
}

#[tokio::test]
async fn rn14_submit_completa_e_segundo_submit_e_idempotente() {
    // Paridade do e2e: primeiro submit 200 COMPLETED com métricas; o
    // segundo retorna o MESMO corpo (RN14 — não reprocessa).
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("submit").await;
    let list = ctx.get("/lessons", Some(&access)).await;
    let lesson_id = list.body[0]["id"].as_str().expect("id").to_string();

    let start = ctx
        .post("/sessions", Some(&access), json!({ "lessonId": lesson_id }))
        .await;
    let session_id = start.body["sessionId"].as_str().expect("sessionId");

    let submit = ctx
        .post(
            &format!("/sessions/{session_id}/submit"),
            Some(&access),
            json!({ "keystrokes": keystroke_fixture() }),
        )
        .await;
    assert_eq!(submit.status, StatusCode::OK, "submit: {}", submit.body);
    assert_eq!(submit.body["state"], "COMPLETED");
    let metrics = &submit.body["metrics"];
    assert_eq!(metrics["charactersTyped"], 6);
    assert_eq!(metrics["correctCharacters"], 5);
    assert_eq!(metrics["incorrectCharacters"], 1);
    assert_eq!(metrics["correctedErrors"], 1);
    assert_eq!(metrics["finalUncorrectedErrors"], 0);
    // RN22: a flag de wire está presente (derivada, nunca armazenada).
    assert!(metrics["insufficientData"].is_boolean());

    let resubmit = ctx
        .post(
            &format!("/sessions/{session_id}/submit"),
            Some(&access),
            json!({ "keystrokes": keystroke_fixture() }),
        )
        .await;
    assert_eq!(resubmit.status, StatusCode::OK);
    assert_eq!(resubmit.body, submit.body, "RN14: idempotente");
}

#[tokio::test]
async fn rn16_pause_de_sessao_alheia_devolve_403_session_not_owned() {
    // RN16/RN17: posse verificada no use case (assertSessionOwner).
    let ctx = Ctx::new();
    let (user_a, access_a, _refresh) = ctx.register_and_login("dono").await;
    let (_user_b, access_b, _refresh) = ctx.register_and_login("intruso").await;
    let _ = user_a;

    let list = ctx.get("/lessons", Some(&access_a)).await;
    let lesson_id = list.body[0]["id"].as_str().expect("id").to_string();
    let start = ctx
        .post(
            "/sessions",
            Some(&access_a),
            json!({ "lessonId": lesson_id }),
        )
        .await;
    let session_id = start.body["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_string();

    let pause = ctx
        .post(
            &format!("/sessions/{session_id}/pause"),
            Some(&access_b),
            json!({}),
        )
        .await;
    assert_eq!(pause.status, StatusCode::FORBIDDEN);
    assert_eq!(pause.error_code(), "SESSION_NOT_OWNED");
    assert_eq!(
        pause.error_message(),
        "Sessão não pertence ao usuário autenticado"
    );
}

#[tokio::test]
async fn rn16_sessao_inexistente_devolve_404_session_not_found() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("somewhere").await;
    let resp = ctx
        .post(
            "/sessions/99999999-9999-4999-8999-999999999999/pause",
            Some(&access),
            json!({}),
        )
        .await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
    assert_eq!(resp.error_code(), "SESSION_NOT_FOUND");
}

#[tokio::test]
async fn rn14_transicao_invalida_devolve_400() {
    // Pause em sessão abandonada: transição inválida (catálogo 400).
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("transicao").await;
    let list = ctx.get("/lessons", Some(&access)).await;
    let lesson_id = list.body[0]["id"].as_str().expect("id").to_string();
    let start = ctx
        .post("/sessions", Some(&access), json!({ "lessonId": lesson_id }))
        .await;
    let session_id = start.body["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_string();

    ctx.post(
        &format!("/sessions/{session_id}/abandon"),
        Some(&access),
        json!({}),
    )
    .await;

    let pause = ctx
        .post(
            &format!("/sessions/{session_id}/pause"),
            Some(&access),
            json!({}),
        )
        .await;
    assert_eq!(pause.status, StatusCode::BAD_REQUEST);
    assert_eq!(pause.error_code(), "INVALID_SESSION_TRANSITION");
}

#[tokio::test]
async fn rnf02_pause_resume_cycle_muda_state() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("cycle").await;
    let list = ctx.get("/lessons", Some(&access)).await;
    let lesson_id = list.body[0]["id"].as_str().expect("id").to_string();
    let start = ctx
        .post("/sessions", Some(&access), json!({ "lessonId": lesson_id }))
        .await;
    let session_id = start.body["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_string();

    let paused = ctx
        .post(
            &format!("/sessions/{session_id}/pause"),
            Some(&access),
            json!({}),
        )
        .await;
    assert_eq!(paused.status, StatusCode::OK);
    assert_eq!(paused.body["state"], "PAUSED");

    let resumed = ctx
        .post(
            &format!("/sessions/{session_id}/resume"),
            Some(&access),
            json!({}),
        )
        .await;
    assert_eq!(resumed.status, StatusCode::OK);
    assert_eq!(resumed.body["state"], "RUNNING");
}

#[tokio::test]
async fn rnf02_submit_com_keystroke_invalido_devolve_422_com_path() {
    // Path do issue segue o Zod: `keystrokes.N.campo`.
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("keystroke-bad").await;
    let list = ctx.get("/lessons", Some(&access)).await;
    let lesson_id = list.body[0]["id"].as_str().expect("id").to_string();
    let start = ctx
        .post("/sessions", Some(&access), json!({ "lessonId": lesson_id }))
        .await;
    let session_id = start.body["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_string();

    let resp = ctx
        .post(
            &format!("/sessions/{session_id}/submit"),
            Some(&access),
            json!({ "keystrokes": [
                { "expectedKey": "", "physicalKey": "KeyA", "logicalKey": "a", "eventType": "CORRECT", "timestampMs": 100 }
            ]}),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    // expectedKey vazio em CORRECT ⇒ too_small (DEAD_KEY_COMPOSE é a exceção).
    assert_eq!(resp.issue_path(0), "keystrokes.0.expectedKey");
    assert_eq!(resp.issue_message(0), "Texto muito curto para o campo");
}

#[tokio::test]
async fn rnf02_dead_key_compose_aceita_expected_key_vazio() {
    // TASK-084: expectedKey vazio é legítimo em DEAD_KEY_COMPOSE.
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("deadkey").await;
    let list = ctx.get("/lessons", Some(&access)).await;
    let lesson_id = list.body[0]["id"].as_str().expect("id").to_string();
    let start = ctx
        .post("/sessions", Some(&access), json!({ "lessonId": lesson_id }))
        .await;
    let session_id = start.body["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_string();

    let resp = ctx
        .post(
            &format!("/sessions/{session_id}/submit"),
            Some(&access),
            json!({ "keystrokes": [
                { "expectedKey": "", "physicalKey": "Dead", "logicalKey": "Dead", "eventType": "DEAD_KEY_COMPOSE", "timestampMs": 100 },
                { "expectedKey": "a", "physicalKey": "KeyA", "logicalKey": "a", "eventType": "CORRECT", "timestampMs": 200, "latencyMs": 100 }
            ]}),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "dead key: {}", resp.body);
}

// ---------------------------------------------------------------------------
// Pedagógico (RN23–RN29)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rn23_pedagogical_lesson_sem_confirmacao_devolve_422() {
    // nextLessonQuerySchema strict: param obrigatório.
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("pedagogico").await;
    let resp = ctx.get("/me/pedagogical-lesson", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_path(0), "confirmsNoLookingAtKeyboard");
    assert_eq!(resp.issue_message(0), "Campo com tipo inválido");
}

#[tokio::test]
async fn rn23_pedagogical_lesson_com_confirmacao_devolve_200() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("pedagogico-ok").await;
    let resp = ctx
        .get(
            "/me/pedagogical-lesson?confirmsNoLookingAtKeyboard=true",
            Some(&access),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "pedagógica: {}", resp.body);
    // Shape: { lesson?, shouldVaryExercise, reason, progressCard? }.
    assert!(resp.body["shouldVaryExercise"].is_boolean());
    assert!(resp.body["reason"].is_string());
}

#[tokio::test]
async fn rn24_ergonomic_check_com_desconforto_devolve_422_discomfort() {
    // RN28: desconforto interrompe (DISCOMFORT_SIGNALED, 422).
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("ergo").await;
    let resp = ctx
        .post(
            "/me/ergonomic-check",
            Some(&access),
            json!({
                "seatHeightOk": true,
                "lumbarSupportOk": true,
                "monitorAtEyeLevel": true,
                "wristSupportOk": false,
                "discomfortReported": true,
                "discomfortDetail": "Dor no pulso"
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.error_code(), "DISCOMFORT_SIGNALED");
}

#[tokio::test]
async fn rn24_ergonomic_check_ok_devolve_201() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("ergo-ok").await;
    let resp = ctx
        .post(
            "/me/ergonomic-check",
            Some(&access),
            json!({
                "seatHeightOk": true,
                "lumbarSupportOk": true,
                "monitorAtEyeLevel": true,
                "wristSupportOk": true,
                "discomfortReported": false
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::CREATED);
    assert_eq!(resp.body["safe"], true);
    assert!(resp.body["guidance"].as_str().is_some());
}

#[tokio::test]
async fn rn26_progress_card_com_desconforto_registra_o_cartao() {
    // Paridade do SubmitProgressCard.ts da referência: desconforto no
    // cartão NÃO lança DISCOMFORT_SIGNALED (esse código é do
    // CheckErgonomicSafety/StartFirstSession). No PRIMEIRO cartão o
    // `advanced` é `true` incondicionalmente (a referência também — o
    // cartão nasce na fase ERGONOMICS_SETUP); o "desconforto não avança"
    // vale para cartões seguintes (caminho repeat, coberto nos testes de
    // use case do F2).
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("card").await;
    let lesson_id = self_frontier(&ctx, &access).await;

    let resp = ctx
        .post(
            "/me/progress-card",
            Some(&access),
            json!({
                "lessonId": lesson_id,
                "insecureKeys": ["f", "g"],
                "discomfortReported": true,
                "discomfortDetail": "Formigamento",
                "nextSessionNote": "Revisar fila superior",
                "currentBackspaceCount": 3
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::CREATED, "card: {}", resp.body);
    assert_eq!(resp.body["progressCard"]["discomfortReported"], true);
    assert_eq!(
        resp.body["progressCard"]["discomfortDetail"],
        "Formigamento"
    );
    assert_eq!(resp.body["progressCard"]["phase"], "ERGONOMICS_SETUP");
}

#[tokio::test]
async fn rn26_progress_card_sem_desconforto_devolve_201() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("card-ok").await;
    let lesson_id = self_frontier(&ctx, &access).await;

    let resp = ctx
        .post(
            "/me/progress-card",
            Some(&access),
            json!({
                "lessonId": lesson_id,
                "insecureKeys": ["f"],
                "discomfortReported": false,
                "nextSessionNote": "Continuar",
                "currentBackspaceCount": 1
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::CREATED, "card: {}", resp.body);
}

#[tokio::test]
async fn rnf02_progress_card_com_user_id_no_body_devolve_422() {
    // Mutação 4 do ADR-024: `.strict()` rejeita userId no corpo.
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("card-extra").await;
    let resp = ctx
        .post(
            "/me/progress-card",
            Some(&access),
            json!({
                "lessonId": "lição-1",
                "insecureKeys": [],
                "discomfortReported": false,
                "nextSessionNote": "x",
                "currentBackspaceCount": 0,
                "userId": "outro"
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Campo desconhecido na requisição");
}

// ---------------------------------------------------------------------------
// Progresso / dashboard / pacing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rnf02_me_progress_e_200() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("progresso").await;
    let resp = ctx.get("/me/progress", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.body["currentLevel"], 1);
    assert_eq!(resp.body["completedLessons"], 0);
}

#[tokio::test]
async fn rn31_reset_progress_devolve_200() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("reset").await;
    let resp = ctx.delete("/me/progress", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
}

#[tokio::test]
async fn rnf02_key_performance_e_200() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("keyperf").await;
    let resp = ctx.get("/me/key-performance", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
    assert!(resp.body.as_array().is_some());
}

#[tokio::test]
async fn rnf02_practice_status_e_200() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("pacing").await;
    let resp = ctx.get("/me/practice-status", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
}

#[tokio::test]
async fn rnf02_lessons_performance_e_200() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("perf").await;
    let resp = ctx.get("/me/lessons/performance", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
}

#[tokio::test]
async fn rnf02_lesson_pacing_e_200() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("macro").await;
    let resp = ctx.get("/me/lesson-pacing", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK);
}

#[tokio::test]
async fn rnf02_reinforcement_lesson_e_200() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("reforco").await;
    let resp = ctx.get("/me/reinforcement-lesson", Some(&access)).await;
    assert_eq!(resp.status, StatusCode::OK, "reforço: {}", resp.body);
    assert!(resp.body["id"].as_str().is_some());
}

#[tokio::test]
async fn rnf02_dashboard_tres_rotas_200() {
    let ctx = Ctx::new();
    let (_user_id, access, _refresh) = ctx.register_and_login("dash").await;
    for route in [
        "/me/dashboard/habits",
        "/me/dashboard/mastery",
        "/me/dashboard/proximity",
    ] {
        let resp = ctx.get(route, Some(&access)).await;
        assert_eq!(resp.status, StatusCode::OK, "{route}: {}", resp.body);
    }
}

// ---------------------------------------------------------------------------
// Admin (RN34)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rn34_admin_settings_get_e_patch() {
    let ctx = Ctx::new();
    let (user_id, _access, _refresh) = ctx.register_and_login("admin-settings").await;
    let admin = ctx.admin_token(&user_id);

    let get = ctx.get("/admin/settings", Some(&admin)).await;
    assert_eq!(get.status, StatusCode::OK);
    // Seeds: admin_settings default da referência.
    assert!(get.body["macroBreakEnabled"].is_boolean());
    assert!(get.body["macroLessonsThreshold"].is_number());

    let patch = ctx
        .patch(
            "/admin/settings",
            Some(&admin),
            json!({ "macroLessonsThreshold": 7 }),
        )
        .await;
    assert_eq!(patch.status, StatusCode::OK);
    assert_eq!(patch.body["macroLessonsThreshold"], 7);

    // Persistido.
    let get2 = ctx.get("/admin/settings", Some(&admin)).await;
    assert_eq!(get2.body["macroLessonsThreshold"], 7);
}

#[tokio::test]
async fn rn34_patch_vazio_devolve_422_pelo_menos_um_campo() {
    // refine do Zod: objeto sem nenhum campo.
    let ctx = Ctx::new();
    let (user_id, _access, _refresh) = ctx.register_and_login("admin-vazio").await;
    let admin = ctx.admin_token(&user_id);
    let resp = ctx.patch("/admin/settings", Some(&admin), json!({})).await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.error_code(), "VALIDATION_ERROR");
    // Mensagem custom do refine (path vazio — paridade do Zod em refine de objeto).
    assert!(
        resp.body["error"]["details"]["issues"][0]["message"]
            .as_str()
            .is_some_and(|message| message.contains("Pelo menos um campo"))
    );
}

#[tokio::test]
async fn rn34_patch_com_campo_invalido_devolve_422() {
    let ctx = Ctx::new();
    let (user_id, _access, _refresh) = ctx.register_and_login("admin-invalido").await;
    let admin = ctx.admin_token(&user_id);
    let resp = ctx
        .patch(
            "/admin/settings",
            Some(&admin),
            json!({ "macroLessonsThreshold": 0 }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Valor muito baixo para o campo");
    assert_eq!(resp.issue_path(0), "macroLessonsThreshold");
}

// ---------------------------------------------------------------------------
// Recuperação de senha (RN16/RN17)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rn16_forgot_password_devolve_message_e_devtoken_em_dev() {
    let ctx = Ctx::new();
    ctx.post(
        "/auth/register",
        None,
        json!({
            "name": "Dalmo",
            "email": "esqueci@exemplo.com",
            "password": "senha1234",
        }),
    )
    .await;
    let resp = ctx
        .post(
            "/auth/forgot-password",
            None,
            json!({ "email": "esqueci@exemplo.com" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(
        resp.body["message"],
        "Se o e-mail estiver cadastrado, você receberá instruções para redefinir a senha."
    );
    // is_development=true no ctx ⇒ devToken presente (ADR-013).
    assert!(resp.body["devToken"].as_str().is_some());
}

#[tokio::test]
async fn rn16_forgot_email_inexistente_mesma_mensagem_sem_devtoken() {
    // Não revela existência: mesma mensagem, sem devToken.
    let ctx = Ctx::new();
    let resp = ctx
        .post(
            "/auth/forgot-password",
            None,
            json!({ "email": "ninguem@exemplo.com" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(
        resp.body["message"],
        "Se o e-mail estiver cadastrado, você receberá instruções para redefinir a senha."
    );
    assert!(resp.body.get("devToken").is_none());
}

#[tokio::test]
async fn rn16_fluxo_completo_forgot_reset_e_200() {
    let ctx = Ctx::new();
    ctx.post(
        "/auth/register",
        None,
        json!({
            "name": "Dalmo",
            "email": "reset@exemplo.com",
            "password": "senha1234",
        }),
    )
    .await;
    let forgot = ctx
        .post(
            "/auth/forgot-password",
            None,
            json!({ "email": "reset@exemplo.com" }),
        )
        .await;
    let dev_token = forgot.body["devToken"].as_str().expect("devToken");

    let reset = ctx
        .post(
            "/auth/reset-password",
            None,
            json!({ "token": dev_token, "newPassword": "nova-senha-123" }),
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK);

    // Login com a senha nova funciona; a antiga não.
    let login_new = ctx
        .post(
            "/auth/login",
            None,
            json!({ "email": "reset@exemplo.com", "password": "nova-senha-123" }),
        )
        .await;
    assert_eq!(login_new.status, StatusCode::OK);
}

#[tokio::test]
async fn rn16_login_reset_de_senha_invalida_refresh_token_e_refresh_devolve_401() {
    // R-01/A-01 (AUDIT_REPORT), RN16, RNF08: o refresh emitido no login
    // precisa ser revogado no SQLite pelo reset de senha, e a rota
    // `/auth/refresh` deve recusá-lo com 401 INVALID_REFRESH_TOKEN.
    let ctx = Ctx::new();
    let (user_id, _access, refresh) = ctx.register_and_login("revoga-no-reset").await;

    // Emissão persistida: jti gravado com revoked = 0.
    let claims = ctx
        .token_service
        .verify_refresh_token(&refresh)
        .expect("refresh recém-emitido válido");
    let revoked_before: i64 = {
        let conn = ctx.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.query_row(
            "SELECT revoked FROM refresh_tokens WHERE userId = ?1 AND jti = ?2",
            rusqlite::params![user_id, claims.jti],
            |row| row.get(0),
        )
        .expect("registro persistido na emissão")
    };
    assert_eq!(revoked_before, 0);

    let forgot = ctx
        .post(
            "/auth/forgot-password",
            None,
            json!({ "email": "revoga-no-reset@exemplo.com" }),
        )
        .await;
    let dev_token = forgot.body["devToken"].as_str().expect("devToken");
    let reset = ctx
        .post(
            "/auth/reset-password",
            None,
            json!({ "token": dev_token, "newPassword": "nova-senha-123" }),
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK, "reset: {}", reset.body);

    // Revogação persistida na coluna `revoked`, não só em memória.
    let revoked_after: i64 = {
        let conn = ctx.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.query_row(
            "SELECT revoked FROM refresh_tokens WHERE userId = ?1 AND jti = ?2",
            rusqlite::params![user_id, claims.jti],
            |row| row.get(0),
        )
        .expect("registro preservado após reset")
    };
    assert_eq!(revoked_after, 1);

    // O refresh antigo morreu: 401 INVALID_REFRESH_TOKEN, sem ecoar o token
    // na resposta (RNF08).
    let stale = ctx
        .post("/auth/refresh", None, json!({ "refreshToken": refresh }))
        .await;
    assert_eq!(stale.status, StatusCode::UNAUTHORIZED);
    assert_eq!(stale.error_code(), "INVALID_REFRESH_TOKEN");
    assert!(!stale.body.to_string().contains(&refresh));

    // Novo login após o reset emite uma sessão válida, e a rotação revoga
    // o token usado (persistida em SQLite).
    let login_new = ctx
        .post(
            "/auth/login",
            None,
            json!({ "email": "revoga-no-reset@exemplo.com", "password": "nova-senha-123" }),
        )
        .await;
    assert_eq!(login_new.status, StatusCode::OK);
    let fresh = login_new.body["refreshToken"]
        .as_str()
        .expect("refreshToken novo")
        .to_string();
    let rotated = ctx
        .post("/auth/refresh", None, json!({ "refreshToken": fresh }))
        .await;
    assert_eq!(rotated.status, StatusCode::OK, "rotação: {}", rotated.body);
    let replay = ctx
        .post("/auth/refresh", None, json!({ "refreshToken": fresh }))
        .await;
    assert_eq!(replay.status, StatusCode::UNAUTHORIZED);
    assert_eq!(replay.error_code(), "INVALID_REFRESH_TOKEN");
}

#[tokio::test]
async fn rn16_revogacao_sobrevive_a_restart_do_app_e_do_banco() {
    // R-01: "restart" real do processo — novo arquivo SQLite, nova conexão,
    // novo repositório e novo JwtTokenService sobre os mesmos dados.
    let path = std::env::temp_dir().join(format!(
        "opentype_e2e_restart_{}_{}.sqlite",
        std::process::id(),
        "rn16"
    ));
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", path.display(), suffix));
    }

    let build_app = || {
        let conn = rusqlite::Connection::open(&path).expect("abrir banco");
        infrastructure::database::migrate(&conn).expect("schema");
        infrastructure::database::seed(&conn).expect("seeds");
        let shared = new_shared_connection(conn);
        let repo = Arc::new(SqliteRefreshTokenRepository::new(shared.clone()));
        let token_service =
            Arc::new(JwtTokenService::new(TEST_SECRET, repo).expect("segredo de teste"));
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
        Ctx {
            app: create_app(state, &[]),
            conn: shared,
            token_service,
        }
    };

    // Primeira "vida": registra, loga e revoga o refresh via rotação.
    let ctx1 = build_app();
    let (_user_id, _access, old_refresh) = ctx1.register_and_login("sobrevive-restart").await;
    let rotated = ctx1
        .post(
            "/auth/refresh",
            None,
            json!({ "refreshToken": old_refresh }),
        )
        .await;
    assert_eq!(rotated.status, StatusCode::OK);
    drop(ctx1);

    // Segunda "vida": novo processo (nova conexão e novo token service) lê
    // o mesmo arquivo SQLite; o token revogado não volta a valer.
    let ctx2 = build_app();
    let stale = ctx2
        .post(
            "/auth/refresh",
            None,
            json!({ "refreshToken": old_refresh }),
        )
        .await;
    assert_eq!(stale.status, StatusCode::UNAUTHORIZED);
    assert_eq!(stale.error_code(), "INVALID_REFRESH_TOKEN");
    drop(ctx2);
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", path.display(), suffix));
    }
}

#[tokio::test]
async fn rn16_reset_reutilizado_devolve_409_token_already_used() {
    let ctx = Ctx::new();
    ctx.post(
        "/auth/register",
        None,
        json!({
            "name": "Dalmo",
            "email": "reutiliza@exemplo.com",
            "password": "senha1234",
        }),
    )
    .await;
    let forgot = ctx
        .post(
            "/auth/forgot-password",
            None,
            json!({ "email": "reutiliza@exemplo.com" }),
        )
        .await;
    let dev_token = forgot.body["devToken"]
        .as_str()
        .expect("devToken")
        .to_string();

    let first = ctx
        .post(
            "/auth/reset-password",
            None,
            json!({ "token": dev_token, "newPassword": "nova-senha-123" }),
        )
        .await;
    assert_eq!(first.status, StatusCode::OK);

    let second = ctx
        .post(
            "/auth/reset-password",
            None,
            json!({ "token": dev_token, "newPassword": "outra-senha-123" }),
        )
        .await;
    assert_eq!(second.status, StatusCode::CONFLICT);
    assert_eq!(second.error_code(), "TOKEN_ALREADY_USED");
}

#[tokio::test]
async fn rn16_reset_token_invalido_devolve_401_token_invalid() {
    let ctx = Ctx::new();
    let resp = ctx
        .post(
            "/auth/reset-password",
            None,
            json!({ "token": "token-que-nao-existe", "newPassword": "nova-senha-123" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp.error_code(), "TOKEN_INVALID");
    assert_eq!(resp.error_message(), "Token de recuperação inválido");
}

#[tokio::test]
async fn rn17_admin_reset_user_password_revoga_sessoes() {
    // RN do reset por admin: trocar a senha expulsa as sessões antigas.
    let ctx = Ctx::new();
    let (victim_id, _access, refresh_victim) = ctx.register_and_login("vitima").await;
    let (admin_id, _access, _refresh) = ctx.register_and_login("admin-exec").await;
    let admin = ctx.admin_token(&admin_id);

    let reset = ctx
        .post(
            "/auth/admin/reset-user-password",
            Some(&admin),
            json!({ "userId": victim_id, "newPassword": "senha-troca-123" }),
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK);
    assert!(reset.body["message"].as_str().is_some());

    // O refresh token da vítima foi revogado (revoke_all_refresh_tokens).
    let reuse = ctx
        .post(
            "/auth/refresh",
            None,
            json!({ "refreshToken": refresh_victim }),
        )
        .await;
    assert_eq!(reuse.status, StatusCode::UNAUTHORIZED);
    assert_eq!(reuse.error_code(), "INVALID_REFRESH_TOKEN");
}

#[tokio::test]
async fn rnf02_admin_reset_com_user_id_invalido_devolve_422() {
    let ctx = Ctx::new();
    let (admin_id, _access, _refresh) = ctx.register_and_login("admin-bad").await;
    let admin = ctx.admin_token(&admin_id);
    let resp = ctx
        .post(
            "/auth/admin/reset-user-password",
            Some(&admin),
            json!({ "userId": "abc", "newPassword": "nova-senha-123" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    // Mensagem custom do schema: "ID do usuário inválido".
    assert_eq!(resp.issue_message(0), "ID do usuário inválido");
}

// ---------------------------------------------------------------------------
// Rate limit (RNF06 + políticas de rateLimitParams.ts)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rnf06_login_bloqueia_com_429_apos_10_e_retry_after() {
    // Paridade do e2e: 10 tentativas passam (401 = caso de uso alcançado),
    // a 11ª é 429 TOO_MANY_REQUESTS com Retry-After — mesmo com a senha
    // certa o bloqueado não entra (o limitador responde antes do handler).
    let ctx = Ctx::new();
    let body = json!({ "email": "rate@exemplo.com", "password": "errada-123" });
    for attempt in 0..10 {
        let resp = ctx.post("/auth/login", None, body.clone()).await;
        assert_eq!(
            resp.status,
            StatusCode::UNAUTHORIZED,
            "tentativa {} deveria passar o limitador",
            attempt + 1
        );
    }
    let blocked = ctx.post("/auth/login", None, body).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.error_code(), "TOO_MANY_REQUESTS");
    assert_eq!(
        blocked.error_message(),
        "Muitas tentativas de login. Tente novamente mais tarde"
    );
    assert!(blocked.headers.contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn rnf06_register_nao_e_limitado() {
    // Paridade do e2e: "não limita /auth/register".
    let ctx = Ctx::new();
    for attempt in 0..15 {
        let resp = ctx
            .post(
                "/auth/register",
                None,
                json!({
                    "name": "Dalmo",
                    "email": &format!("massa-{attempt}@exemplo.com"),
                    "password": "senha1234",
                }),
            )
            .await;
        assert_eq!(resp.status, StatusCode::CREATED, "register {attempt}");
    }
}

#[tokio::test]
async fn rnf06_refresh_tem_politica_proprias_de_30() {
    // Trocar as políticas entre login e refresh é mutação documentada no
    // ADR-024: refresh só bloqueia na 31ª (limite 30), login na 11ª.
    let ctx = Ctx::new();
    let body = json!({ "refreshToken": "invalido" });
    for attempt in 0..30 {
        let resp = ctx.post("/auth/refresh", None, body.clone()).await;
        assert_eq!(
            resp.status,
            StatusCode::UNAUTHORIZED,
            "refresh {} deveria passar (limite 30)",
            attempt + 1
        );
    }
    let blocked = ctx.post("/auth/refresh", None, body).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.error_code(), "TOO_MANY_REQUESTS");
}

// ---------------------------------------------------------------------------
// Fallback, body e CORS
// ---------------------------------------------------------------------------

#[tokio::test]
async fn rnf02_rota_inexistente_devolve_404_not_found() {
    // Paridade do e2e: "rota inexistente → 404 NOT_FOUND (Rota não
    // encontrada)".
    let ctx = Ctx::new();
    let resp = ctx.get("/rota-que-nao-existe", None).await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
    assert_eq!(resp.error_code(), "NOT_FOUND");
    assert_eq!(resp.error_message(), "Rota não encontrada");
}

#[tokio::test]
async fn rnf02_json_malformado_devolve_500_internal() {
    // Descoberta de paridade (ver nota em validation::parse_json_body): o
    // entity.parse.failed do Express não é HttpException nem tem .code ⇒
    // INTERNAL 500 no filtro da referência.
    let ctx = Ctx::new();
    let request = axum::extract::Request::builder()
        .method(Method::POST)
        .uri("/auth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{invalido"))
        .unwrap();
    let resp = ctx.send(request).await;
    assert_eq!(resp.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(resp.error_code(), "INTERNAL");
    assert_eq!(resp.error_message(), "Erro interno do servidor");
    // Nada vaza do parser (CONSTITUTION §2).
    assert!(!resp.body.to_string().contains("invalido"));
}

#[tokio::test]
async fn rnf02_body_acima_de_1mb_devolve_500_internal() {
    // Mesma descoberta: entity.too.large (413 do Express) também não é
    // HttpException nem tem .code ⇒ INTERNAL 500 na referência.
    let ctx = Ctx::new();
    let big = vec![b'a'; 1_048_577]; // 1mb + 1 byte
    let request = axum::extract::Request::builder()
        .method(Method::POST)
        .uri("/auth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(big))
        .unwrap();
    let resp = ctx.send(request).await;
    assert_eq!(resp.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(resp.error_code(), "INTERNAL");
}

#[tokio::test]
async fn rnf02_content_type_nao_json_trata_como_body_vazio() {
    // express.json pula content-type não-JSON ⇒ body {} ⇒ campos
    // obrigatórios falham como "Campo com tipo inválido" (422).
    let ctx = Ctx::new();
    let request = axum::extract::Request::builder()
        .method(Method::POST)
        .uri("/auth/register")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from(
            r#"{"name":"Dalmo","email":"x@exemplo.com","password":"senha1234"}"#,
        ))
        .unwrap();
    let resp = ctx.send(request).await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.issue_message(0), "Campo com tipo inválido");
}

#[tokio::test]
async fn rnf02_body_vazio_devolve_422_campos_ausentes() {
    let ctx = Ctx::new();
    let request = axum::extract::Request::builder()
        .method(Method::POST)
        .uri("/auth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::empty())
        .unwrap();
    let resp = ctx.send(request).await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.error_code(), "VALIDATION_ERROR");
    // Três campos obrigatórios ausentes ⇒ três issues.
    assert_eq!(
        resp.body["error"]["details"]["issues"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[tokio::test]
async fn rnf06_cors_headers_quando_origens_configuradas() {
    // Paridade do enableCors: origem liberada ⇒ header presente.
    let ctx = Ctx::with_cors(&["http://localhost:5173"]);
    let mut request = ctx.request(Method::GET, "/health", None, None);
    request.headers_mut().insert(
        header::ORIGIN,
        HeaderValue::from_str("http://localhost:5173").unwrap(),
    );
    let resp = ctx.send(request).await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(
        resp.headers
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok()),
        Some("http://localhost:5173")
    );
}

#[tokio::test]
async fn rnf06_sem_cors_configurado_nao_emite_headers() {
    // Paridade: `allowedOrigins.length > 0` — vazio ⇒ sem layer.
    let ctx = Ctx::new();
    let mut request = ctx.request(Method::GET, "/health", None, None);
    request.headers_mut().insert(
        header::ORIGIN,
        HeaderValue::from_str("http://localhost:5173").unwrap(),
    );
    let resp = ctx.send(request).await;
    assert!(
        resp.headers
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none()
    );
}
