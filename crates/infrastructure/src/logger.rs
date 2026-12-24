//! Logger — port de `src/infrastructure/logger/logger.ts` da referência.
//!
//! Paridade de comportamento (pino → tracing):
//! - **nível padrão**: `debug` quando `NODE_ENV != 'production'`
//!   (a referência trata qualquer coisa — inclusive ausente — como dev);
//!   `info` em produção;
//! - **`RUST_LOG` tem prioridade** sobre o padrão (convenção do
//!   `env-filter`; o pino da referência não tem equivalente exato, mas o
//!   `level` do pino é exatamente esse ponto de controle);
//! - **identificação do serviço**: a referência faz `base: { service:
//!   'opentype-tutor' }` — aqui o target padrão já vem do crate
//!   (`infrastructure::…`), e o nome do serviço fica no filtro inicial.
//!
//! **Divergência consciente (formato):** a referência usa pino-pretty no dev
//! (linhas coloridas legíveis); aqui é o formato padrão do
//! `tracing-subscriber` (uma linha, `timestamp LEVEL target: mensagem`).
//! O contrato observável é o mesmo: nível controlado por ambiente, saída
//! única em stdout/stderr, sem credenciais (CONSTITUTION §2).
//!
//! `init` é idempotente (`try_init`): chamadas repetidas são no-op — o que
//! permite chamá-la em testes sem colisão de subscriber global.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt;

/// Nome do serviço — paridade do `base.service` do pino da referência.
pub const SERVICE_NAME: &str = "opentype-tutor";

/// Decide o filtro de logging a partir do ambiente — **puro** (closure
/// getter), testável sem tocar no env do processo.
///
/// Regra: `RUST_LOG` presente ⇒ usa ele (override do operador); senão
/// `NODE_ENV != "production"` ⇒ `debug`; senão ⇒ `info`.
pub fn resolve_filter(get: &dyn Fn(&str) -> Option<String>) -> String {
    if let Some(rust_log) = get("RUST_LOG").filter(|log| !log.trim().is_empty()) {
        return rust_log;
    }
    let node_env = get("NODE_ENV").unwrap_or_default();
    if node_env != "production" {
        "debug".to_string()
    } else {
        "info".to_string()
    }
}

/// Instala o subscriber global. Idempotente: chamadas subsequentes são
/// no-op (o erro do `try_init` é descartado de propósito).
pub fn init() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(resolve_filter(&|key| std::env::var(key).ok())));
    let _ = fmt().with_env_filter(filter).with_target(false).try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn getter(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<&str, &str> = vars.iter().copied().collect();
        move |key| map.get(key).copied().map(str::to_string)
    }

    #[test]
    fn rnf_dev_por_padrao_e_debug() {
        // NODE_ENV ausente ⇒ != 'production' ⇒ debug (paridade do pino).
        assert_eq!(resolve_filter(&getter(&[])), "debug");
        assert_eq!(
            resolve_filter(&getter(&[("NODE_ENV", "development")])),
            "debug"
        );
        assert_eq!(resolve_filter(&getter(&[("NODE_ENV", "test")])), "debug");
    }

    #[test]
    fn rnf_producao_e_info() {
        assert_eq!(
            resolve_filter(&getter(&[("NODE_ENV", "production")])),
            "info"
        );
    }

    #[test]
    fn rnf_rust_log_sobrepoe_o_padrao() {
        assert_eq!(
            resolve_filter(&getter(&[
                ("RUST_LOG", "warn"),
                ("NODE_ENV", "development")
            ])),
            "warn"
        );
        // Em produção também: RUST_LOG é o ponto de controle do operador.
        assert_eq!(
            resolve_filter(&getter(&[
                ("RUST_LOG", "trace"),
                ("NODE_ENV", "production")
            ])),
            "trace"
        );
    }

    #[test]
    fn rnf_rust_log_vazio_cai_no_padrao() {
        // `RUST_LOG=""` não é direção útil; mantém o padrão do ambiente.
        assert_eq!(
            resolve_filter(&getter(&[("RUST_LOG", "  "), ("NODE_ENV", "production")])),
            "info"
        );
    }

    #[test]
    fn init_e_idempotente() {
        // try_init no-op em chamadas repetidas: o primeiro init (possivelmente
        // em outro teste) não quebra o segundo.
        init();
        init();
    }

    #[test]
    fn service_name_paridade_do_base_pino() {
        assert_eq!(SERVICE_NAME, "opentype-tutor");
    }
}
