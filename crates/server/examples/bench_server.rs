//! Bench server (F5.3/F5.4) — sobe **o app de produção** (`build_state` +
//! `create_app`, o mesmo grafo do `main.rs`) sobre um banco temporário
//! semeado, imprime `BASE_URL` em stdout e serve até receber `quit` no
//! stdin. O driver Node (`bench/submit.mjs`, `bench/dashboard.mjs`)
//! orquestra login/submit frio + autocannon contra essa URL.
//!
//! Mesma metodologia do `docs/BENCH_ENV.md` + `bench/benchHarness.ts` da
//! referência: mesmo `BENCH_LESSON_ID`, mesmas métricas de seed
//! (`charactersTyped: 60 … averageLatencyMs: 105`), mesmos keystrokes
//! (`buildKeystrokes`: a,s,d,f,j,k,l; `timestampMs = 100 + i*12`;
//! `latencyMs = 90/120` alternado), mesmas 500 sessões a cada hora.
//!
//! Diferença deliberada da referência: ela registra o usuário via HTTP e
//! semeia com o `userId` devolvido; aqui o usuário do bench é **pré-criado
//! no seed** (hash bcrypt em runtime — nenhum segredo versionado) para o
//! exemplo não precisar de um protocolo IPC de seed. Os endpoints medidos
//! (submit/dashboard) são idênticos.
//!
//! Uso: `cargo run --release -p server --example bench_server -- --db <path>
//! [--seed-sessions N] [--seed-aggregates N]`.

use std::io::Write;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::serve;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use application::ports::{PasswordHasher, TokenService, TransactionalTokenService};
use application::use_cases::dashboard::shift_local_date;
use domain::value_objects::{SessionId, Timezone};
use infrastructure::auth::{BcryptPasswordHasher, JwtTokenService};
use infrastructure::ngrams::InMemoryNGramRepository;
use infrastructure::repositories::new_shared_connection;
use server::composition::build_state;
use server::create_app;

/// Mesma lição benchmark do `benchHarness.ts` da referência.
const BENCH_LESSON_ID: &str = "10000000-0000-4000-8000-000000000001";
const BENCH_EMAIL: &str = "bench@email.com";
const BENCH_PASSWORD: &str = "senha1234";
/// Placeholder só de bench — nunca é segredo real; o driver pode sobrescrever
/// via `JWT_SECRET` (o server assina e verifica com o mesmo segredo).
const BENCH_SECRET: &str = "opentype-bench-secret-placeholder-32b!";
/// As 7 letras do `buildKeystrokes` da referência.
const LETTERS: [&str; 7] = ["a", "s", "d", "f", "j", "k", "l"];

#[tokio::main]
async fn main() {
    let options = Options::from_args();

    // 1. Banco: `open` migra + semeia as 107 lições (idempotente).
    let connection =
        infrastructure::database::open(Path::new(&options.db_path)).expect("abrir banco");

    // 2. Seed do bench: lição, usuário (bcrypt em runtime), profile, e os
    //    dados opcionais (sessões para o submit; agregados para o dashboard).
    insert_bench_lesson(&connection);
    let user_id = SessionId::generate().value().to_string();
    let password_hash = BcryptPasswordHasher
        .hash(BENCH_PASSWORD)
        .expect("bcrypt do bench");
    insert_bench_user(&connection, &user_id, &password_hash);
    if options.seed_sessions > 0 {
        insert_completed_sessions(&connection, &user_id, options.seed_sessions);
    }
    if options.seed_aggregates > 0 {
        insert_daily_aggregates(&connection, &user_id, options.seed_aggregates);
    }

    // 3. App de produção (mesmo grafo do main.rs).
    let shared = new_shared_connection(connection);
    let secret = std::env::var("JWT_SECRET").unwrap_or_else(|_| BENCH_SECRET.to_string());
    let refresh_repo = Arc::new(
        infrastructure::repositories::refresh_token::SqliteRefreshTokenRepository::new(
            shared.clone(),
        ),
    );
    let token_service =
        Arc::new(JwtTokenService::new(&secret, refresh_repo).expect("segredo do bench"));
    let token_service_as_dyn: Arc<dyn TokenService> = token_service.clone();
    let transactional_token_service_as_dyn: Arc<dyn TransactionalTokenService> = token_service;
    let n_gram_repository = Arc::new(InMemoryNGramRepository::new());
    let state = build_state(
        shared,
        token_service_as_dyn,
        transactional_token_service_as_dyn,
        true,
        n_gram_repository,
    );
    let app = create_app(state, &[]);

    // 4. Listen efêmero em 127.0.0.1 + anuncia a URL (o driver lê esta linha).
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind efêmero");
    let port = listener.local_addr().expect("local addr").port();
    println!("BASE_URL=http://127.0.0.1:{port}");
    std::io::stdout().flush().expect("flush stdout");

    // 5. Serve até o driver mandar `quit` (ou o stdin fechar — não pendura).
    serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        // stdin bloqueante numa thread de bloqueio (o tokio do server não
        // traz as features de io-util/io-stdin — não vale adicioná-las só
        // para o bench). EOF também dispara o shutdown (não pendura).
        let _ = tokio::task::spawn_blocking(|| {
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)
        })
        .await;
    })
    .await
    .expect("servir");
}

/// Argumentos de linha de comando do bench server.
struct Options {
    db_path: String,
    seed_sessions: usize,
    seed_aggregates: usize,
}

impl Options {
    fn from_args() -> Self {
        let mut db_path = None;
        let mut seed_sessions = 0;
        let mut seed_aggregates = 0;
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--db" => db_path = args.next(),
                "--seed-sessions" => {
                    seed_sessions = args.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                }
                "--seed-aggregates" => {
                    seed_aggregates = args.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                }
                other => {
                    eprintln!("arg desconhecido: {other}");
                    std::process::exit(2);
                }
            }
        }
        Self {
            db_path: db_path.expect("--db <path> é obrigatório"),
            seed_sessions,
            seed_aggregates,
        }
    }
}

/// A lição benchmark (mirror de `seedLesson` da referência).
fn insert_bench_lesson(conn: &rusqlite::Connection) {
    let target_keys = serde_json::to_string(&LETTERS).expect("targetKeys json");
    conn.execute(
        "INSERT OR IGNORE INTO lessons
            (id, level, title, content, targetKeys, difficulty, type, layout, pedagogicalPhase, lessonInPhase)
         VALUES (?1, 1, 'Lições benchmark', 'asdf jkl;', ?2, 'GUIDED', 'INTRODUCTION', 'ABNT2', NULL, NULL)",
        rusqlite::params![BENCH_LESSON_ID, target_keys],
    )
    .expect("lição benchmark");
}

/// O usuário do bench + profile (hash bcrypt computado em runtime — nenhum
/// segredo versionado).
fn insert_bench_user(conn: &rusqlite::Connection, user_id: &str, password_hash: &str) {
    let created_at = iso_from_millis(Utc::now().timestamp_millis());
    conn.execute(
        "INSERT INTO users (id, name, email, passwordHash, createdAt, role)
         VALUES (?1, 'Benchmark', ?2, ?3, ?4, 'user')",
        rusqlite::params![user_id, BENCH_EMAIL, password_hash, created_at],
    )
    .expect("usuário do bench");
    conn.execute(
        "INSERT INTO user_profiles (userId, activeLayout, currentLevel, timezone)
         VALUES (?1, 'ABNT2', 1, 'America/Sao_Paulo')",
        rusqlite::params![user_id],
    )
    .expect("profile do bench");
}

/// `buildKeystrokes(count)` da referência — CORRECT ciclando as 7 letras.
fn build_keystrokes(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            let logical = LETTERS[index % LETTERS.len()];
            json!({
                "expectedKey": logical,
                "typedKey": logical,
                "physicalKey": format!("Key{}", logical.to_uppercase()),
                "logicalKey": logical,
                "eventType": "CORRECT",
                "timestampMs": 100 + i64::try_from(index).expect("index cabe em i64") * 12,
                "latencyMs": if index % 2 == 0 { 90 } else { 120 },
                "composedCharacter": Value::Null,
            })
        })
        .collect()
}

/// As N sessões COMPLETED de `seedCompletedSessions` da referência — cada uma
/// uma hora antes da anterior, métricas fixas, 60 keystrokes.
fn insert_completed_sessions(conn: &rusqlite::Connection, user_id: &str, count: usize) {
    let metrics_text = json!({
        "charactersTyped": 60,
        "correctCharacters": 54,
        "incorrectCharacters": 6,
        "correctedErrors": 4,
        "finalUncorrectedErrors": 2,
        "accuracy": 54.0 / 60.0,
        "grossWpm": 42,
        "netWpm": 38,
        "activeDurationMs": 120_000,
        "averageLatencyMs": 105,
    })
    .to_string();
    let keystrokes_text = serde_json::to_string(&build_keystrokes(60)).expect("keystrokes json");

    let mut stmt = conn
        .prepare(
            "INSERT INTO typing_sessions
                (id, userId, lessonId, layout, state, startedAt, completedAt,
                 activeDurationMs, metrics, keystrokes, pausedAt, totalPausedDurationMs)
             VALUES (?1, ?2, ?3, 'ABNT2', 'COMPLETED', ?4, ?5, 120_000, ?6, ?7, NULL, 0)",
        )
        .expect("prepare sessões");
    let now_ms = Utc::now().timestamp_millis();
    for index in 0..count {
        let started_ms = now_ms - i64::try_from(index + 1).expect("cabe") * 3_600_000;
        stmt.execute(rusqlite::params![
            SessionId::generate().value(),
            user_id,
            BENCH_LESSON_ID,
            iso_from_millis(started_ms),
            iso_from_millis(started_ms + 120_000),
            metrics_text,
            keystrokes_text,
        ])
        .expect("sessão completed");
    }
}

/// Os N agregados diários (1 ano) para o dashboard — chaves de data no fuso
/// local do perfil (RN37), alinhadas com a janela de tendência do
/// `GetDashboardHabits`. O valor dos contadores é realista mas irrelevante
/// para a latência de leitura; o que importa são as 365 linhas.
fn insert_daily_aggregates(conn: &rusqlite::Connection, user_id: &str, count: usize) {
    let timezone = Timezone::create_default();
    let local_today = timezone.to_local_date_key(Utc::now());
    let keys_practiced = serde_json::to_string(&LETTERS).expect("keysPracticed json");

    let mut stmt = conn
        .prepare(
            "INSERT OR REPLACE INTO daily_metrics_aggregate
                (userId, layout, date, sessionsCompleted, totalActiveMs, totalGrossChars,
                 totalCorrectChars, totalErrors, totalLatencyMs, totalLatencySamples,
                 keysPracticed, keyCounts)
             VALUES (?1, 'ABNT2', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .expect("prepare agregados");
    for index in 0..count {
        let date = shift_local_date(&local_today, -(i64::try_from(index).expect("cabe")));
        let sessions = 1 + i64::try_from(index % 3).expect("cabe");
        let active_ms = 60_000 + (i64::try_from(index % 5).expect("cabe")) * 30_000;
        let gross_chars = 60 * sessions;
        let per_key = gross_chars / 7;
        let key_counts = json!({
            "a": per_key, "s": per_key, "d": per_key, "f": per_key,
            "j": per_key, "k": per_key, "l": per_key,
        })
        .to_string();
        stmt.execute(rusqlite::params![
            user_id,
            date,
            sessions,
            active_ms,
            gross_chars,
            54 * sessions,
            6 * sessions,
            105 * 60 * sessions,
            60 * sessions,
            keys_practiced,
            key_counts,
        ])
        .expect("agregado diário");
    }
}

/// `Date.prototype.toISOString()` do JS (`YYYY-MM-DDTHH:mm:ss.sssZ`).
fn iso_from_millis(millis: i64) -> String {
    DateTime::from_timestamp_millis(millis)
        .expect("timestamp válido")
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}
