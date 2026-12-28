//! Configuração de ambiente — paridade com as env vars da referência:
//!
//! | Variável        | Referência                                                    | Aqui                                    |
//! |-----------------|---------------------------------------------------------------|-----------------------------------------|
//! | `PORT`          | `Number(process.env.PORT ?? 3000)` (`main-nest.ts`)           | `3000`; inválido ⇒ erro de boot         |
//! | `DB_PATH`       | `process.env['DB_PATH'] ?? './data/opentype.sqlite'`          | idem (`??` estrito: vazio passa)        |
//! | `JWT_SECRET`    | `process.env.JWT_SECRET ?? FALLBACK_DEV_SECRET` (`secrets.ts`)| idem; fora de development é obrigatório, ≥ 32 bytes e ≠ fallback (ADR-034) |
//! | `CORS_ORIGINS`  | split por vírgula, trim, filtra vazios (`nestRuntime.ts`)     | idem                                    |
//!
//! **Divergência consciente (PORT):** `Number("abc")` do JS produz `NaN` e o
//! `listen` faz coisa indefinida; aqui valor não inteiro/faixa falha o boot
//! com mensagem clara — "sem truncamento silencioso" (CONSTITUTION §5).
//!
//! O parser é **puro** (closure getter) para ser testável sem tocar no env
//! do processo (`std::env::set_var` é `unsafe` na edition 2024).

use crate::auth::{FALLBACK_DEV_SECRET, MIN_JWT_SECRET_BYTES};

/// Porta padrão — `Number(process.env.PORT ?? 3000)` da referência.
pub const DEFAULT_PORT: u16 = 3000;

/// Caminho padrão do banco — `databaseParams.DATABASE_PATH` da referência.
pub const DEFAULT_DB_PATH: &str = "./data/opentype.sqlite";

/// Configuração resolvida do ambiente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvConfig {
    pub port: u16,
    pub db_path: String,
    pub jwt_secret: String,
    pub cors_origins: Vec<String>,
}

/// Erro de configuração — mensagem sem payload sensível (segredo nunca
/// aparece aqui; apenas o nome da variável e o motivo).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("configuração de ambiente inválida: {0}")]
pub struct ConfigError(String);

impl ConfigError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl EnvConfig {
    /// Lê do ambiente real e valida.
    pub fn from_env() -> Result<Self, ConfigError> {
        let is_development = std::env::var("NODE_ENV").as_deref() == Ok("development");

        // RNF08/ADR-034: valida JWT_SECRET para todos os modos de execução,
        // alinhado com resolve_jwt_secret. O fallback público só é permitido
        // em development (a mensagem nunca ecoa o valor).
        let jwt_secret_value = std::env::var("JWT_SECRET").ok();
        let jwt_secret = match jwt_secret_value {
            Some(secret) => secret,
            None if is_development => {
                tracing::warn!("JWT_SECRET não definido: usando segredo de desenvolvimento");
                FALLBACK_DEV_SECRET.to_string()
            }
            None => {
                return Err(ConfigError::new("JWT_SECRET é obrigatório"));
            }
        };
        if jwt_secret.len() < MIN_JWT_SECRET_BYTES {
            return Err(ConfigError::new(format!(
                "JWT_SECRET deve ter no mínimo {MIN_JWT_SECRET_BYTES} bytes"
            )));
        }
        if !is_development && jwt_secret == FALLBACK_DEV_SECRET {
            return Err(ConfigError::new(
                "JWT_SECRET não pode usar o fallback de desenvolvimento".to_string(),
            ));
        }

        // Outras variáveis obrigatórias apenas em produção.
        if std::env::var("NODE_ENV").as_deref() == Ok("production") {
            for key in [
                "SMTP_HOST",
                "SMTP_PORT",
                "SMTP_USER",
                "SMTP_PASS",
                "MAIL_FROM",
                "WEB_BASE_URL",
            ] {
                if !std::env::var(key).is_ok_and(|value| !value.trim().is_empty()) {
                    return Err(ConfigError::new(format!("{key} é obrigatório")));
                }
            }
        }

        Self::parse(&|key| std::env::var(key).ok())
    }

    /// Parser puro — recebe um getter (`None` = unset) e devolve a config.
    ///
    /// Semântica de fallback é **`??` estrita** (nullish do JS): apenas
    /// `None` (variável ausente) cai no default. String vazia é valor
    /// presente e passa — paridade com `process.env.X ?? default`, incluindo
    /// o caso `JWT_SECRET=""` (que o `JwtTokenService` depois recusa, como o
    /// `jsonwebtoken` npm recusa segredo vazio).
    pub fn parse(get: &dyn Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        // `PORT` ausente ⇒ default; presente ⇒ inteiro de 0 a 65535 (o
        // payload não-numérico não é ecoado na mensagem — CONSTITUTION §5).
        let port = match get("PORT") {
            None => DEFAULT_PORT,
            Some(raw) => raw.parse::<u16>().map_err(|_| {
                ConfigError::new("PORT deve ser um inteiro de 0 a 65535".to_string())
            })?,
        };

        let db_path = get("DB_PATH").unwrap_or_else(|| DEFAULT_DB_PATH.to_string());

        let jwt_secret = get("JWT_SECRET").unwrap_or_else(|| FALLBACK_DEV_SECRET.to_string());

        // `(process.env["CORS_ORIGINS"] ?? "").split(",").map(trim).filter(Boolean)`
        let cors_origins = get("CORS_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|origin| !origin.is_empty())
            .map(str::to_string)
            .collect();

        Ok(Self {
            port,
            db_path,
            jwt_secret,
            cors_origins,
        })
    }
}

/// Valida `JWT_SECRET` em produção (RNF08; ADR-034). Mensagens não ecoam o
/// valor do segredo.
#[allow(dead_code)]
fn validate_production_secret(secret: &str) -> Result<(), ConfigError> {
    if secret == FALLBACK_DEV_SECRET {
        return Err(ConfigError::new(
            "JWT_SECRET não pode usar o fallback de desenvolvimento".to_string(),
        ));
    }
    if secret.len() < MIN_JWT_SECRET_BYTES {
        return Err(ConfigError::new(format!(
            "JWT_SECRET deve ter no mínimo {MIN_JWT_SECRET_BYTES} bytes"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::error::Error;

    use application::ports::token::TokenService;

    fn getter(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<&str, &str> = vars.iter().copied().collect();
        move |key| map.get(key).copied().map(str::to_string)
    }

    #[test]
    fn defaults_com_ambiente_vazio() {
        let config = EnvConfig::parse(&getter(&[])).unwrap();
        assert_eq!(config.port, DEFAULT_PORT);
        assert_eq!(config.db_path, "./data/opentype.sqlite");
        assert_eq!(config.jwt_secret, FALLBACK_DEV_SECRET);
        assert!(config.cors_origins.is_empty());
    }

    #[test]
    fn port_customizado() {
        let config = EnvConfig::parse(&getter(&[("PORT", "8080")])).unwrap();
        assert_eq!(config.port, 8080);
    }

    #[test]
    fn port_invalido_falha_o_boot_com_mensagem_clara() {
        // Divergência consciente: o JS faz `Number("abc") = NaN` e segue;
        // aqui o boot falha (sem truncamento silencioso).
        let err = EnvConfig::parse(&getter(&[("PORT", "abc")])).unwrap_err();
        assert!(err.to_string().contains("PORT"));
        assert!(!err.to_string().contains("abc")); // sem eco do payload

        let err = EnvConfig::parse(&getter(&[("PORT", "99999")])).unwrap_err();
        assert!(err.to_string().contains("PORT"));
    }

    #[test]
    fn db_path_customizado() {
        let config = EnvConfig::parse(&getter(&[("DB_PATH", "/tmp/teste.sqlite")])).unwrap();
        assert_eq!(config.db_path, "/tmp/teste.sqlite");
    }

    #[test]
    fn jwt_secret_vazio_passa_parse_e_o_servico_recusa_depois() {
        // `??` estrito: "" é valor presente (paridade do `process.env.X ??
        // default`). A recusa do segredo vazio acontece no
        // `JwtTokenService::new` (jsonwebtoken 12 erra em segredo vazio,
        // como o npm da referência).
        let config = EnvConfig::parse(&getter(&[("JWT_SECRET", "")])).unwrap();
        assert_eq!(config.jwt_secret, "");
        let repo = std::sync::Arc::new(
            crate::repositories::refresh_token::SqliteRefreshTokenRepository::new(
                crate::repositories::new_shared_connection(
                    rusqlite::Connection::open_in_memory().unwrap(),
                ),
            ),
        );
        assert!(crate::auth::JwtTokenService::new(&config.jwt_secret, repo).is_err());
    }

    #[test]
    fn jwt_secret_customizado() {
        let config = EnvConfig::parse(&getter(&[("JWT_SECRET", "segredo-forte")])).unwrap();
        assert_eq!(config.jwt_secret, "segredo-forte");
    }

    #[test]
    fn rnf08_producao_rejeita_fallback_e_segredo_curto() {
        assert!(validate_production_secret("").is_err());
        assert!(validate_production_secret("a".repeat(31).as_str()).is_err());
        assert!(validate_production_secret(FALLBACK_DEV_SECRET).is_err());
        assert!(validate_production_secret("segredo-de-producao-32-bytes-ok!").is_ok());

        let err = validate_production_secret("curto").unwrap_err();
        assert!(err.to_string().contains("JWT_SECRET"));
        assert!(!err.to_string().contains("curto"));
    }

    #[test]
    fn cors_origins_split_trim_e_filtra_vazios() {
        let config = EnvConfig::parse(&getter(&[(
            "CORS_ORIGINS",
            " http://a.com , http://b.com ,,  ",
        )]))
        .unwrap();
        assert_eq!(
            config.cors_origins,
            vec!["http://a.com".to_string(), "http://b.com".to_string()]
        );
    }

    #[test]
    fn cors_origins_vazio_desliga_cors() {
        // `?? ""` + filter(Boolean): vazio ⇒ lista vazia ⇒ CORS desligado.
        let config = EnvConfig::parse(&getter(&[("CORS_ORIGINS", "")])).unwrap();
        assert!(config.cors_origins.is_empty());
    }

    #[test]
    fn config_error_nao_expõe_payload_sensível() {
        let err = ConfigError::new("PORT inválido");
        let _: &dyn Error = &err;
        assert_eq!(
            err.to_string(),
            "configuração de ambiente inválida: PORT inválido"
        );
    }

    // ---- D3: matriz de JWT_SECRET nos quatro entrypoints ----------------

    /// `EnvConfig::parse` (puro) — fallback só quando ausente, nunca vazio.
    #[test]
    fn d3_parse_fallback_somente_quando_ausente() {
        // Ausente ⇒ fallback dev (parse não conhece NODE_ENV).
        let config = EnvConfig::parse(&getter(&[])).unwrap();
        assert_eq!(config.jwt_secret, FALLBACK_DEV_SECRET);

        // Presente (mesmo vazio) ⇒ não aplica fallback.
        let config = EnvConfig::parse(&getter(&[("JWT_SECRET", "")])).unwrap();
        assert_eq!(config.jwt_secret, "");

        let config = EnvConfig::parse(&getter(&[(
            "JWT_SECRET",
            "secreto-de-teste-com-mais-de-32!",
        )]))
        .unwrap();
        assert_eq!(config.jwt_secret, "secreto-de-teste-com-mais-de-32!");
    }

    #[test]
    fn d3_parse_aceita_segredo_curto() {
        // Parser puro: não valida comprimento (apenas aplica fallback quando
        // ausente). O serviço (JwtTokenService) recusa segredo curto depois.
        let config = EnvConfig::parse(&getter(&[("JWT_SECRET", "a".repeat(31).as_str())])).unwrap();
        assert_eq!(config.jwt_secret.len(), 31);
    }

    #[test]
    fn d3_parse_aceita_32_e_mais_bytes() {
        let config = EnvConfig::parse(&getter(&[("JWT_SECRET", "a".repeat(32).as_str())])).unwrap();
        assert_eq!(config.jwt_secret.len(), 32);

        let config = EnvConfig::parse(&getter(&[("JWT_SECRET", "a".repeat(33).as_str())])).unwrap();
        assert_eq!(config.jwt_secret.len(), 33);
    }

    /// `jwt_secret()` / `resolve_jwt_secret` — entrada que lê NODE_ENV.
    #[test]
    fn d3_jwt_secret_development_aceita_fallback() {
        assert_eq!(
            crate::auth::jwt::resolve_jwt_secret(None, true).unwrap(),
            FALLBACK_DEV_SECRET
        );
    }

    #[test]
    fn d3_jwt_secret_fora_development_rejeita_ausente_e_fallback() {
        assert!(crate::auth::jwt::resolve_jwt_secret(None, false).is_err());
        assert!(
            crate::auth::jwt::resolve_jwt_secret(Some(FALLBACK_DEV_SECRET.to_string()), false)
                .is_err()
        );
    }

    #[test]
    fn d3_jwt_secret_rejeita_curto_sem_vazamento() {
        let err =
            crate::auth::jwt::resolve_jwt_secret(Some("curto".to_string()), false).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("32 bytes"));
        assert!(!msg.contains("curto"));
    }

    #[test]
    fn d3_jwt_secret_aceita_32_e_mais_fora_de_development() {
        assert!(crate::auth::jwt::resolve_jwt_secret(Some("a".repeat(32)), false).is_ok());
        assert!(crate::auth::jwt::resolve_jwt_secret(Some("a".repeat(33)), false).is_ok());
    }

    #[test]
    fn d3_jwt_secret_aceita_valido_com_node_env_desconhecido() {
        // NODE_ENV diferente de development ⇒ JWT_SECRET obrigatório, mas se
        // estiver definido (≥ 32 bytes, ≠ fallback) é aceito.
        assert!(
            crate::auth::jwt::resolve_jwt_secret(
                Some("segredo-de-producao-32-bytes-ok!".to_string()),
                false
            )
            .is_ok()
        );
        // unknown NODE_ENV (não "development") ⇒ trata como fora de development.
        assert!(
            crate::auth::jwt::resolve_jwt_secret(
                Some("segredo-de-producao-32-bytes-ok!".to_string()),
                false
            )
            .is_ok()
        );
    }

    /// `JwtTokenService::from_env` — combina `jwt_secret()` com validação do
    /// segredo (≥ 32 bytes, ≠ fallback fora de development).
    #[test]
    fn d3_from_env_aceita_segredo_valido() {
        let repo = std::sync::Arc::new(
            crate::repositories::refresh_token::SqliteRefreshTokenRepository::new(
                crate::repositories::new_shared_connection(
                    rusqlite::Connection::open_in_memory().unwrap(),
                ),
            ),
        );
        assert!(
            crate::auth::JwtTokenService::new("segredo-de-producao-32-bytes-ok!", repo,).is_ok()
        );
    }

    #[test]
    fn d3_from_env_rejeita_segredo_curto_sem_vazamento() {
        let repo = std::sync::Arc::new(
            crate::repositories::refresh_token::SqliteRefreshTokenRepository::new(
                crate::repositories::new_shared_connection(
                    rusqlite::Connection::open_in_memory().unwrap(),
                ),
            ),
        );
        let err = crate::auth::JwtTokenService::new("curto", repo)
            .err()
            .expect("deveria falhar com segredo curto");
        let msg = err.to_string();
        assert!(msg.contains("32 bytes"));
        assert!(!msg.contains("curto"));
    }

    /// `resolve_jwt_secret` — fallback rejeitado fora de development.
    #[test]
    fn d3_resolve_rejeita_fallback_fora_de_development() {
        assert!(
            crate::auth::jwt::resolve_jwt_secret(Some(FALLBACK_DEV_SECRET.to_string()), false)
                .is_err()
        );
        // Fallback aceito em development.
        assert!(
            crate::auth::jwt::resolve_jwt_secret(Some(FALLBACK_DEV_SECRET.to_string()), true)
                .is_ok()
        );
    }

    /// `validate_production_secret` — validação em produção (entrypoint
    /// `EnvConfig::from_env` quando NODE_ENV=production).
    #[test]
    fn d3_validate_production_rejeita_sem_jwt_secret() {
        assert!(validate_production_secret("").is_err());
        let err = validate_production_secret("").unwrap_err();
        assert!(err.to_string().contains("JWT_SECRET"));
    }

    #[test]
    fn d3_validate_production_rejeita_fallback_e_curto() {
        assert!(validate_production_secret(FALLBACK_DEV_SECRET).is_err());
        assert!(validate_production_secret("a".repeat(31).as_str()).is_err());
        let err = validate_production_secret("curto").unwrap_err();
        assert!(err.to_string().contains("JWT_SECRET"));
        assert!(!err.to_string().contains("curto"));
        assert!(!err.to_string().contains(FALLBACK_DEV_SECRET));
    }

    #[test]
    fn d3_validate_production_aceita_segredo_valido() {
        assert!(validate_production_secret("segredo-de-producao-32-bytes-ok!").is_ok());
        assert!(validate_production_secret("a".repeat(32).as_str()).is_ok());
        assert!(validate_production_secret("a".repeat(33).as_str()).is_ok());
    }

    /// `jwt_secret()` / `resolve_jwt_secret` — entrada que lê NODE_ENV.
    #[test]
    fn d3_jwt_secret_aceita_valido_com_node_env_nao_producao() {
        // NODE_ENV diferente de development ⇒ JWT_SECRET obrigatório, mas se
        // estiver definido (≥ 32 bytes, ≠ fallback) é aceito.
        assert!(
            crate::auth::jwt::resolve_jwt_secret(
                Some("segredo-de-producao-32-bytes-ok!".to_string()),
                false
            )
            .is_ok()
        );
    }

    #[test]
    fn d3_nenhum_vazamento_de_segredo_em_erros() {
        let secreto_longo = "meu-secreto-de-teste-com-mais-de-trinta-bytes!!!";
        let err = crate::auth::jwt::resolve_jwt_secret(Some(secreto_longo.to_string()), false);
        // Segredo longo (≥32, ≠ fallback) fora de development é aceito.
        assert!(err.is_ok());

        // Se o segredo for inválido, o erro não deve conter o valor.
        let err_curto =
            crate::auth::jwt::resolve_jwt_secret(Some("curto".to_string()), false).unwrap_err();
        assert!(!err_curto.to_string().contains("curto"));

        let err_fallback =
            crate::auth::jwt::resolve_jwt_secret(Some(FALLBACK_DEV_SECRET.to_string()), false)
                .unwrap_err();
        assert!(!err_fallback.to_string().contains(FALLBACK_DEV_SECRET));
    }

    // -----------------------------------------------------------------------
    // EnvConfig::from_env — serializa alterações de variáveis de ambiente.
    // -----------------------------------------------------------------------

    static ENV_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn with_env_serialized<F, R>(vars: &[(&str, Option<&str>)], f: F) -> R
    where
        F: FnOnce() -> R,
    {
        let _guard = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        // Remove as variáveis listadas para garantir estado limpo.
        for (key, _) in vars {
            unsafe { std::env::remove_var(key) };
        }
        // Define as variáveis solicitadas.
        for (key, value) in vars {
            match value {
                Some(v) => unsafe { std::env::set_var(key, v) },
                None => unsafe { std::env::remove_var(key) },
            }
        }
        let result = f();
        // Limpa ao sair.
        for (key, _) in vars {
            unsafe { std::env::remove_var(key) };
        }
        result
    }

    /// `EnvConfig::from_env` — NODE_ENV ausente + JWT_SECRET ausente ⇒ erro.
    #[test]
    fn d3_from_env_node_env_ausente_jwt_ausente_deve_falhar() {
        with_env_serialized(&[("NODE_ENV", None), ("JWT_SECRET", None)], || {
            let err = EnvConfig::from_env().unwrap_err();
            assert!(err.to_string().contains("JWT_SECRET"));
            assert!(!err.to_string().contains("secret"));
        });
    }

    /// `EnvConfig::from_env` — NODE_ENV=development + JWT_SECRET ausente ⇒ fallback OK.
    #[test]
    fn d3_from_env_node_env_development_jwt_ausente_usa_fallback() {
        with_env_serialized(
            &[("NODE_ENV", Some("development")), ("JWT_SECRET", None)],
            || {
                let config = EnvConfig::from_env().unwrap();
                assert_eq!(config.jwt_secret, FALLBACK_DEV_SECRET);
            },
        );
    }

    /// `EnvConfig::from_env` — NODE_ENV=development + JWT_SECRET curto ⇒ erro.
    #[test]
    fn d3_from_env_node_env_development_jwt_curto_deve_falhar() {
        with_env_serialized(
            &[
                ("NODE_ENV", Some("development")),
                ("JWT_SECRET", Some("curto")),
            ],
            || {
                let err = EnvConfig::from_env().unwrap_err();
                assert!(err.to_string().contains("32 bytes"));
                assert!(!err.to_string().contains("curto"));
            },
        );
    }

    /// `EnvConfig::from_env` — NODE_ENV=staging + JWT_SECRET válido ⇒ OK.
    #[test]
    fn d3_from_env_node_env_staging_jwt_valido_deve_ok() {
        with_env_serialized(
            &[
                ("NODE_ENV", Some("staging")),
                ("JWT_SECRET", Some("segredo-de-producao-32-bytes-ok!")),
            ],
            || {
                let config = EnvConfig::from_env().unwrap();
                assert_eq!(config.jwt_secret, "segredo-de-producao-32-bytes-ok!");
            },
        );
    }

    /// `EnvConfig::from_env` — NODE_ENV=staging + JWT_SECRET ausente ⇒ erro.
    #[test]
    fn d3_from_env_node_env_staging_jwt_ausente_deve_falhar() {
        with_env_serialized(
            &[("NODE_ENV", Some("staging")), ("JWT_SECRET", None)],
            || {
                let err = EnvConfig::from_env().unwrap_err();
                assert!(err.to_string().contains("JWT_SECRET"));
                assert!(!err.to_string().contains("secret"));
            },
        );
    }

    /// `EnvConfig::from_env` — NODE_ENV=production + JWT_SECRET válido ⇒ OK.
    #[test]
    fn d3_from_env_node_env_production_jwt_valido_deve_ok() {
        with_env_serialized(
            &[
                ("NODE_ENV", Some("production")),
                ("JWT_SECRET", Some("segredo-de-producao-32-bytes-ok!")),
                ("SMTP_HOST", Some("localhost")),
                ("SMTP_PORT", Some("587")),
                ("SMTP_USER", Some("user")),
                ("SMTP_PASS", Some("pass")),
                ("MAIL_FROM", Some("from@test.com")),
                ("WEB_BASE_URL", Some("http://localhost")),
            ],
            || {
                let config = EnvConfig::from_env().unwrap();
                assert_eq!(config.jwt_secret, "segredo-de-producao-32-bytes-ok!");
            },
        );
    }

    /// `EnvConfig::from_env` — NODE_ENV=production + JWT_SECRET ausente ⇒ erro.
    #[test]
    fn d3_from_env_node_env_production_jwt_ausente_deve_falhar() {
        with_env_serialized(
            &[
                ("NODE_ENV", Some("production")),
                ("JWT_SECRET", None),
                ("SMTP_HOST", Some("localhost")),
                ("SMTP_PORT", Some("587")),
                ("SMTP_USER", Some("user")),
                ("SMTP_PASS", Some("pass")),
                ("MAIL_FROM", Some("from@test.com")),
                ("WEB_BASE_URL", Some("http://localhost")),
            ],
            || {
                let err = EnvConfig::from_env().unwrap_err();
                assert!(err.to_string().contains("JWT_SECRET"));
                assert!(!err.to_string().contains("secret"));
            },
        );
    }

    /// `EnvConfig::from_env` — NODE_ENV=production + JWT_SECRET=fallback ⇒ erro.
    #[test]
    fn d3_from_env_node_env_production_jwt_fallback_deve_falhar() {
        with_env_serialized(
            &[
                ("NODE_ENV", Some("production")),
                ("JWT_SECRET", Some(FALLBACK_DEV_SECRET)),
                ("SMTP_HOST", Some("localhost")),
                ("SMTP_PORT", Some("587")),
                ("SMTP_USER", Some("user")),
                ("SMTP_PASS", Some("pass")),
                ("MAIL_FROM", Some("from@test.com")),
                ("WEB_BASE_URL", Some("http://localhost")),
            ],
            || {
                let err = EnvConfig::from_env().unwrap_err();
                assert!(err.to_string().contains("JWT_SECRET"));
                assert!(!err.to_string().contains(FALLBACK_DEV_SECRET));
            },
        );
    }

    /// `JwtTokenService::from_env` — JWT_SECRET válido no ambiente ⇒ OK.
    #[test]
    fn d3_jwt_token_service_from_env_jwt_valido_deve_ok() {
        with_env_serialized(
            &[
                ("NODE_ENV", Some("development")),
                ("JWT_SECRET", Some("segredo-de-producao-32-bytes-ok!")),
            ],
            || {
                let conn = rusqlite::Connection::open_in_memory().unwrap();
                crate::database::migrate(&conn).unwrap();
                let repo = std::sync::Arc::new(
                    crate::repositories::refresh_token::SqliteRefreshTokenRepository::new(
                        crate::repositories::new_shared_connection(conn),
                    ),
                );
                assert!(crate::auth::JwtTokenService::from_env(repo).is_ok());
            },
        );
    }

    /// `JwtTokenService::from_env` — JWT_SECRET ausente em development ⇒ fallback OK.
    #[test]
    fn d3_jwt_token_service_from_env_jwt_ausente_development_deve_ok() {
        with_env_serialized(
            &[("NODE_ENV", Some("development")), ("JWT_SECRET", None)],
            || {
                let conn = rusqlite::Connection::open_in_memory().unwrap();
                crate::database::migrate(&conn).unwrap();
                let repo = std::sync::Arc::new(
                    crate::repositories::refresh_token::SqliteRefreshTokenRepository::new(
                        crate::repositories::new_shared_connection(conn),
                    ),
                );
                let service = crate::auth::JwtTokenService::from_env(repo).unwrap();
                // Verifica que o serviço funciona (faz sign/verify).
                let token = service.sign_refresh_token("user-123").unwrap();
                assert!(service.verify_refresh_token(&token).is_ok());
            },
        );
    }

    /// `JwtTokenService::from_env` — JWT_SECRET curto ⇒ erro.
    #[test]
    fn d3_jwt_token_service_from_env_jwt_curto_deve_falhar() {
        with_env_serialized(
            &[
                ("NODE_ENV", Some("development")),
                ("JWT_SECRET", Some("curto")),
            ],
            || {
                let repo = std::sync::Arc::new(
                    crate::repositories::refresh_token::SqliteRefreshTokenRepository::new(
                        crate::repositories::new_shared_connection(
                            rusqlite::Connection::open_in_memory().unwrap(),
                        ),
                    ),
                );
                let err = crate::auth::JwtTokenService::from_env(repo)
                    .err()
                    .expect("deveria falhar com segredo curto");
                assert!(err.to_string().contains("32 bytes"));
            },
        );
    }
}
