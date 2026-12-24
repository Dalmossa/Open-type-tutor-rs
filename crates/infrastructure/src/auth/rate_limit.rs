//! Rate limiter em memória — port de `InMemoryRateLimiter.ts` da referência
//! (janela fixa por chave).
//!
//! Semáforo de paridade exata com a referência:
//! - **janela fixa** — a janela só reinicia quando `now - windowStartMs >=
//!   windowMs` (não é janela deslizante);
//! - **count sempre incrementado** — a decisão é `count <= limit` (a
//!   tentativa que estoura a quota conta e devolve `allowed: false`);
//! - **`retry_after_ms`** — `max(0, windowStartMs + windowMs - now)`; quando
//!   a janela estoura e reinicia, `windowStartMs = now` ⇒ retryAfter é o
//!   window completo (a referência faz o mesmo).
//!
//! Os parâmetros (login 10/15min, refresh 30/15min) vivem no `rateLimitParams`
//! da borda — o limiter é genérico por chamada.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use application::ports::{RateLimitDecision, RateLimiter};

/// Estado da janela por chave — espelho de `WindowEntry` da referência.
#[derive(Debug, Clone, Copy)]
struct WindowEntry {
    window_start_ms: i64,
    count: i64,
}

pub struct InMemoryRateLimiter {
    buckets: Mutex<HashMap<String, WindowEntry>>,
}

impl InMemoryRateLimiter {
    pub fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    fn now_ms() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
}

impl Default for InMemoryRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLimiter for InMemoryRateLimiter {
    fn consume(&self, key: &str, limit: i64, window_ms: i64) -> RateLimitDecision {
        let now = Self::now_ms();
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        // Janela vigente continua; expirada (`now - start >= windowMs`) ou
        // inexistente reinicia do zero.
        let mut entry = match buckets.get(key).copied() {
            Some(entry) if now - entry.window_start_ms < window_ms => entry,
            _ => WindowEntry {
                window_start_ms: now,
                count: 0,
            },
        };

        entry.count += 1;
        buckets.insert(key.to_string(), entry);

        RateLimitDecision {
            allowed: entry.count <= limit,
            retry_after_ms: (entry.window_start_ms + window_ms - now).max(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rn39_permite_ate_o_limite() {
        let limiter = InMemoryRateLimiter::new();
        for i in 0..10 {
            let decision = limiter.consume("login:1.2.3.4", 10, 900_000);
            assert!(decision.allowed, "tentativa {} deveria passar", i + 1);
            assert!(decision.retry_after_ms > 0);
        }
    }

    #[test]
    fn rn39_bloqueia_acima_do_limite_e_devolve_retry() {
        let limiter = InMemoryRateLimiter::new();
        for _ in 0..10 {
            limiter.consume("login:1.2.3.4", 10, 900_000);
        }
        let decision = limiter.consume("login:1.2.3.4", 10, 900_000);
        assert!(!decision.allowed);
        // Janela cheia: retry_after ≈ window completo.
        assert!(decision.retry_after_ms > 0);
        assert!(decision.retry_after_ms <= 900_000);
    }

    #[test]
    fn rn39_conta_a_tentativa_que_estoura() {
        // Paridade da referência: count += 1 antes da decisão — com limit 1,
        // a segunda tentativa bloqueia e o count segue 2.
        let limiter = InMemoryRateLimiter::new();
        assert!(limiter.consume("k", 1, 60_000).allowed);
        let blocked = limiter.consume("k", 1, 60_000);
        assert!(!blocked.allowed);
    }

    #[test]
    fn rn39_chaves_isoladas() {
        // Rate limit por chave (IP+rota na referência): estourar uma não
        // bloqueia a outra.
        let limiter = InMemoryRateLimiter::new();
        for _ in 0..10 {
            limiter.consume("login:a", 10, 900_000);
        }
        assert!(!limiter.consume("login:a", 10, 900_000).allowed);
        assert!(limiter.consume("login:b", 10, 900_000).allowed);
    }

    #[test]
    fn rn39_janela_reinicia_apos_expirar() {
        // Janela de 1ms: estoura e reabre. Sem sleeps — a janela reinicia
        // quando now - start >= windowMs, e com 1ms o tempo decorrido basta.
        let limiter = InMemoryRateLimiter::new();
        for _ in 0..3 {
            limiter.consume("k", 2, 1);
        }
        // Garante que a janela de 1ms expirou (clock do sistema avançou).
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(limiter.consume("k", 2, 1).allowed);
    }

    #[test]
    fn rn39_retry_after_zera_no_fim_da_janela() {
        // Janela de 1ms expirada: consume reinicia com start = now ⇒
        // retry_after ≈ window (não negativo, nunca 0 enquanto a janela
        // vigente). O `.max(0)` é paridade do Math.max(0, ...).
        let limiter = InMemoryRateLimiter::new();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let decision = limiter.consume("k", 10, 1_000);
        assert!(decision.retry_after_ms > 0);
    }

    #[test]
    fn rn39_limite_zero_bloca_tudo() {
        // Degenerado mas consistente: limit 0 ⇒ nem a primeira passa.
        let limiter = InMemoryRateLimiter::new();
        assert!(!limiter.consume("k", 0, 60_000).allowed);
    }
}
