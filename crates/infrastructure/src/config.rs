//! Configuração de ambiente — paridade com as env vars da referência:
//!
//! | Variável        | Referência                                                    | Aqui                                    |
//! |-----------------|---------------------------------------------------------------|-----------------------------------------|
//! | `PORT`          | `Number(process.env.PORT ?? 3000)` (`main-nest.ts`)           | `3000`; inválido ⇒ erro de boot         |
//! | `DB_PATH`       | `process.env['DB_PATH'] ?? './data/opentype.sqlite'`          | idem (`??` estrito: vazio passa)        |
//! | `JWT_SECRET`    | `process.env.JWT_SECRET ?? FALLBACK_DEV_SECRET` (`secrets.ts`)| idem; vazio ⇒ `JwtTokenService::new` recusa |
//! | `CORS_ORIGINS`  | split por vírgula, trim, filtra vazios (`nestRuntime.ts`)     | idem                                    |
//!
//! **Divergência consciente (PORT):** `Number("abc")` do JS produz `NaN` e o
//! `listen` faz coisa indefinida; aqui valor não inteiro/faixa falha o boot
//! com mensagem clara — "sem truncamento silencioso" (CONSTITUTION §5).
//!
//! O parser é **puro** (closure getter) para ser testável sem tocar no env
//! do processo (`std::env::set_var` é `unsafe` na edition 2024).

use crate::auth::FALLBACK_DEV_SECRET;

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::error::Error;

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
        assert!(crate::auth::JwtTokenService::new(&config.jwt_secret).is_err());
    }

    #[test]
    fn jwt_secret_customizado() {
        let config = EnvConfig::parse(&getter(&[("JWT_SECRET", "segredo-forte")])).unwrap();
        assert_eq!(config.jwt_secret, "segredo-forte");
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
}
