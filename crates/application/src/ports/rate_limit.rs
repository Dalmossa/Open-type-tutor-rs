//! Port de rate limiting — espelho de `IRateLimiter` (já síncrono na
//! referência; InMemoryRateLimiter em F3).

/// Decisão de rate limit — espelho de `RateLimitDecision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitDecision {
    pub allowed: bool,
    pub retry_after_ms: i64,
}

/// Consumidor de quota por chave — `IRateLimiter.consume` da referência
/// (login/refresh limitados; `rateLimitParams` em F3).
pub trait RateLimiter: Send + Sync {
    fn consume(&self, key: &str, limit: i64, window_ms: i64) -> RateLimitDecision;
}
