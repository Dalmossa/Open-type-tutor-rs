//! Entry point fino — equivalente Rust de `main-nest.ts` da referência
//! (ADR-024): toda a montagem está em `server::composition` +
//! `server::create_app`; este arquivo só lê o ambiente, sobe o banco, monta
//! o app e faz o `listen`.
//!
//! Segredos: `JWT_SECRET` só por ambiente (nunca em argv/log); erros de
//! boot saem sem payload sensível (CONSTITUTION §2).

use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use axum::serve;
use infrastructure::auth::JwtTokenService;
use infrastructure::config::EnvConfig;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> ExitCode {
    // 1. Ambiente + logger (RUST_LOG > padrão dev/prod — infrastructure).
    let config = match EnvConfig::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("[server] Falha ao iniciar: {error}");
            return ExitCode::FAILURE;
        }
    };
    infrastructure::logger::init();

    // 2. Banco (WAL + migração + seed — `open` é idempotente; abrir o banco
    //    da referência é no-op, caminho de importação D1 preservado).
    let connection = match infrastructure::database::open(Path::new(&config.db_path)) {
        Ok(connection) => connection,
        Err(error) => {
            eprintln!("[server] Falha ao abrir o banco: {error}");
            return ExitCode::FAILURE;
        }
    };
    let shared = infrastructure::repositories::new_shared_connection(connection);

    // 3. Grafo de dependências (composition root único).
    let token_service = match JwtTokenService::from_env() {
        Ok(service) => service,
        Err(error) => {
            eprintln!("[server] Falha ao iniciar: {error}");
            return ExitCode::FAILURE;
        }
    };
    let is_development = std::env::var("NODE_ENV")
        .map(|value| value != "production")
        .unwrap_or(true);
    let n_gram_repository = Arc::new(infrastructure::ngrams::InMemoryNGramRepository::new());
    let state = server::composition::build_state(
        shared,
        Arc::new(token_service),
        is_development,
        n_gram_repository,
    );

    // 4. App + listen (ConnectInfo dá o IP ao rate limiter — paridade do
    //    `req.ip`).
    let app = server::create_app(state, &config.cors_origins);
    let address = format!("0.0.0.0:{}", config.port);
    let listener = match TcpListener::bind(&address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("[server] Falha ao ouvir em {address}: {error}");
            return ExitCode::FAILURE;
        }
    };

    tracing::info!(port = config.port, "OpenType Tutor ouvindo");
    let server = serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    );
    if let Err(error) = server.await {
        eprintln!("[server] Falha no servidor: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
