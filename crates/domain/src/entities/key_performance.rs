//! Entidade KeyPerformance — port de `src/domain/entities/KeyPerformance.ts`.
//!
//! RN11 (chaveamento por `(userId, logicalKey, layout)`), RN04–RN10 (WeakKeyScore,
//! classificação e mastery). Imutável.
//!
//! Clock: na referência, `recencyScore` lê `Date.now()` e `recordAttempt` usa
//! `new Date()` para `lastPracticedAt`. No port, `now` é injetado (ADR-029
//! item 1) — `recency_score(now)`, `weak_key_score(now)`,
//! `record_attempt(attempt, now)`, `to_dto(now)`. Com o mesmo `now` da
//! tentativa, a recência é 0 ("acabou de praticar"), idêntico ao comportamento
//! da referência em testes com clock de parede.

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::config::AdaptiveParams;
use crate::errors::ValidationError;
use crate::math::js_round;
use crate::value_objects::{Layout, SessionId};
use crate::wire::parity_f64;
use crate::wire::to_iso_string;

/// Estado de mastery da tecla (valores de wire idênticos aos da referência).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
pub enum MasteryState {
    #[default]
    #[serde(rename = "UNKNOWN")]
    Unknown,
    #[serde(rename = "LEARNING")]
    Learning,
    #[serde(rename = "CONSOLIDATING")]
    Consolidating,
    #[serde(rename = "MASTERED")]
    Mastered,
    #[serde(rename = "WEAK")]
    Weak,
}

impl MasteryState {
    pub const ALL: [MasteryState; 5] = [
        MasteryState::Unknown,
        MasteryState::Learning,
        MasteryState::Consolidating,
        MasteryState::Mastered,
        MasteryState::Weak,
    ];

    pub fn value(&self) -> &'static str {
        match self {
            Self::Unknown => "UNKNOWN",
            Self::Learning => "LEARNING",
            Self::Consolidating => "CONSOLIDATING",
            Self::Mastered => "MASTERED",
            Self::Weak => "WEAK",
        }
    }
}

/// Uma tentativa registrada em `record_attempt` — espelho do objeto inline
/// `{ isError, latencyMs }` da referência.
#[derive(Debug, Clone, Copy)]
pub struct KeyAttempt {
    pub is_error: bool,
    pub latency_ms: i64,
}

/// Parâmetros completos — espelho de `KeyPerformanceProps`/`InternalProps`
/// (usado por `create` com opcionais e por `reconstruct` com tudo preenchido).
#[derive(Debug, Clone)]
pub struct KeyPerformanceProps {
    pub id: Option<SessionId>,
    pub user_id: SessionId,
    pub logical_key: String,
    pub layout: Layout,
    pub attempts: Option<i64>,
    pub errors: Option<i64>,
    pub average_latency_ms: Option<f64>,
    pub last_practiced_at: Option<DateTime<Utc>>,
    pub consecutive_mastery_sessions: Option<i64>,
    pub regression_sessions: Option<i64>,
    pub mastery_state: Option<MasteryState>,
}

/// Todos os campos resolvidos — espelho de `KeyPerformanceInternalProps` da
/// referência (formato de `reconstruct`/`toProps` e da persistência F3).
#[derive(Debug, Clone)]
pub struct KeyPerformanceInternal {
    pub id: SessionId,
    pub user_id: SessionId,
    pub logical_key: String,
    pub layout: Layout,
    pub attempts: i64,
    pub errors: i64,
    pub average_latency_ms: f64,
    pub last_practiced_at: Option<DateTime<Utc>>,
    pub consecutive_mastery_sessions: i64,
    pub regression_sessions: i64,
    pub mastery_state: MasteryState,
}

/// DTO de resposta — espelho de `KeyPerformanceDTO` (inclui os scores derivados).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyPerformanceDto {
    pub id: String,
    pub user_id: String,
    pub logical_key: String,
    pub layout: String,
    pub attempts: i64,
    pub errors: i64,
    #[serde(with = "parity_f64")]
    pub average_latency_ms: f64,
    pub last_practiced_at: Option<String>,
    pub consecutive_mastery_sessions: i64,
    pub regression_sessions: i64,
    pub mastery_state: MasteryState,
    #[serde(with = "parity_f64")]
    pub error_rate: f64,
    #[serde(with = "parity_f64")]
    pub key_accuracy: f64,
    #[serde(with = "parity_f64")]
    pub latency_score: f64,
    #[serde(with = "parity_f64")]
    pub recency_score: f64,
    #[serde(with = "parity_f64")]
    pub weak_key_score: f64,
}

/// Desempenho por tecla. Imutável.
#[derive(Debug, Clone)]
pub struct KeyPerformance {
    id: SessionId,
    user_id: SessionId,
    logical_key: String,
    layout: Layout,
    attempts: i64,
    errors: i64,
    average_latency_ms: f64,
    last_practiced_at: Option<DateTime<Utc>>,
    consecutive_mastery_sessions: i64,
    regression_sessions: i64,
    mastery_state: MasteryState,
}

impl KeyPerformance {
    /// Cria validada (defaults: 0 tentativas, estado UNKNOWN).
    /// Em Rust, userId/layout são tipos válidos por construção.
    pub fn create(props: KeyPerformanceProps) -> Result<Self, ValidationError> {
        if props.logical_key.is_empty() {
            return Err(ValidationError::new("logicalKey é obrigatório"));
        }
        Ok(Self {
            id: props.id.unwrap_or_else(SessionId::generate),
            user_id: props.user_id,
            logical_key: props.logical_key,
            layout: props.layout,
            attempts: props.attempts.unwrap_or(0),
            errors: props.errors.unwrap_or(0),
            average_latency_ms: props.average_latency_ms.unwrap_or(0.0),
            last_practiced_at: props.last_practiced_at,
            consecutive_mastery_sessions: props.consecutive_mastery_sessions.unwrap_or(0),
            regression_sessions: props.regression_sessions.unwrap_or(0),
            mastery_state: props.mastery_state.unwrap_or_default(),
        })
    }

    /// Reidrata do storage/testes sem defaults nem revalidação (o
    /// `reconstruct`/`createFromInternal` da referência — "@internal For
    /// testing only"; em produção só o repositório F3 usa).
    pub fn reconstruct(internal: KeyPerformanceInternal) -> Self {
        Self {
            id: internal.id,
            user_id: internal.user_id,
            logical_key: internal.logical_key,
            layout: internal.layout,
            attempts: internal.attempts,
            errors: internal.errors,
            average_latency_ms: internal.average_latency_ms,
            last_practiced_at: internal.last_practiced_at,
            consecutive_mastery_sessions: internal.consecutive_mastery_sessions,
            regression_sessions: internal.regression_sessions,
            mastery_state: internal.mastery_state,
        }
    }

    /// Espelho de `toProps()`/`toInternalProps()` da referência.
    pub fn to_internal(&self) -> KeyPerformanceInternal {
        KeyPerformanceInternal {
            id: self.id.clone(),
            user_id: self.user_id.clone(),
            logical_key: self.logical_key.clone(),
            layout: self.layout,
            attempts: self.attempts,
            errors: self.errors,
            average_latency_ms: self.average_latency_ms,
            last_practiced_at: self.last_practiced_at,
            consecutive_mastery_sessions: self.consecutive_mastery_sessions,
            regression_sessions: self.regression_sessions,
            mastery_state: self.mastery_state,
        }
    }

    /// RN05 - ErrorRate = errors / attempts (0 quando attempts = 0).
    pub fn error_rate(&self) -> f64 {
        if self.attempts == 0 {
            return 0.0;
        }
        self.errors as f64 / self.attempts as f64
    }

    /// RN20 - KeyAccuracy = 1 - ErrorRate.
    pub fn key_accuracy(&self) -> f64 {
        1.0 - self.error_rate()
    }

    /// RN06 - LatencyScore = min(1, averageLatencyMs / 500) (0 sem latência).
    pub fn latency_score(&self) -> f64 {
        if self.average_latency_ms == 0.0 {
            return 0.0;
        }
        let params = AdaptiveParams::defaults();
        (self.average_latency_ms / params.latency_reference_ms as f64).min(1.0)
    }

    /// RN07 - RecencyScore = 1 - e^(-λ·dias desde a última prática);
    /// 1 quando nunca praticado. Clock injetado (ADR-029).
    pub fn recency_score(&self, now: DateTime<Utc>) -> f64 {
        let last = match self.last_practiced_at {
            Some(last) => last,
            None => return 1.0,
        };
        let params = AdaptiveParams::defaults();
        let days_since =
            (now - last).num_milliseconds() as f64 / crate::config::time_units::MS_PER_DAY as f64;
        1.0 - (-params.recency_lambda * days_since).exp()
    }

    /// RN04 - WeakKeyScore = 0.50·ErrorRate + 0.30·LatencyScore + 0.20·RecencyScore
    /// (pesos de PRD §16.5, Σ = 1). Clock injetado (depende de recency).
    pub fn weak_key_score(&self, now: DateTime<Utc>) -> f64 {
        let params = AdaptiveParams::defaults();
        params.weak_key_score_w_error_rate * self.error_rate()
            + params.weak_key_score_w_latency * self.latency_score()
            + params.weak_key_score_w_recency * self.recency_score(now)
    }

    /// RN08/RN09 - classificação do estado (RN09-Mastery.md):
    /// attempts < 5 → UNKNOWN; MASTERED é absorbing; attempts ≥ 30 e
    /// consecutive ≥ 3 → MASTERED; senão faixas de WeakKeyScore (≥0.7 WEAK,
    /// ≥0.4 CONSOLIDATING, abaixo LEARNING).
    fn calculate_mastery_state(&self, now: DateTime<Utc>) -> MasteryState {
        let params = AdaptiveParams::defaults();

        if self.attempts < params.unknown_attempts {
            return MasteryState::Unknown;
        }

        if self.mastery_state == MasteryState::Mastered {
            return MasteryState::Mastered;
        }

        if self.attempts >= params.mastery_attempts
            && self.consecutive_mastery_sessions >= params.mastery_consecutive_sessions
        {
            return MasteryState::Mastered;
        }

        let weak = self.weak_key_score(now);
        if weak >= params.weak_threshold {
            return MasteryState::Weak;
        }
        if weak >= params.consolidating_threshold {
            return MasteryState::Consolidating;
        }
        MasteryState::Learning
    }

    /// Registra uma tentativa: contadores, média de latência (arredondamento JS)
    /// e recálculo do estado de mastery. Clock injetado.
    pub fn record_attempt(&self, attempt: KeyAttempt, now: DateTime<Utc>) -> Self {
        let new_attempts = self.attempts + 1;
        let new_errors = self.errors + i64::from(attempt.is_error);

        // Update average latency (only for non-control keys, but we assume valid latency here)
        let total_latency =
            self.average_latency_ms * self.attempts as f64 + attempt.latency_ms as f64;
        let new_average_latency_ms = js_round(total_latency / new_attempts as f64) as f64;

        let next = Self {
            attempts: new_attempts,
            errors: new_errors,
            average_latency_ms: new_average_latency_ms,
            last_practiced_at: Some(now),
            ..self.clone()
        };

        // Recalculate mastery state after attempt
        let state = next.calculate_mastery_state(now);
        next.with_mastery_state(state)
    }

    /// Fim de sessão: RN09 (promoção) ou RN10 (regressão de MASTERED).
    /// Clock injetado — na referência, o ramo de regressão chama
    /// `calculateMasteryState()` com `Date.now()` interno; o port governa o
    /// tempo pelo chamador (ADR-029 item 1).
    pub fn record_session_end(&self, is_mastery_approved: bool, now: DateTime<Utc>) -> Self {
        if self.mastery_state == MasteryState::Mastered {
            return self.apply_regression_counter(is_mastery_approved, now);
        }

        // RN09: Mastery progression counter
        let params = AdaptiveParams::defaults();
        let new_consecutive = if is_mastery_approved {
            self.consecutive_mastery_sessions + 1
        } else {
            0
        };
        let new_regression = if is_mastery_approved {
            0
        } else {
            self.regression_sessions
        };

        // Check for mastery promotion
        if new_consecutive >= params.mastery_consecutive_sessions
            && self.attempts >= params.mastery_attempts
        {
            return Self {
                consecutive_mastery_sessions: 0,
                mastery_state: MasteryState::Mastered,
                ..self.clone()
            };
        }

        Self {
            consecutive_mastery_sessions: new_consecutive,
            regression_sessions: new_regression,
            ..self.clone()
        }
    }

    /// RN10 - o contra-contador de regressão só corre para tecla já MASTERED.
    /// Os dois contadores nunca sobem juntos (PRD §19).
    fn apply_regression_counter(&self, is_mastery_approved: bool, now: DateTime<Utc>) -> Self {
        let params = AdaptiveParams::defaults();
        let new_regression = if is_mastery_approved {
            0
        } else {
            self.regression_sessions + 1
        };

        // Sessão aprovada zera o contador; não aprovada abaixo do limite só acumula.
        if is_mastery_approved || new_regression < params.mastery_regression_sessions {
            return Self {
                regression_sessions: new_regression,
                ..self.clone()
            };
        }

        // Regredir: estado LEARNING, recálculado pelo WeakKeyScore.
        let regressed = Self {
            regression_sessions: 0,
            mastery_state: MasteryState::Learning,
            ..self.clone()
        };
        let state = regressed.calculate_mastery_state(now);
        regressed.with_mastery_state(state)
    }

    fn with_mastery_state(&self, state: MasteryState) -> Self {
        Self {
            mastery_state: state,
            ..self.clone()
        }
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    pub fn user_id(&self) -> &SessionId {
        &self.user_id
    }

    pub fn logical_key(&self) -> &str {
        &self.logical_key
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn attempts(&self) -> i64 {
        self.attempts
    }

    pub fn errors(&self) -> i64 {
        self.errors
    }

    pub fn average_latency_ms(&self) -> f64 {
        self.average_latency_ms
    }

    pub fn last_practiced_at(&self) -> Option<DateTime<Utc>> {
        self.last_practiced_at
    }

    pub fn consecutive_mastery_sessions(&self) -> i64 {
        self.consecutive_mastery_sessions
    }

    pub fn regression_sessions(&self) -> i64 {
        self.regression_sessions
    }

    pub fn mastery_state(&self) -> MasteryState {
        self.mastery_state
    }

    /// RN11 - igualdade pela chave (userId, logicalKey, layout) — não pelo id.
    pub fn equals(&self, other: &KeyPerformance) -> bool {
        self.user_id.equals(other.user_id())
            && self.logical_key == other.logical_key
            && self.layout.equals(&other.layout())
    }

    /// DTO com os scores derivados (recency/weak dependem do clock — injetado).
    pub fn to_dto(&self, now: DateTime<Utc>) -> KeyPerformanceDto {
        KeyPerformanceDto {
            id: self.id.value().to_string(),
            user_id: self.user_id.value().to_string(),
            logical_key: self.logical_key.clone(),
            layout: self.layout.value().to_string(),
            attempts: self.attempts,
            errors: self.errors,
            average_latency_ms: self.average_latency_ms,
            last_practiced_at: self.last_practiced_at.map(to_iso_string),
            consecutive_mastery_sessions: self.consecutive_mastery_sessions,
            regression_sessions: self.regression_sessions,
            mastery_state: self.mastery_state,
            error_rate: self.error_rate(),
            key_accuracy: self.key_accuracy(),
            latency_score: self.latency_score(),
            recency_score: self.recency_score(now),
            weak_key_score: self.weak_key_score(now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn abnt2() -> Layout {
        Layout::create("ABNT2").unwrap()
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn fresh() -> KeyPerformance {
        KeyPerformance::create(KeyPerformanceProps {
            id: None,
            user_id: user_id(),
            logical_key: "a".to_string(),
            layout: abnt2(),
            attempts: None,
            errors: None,
            average_latency_ms: None,
            last_practiced_at: None,
            consecutive_mastery_sessions: None,
            regression_sessions: None,
            mastery_state: None,
        })
        .unwrap()
    }

    /// Reconstroi com overrides (o `reconstruct({...props, x})` dos testes da
    /// referência). Aridade alta é concessão do Rust ao spread do JS — os
    /// testes da referência sobrescrevem campos de um objeto.
    #[allow(clippy::too_many_arguments)]
    fn reconstruct_with(
        base: &KeyPerformance,
        attempts: i64,
        errors: i64,
        average_latency_ms: f64,
        last_practiced_at: Option<DateTime<Utc>>,
        consecutive: i64,
        regression: i64,
        state: MasteryState,
    ) -> KeyPerformance {
        let mut internal = base.to_internal();
        internal.attempts = attempts;
        internal.errors = errors;
        internal.average_latency_ms = average_latency_ms;
        internal.last_practiced_at = last_practiced_at;
        internal.consecutive_mastery_sessions = consecutive;
        internal.regression_sessions = regression;
        internal.mastery_state = state;
        KeyPerformance::reconstruct(internal)
    }

    #[test]
    fn rn11_deve_criar_key_performance_com_campos_obrigatorios() {
        let kp = fresh();
        assert!(kp.user_id().equals(&user_id()));
        assert_eq!(kp.logical_key(), "a");
        assert!(kp.layout().equals(&abnt2()));
        assert_eq!(kp.attempts(), 0);
        assert_eq!(kp.errors(), 0);
        assert_eq!(kp.average_latency_ms(), 0.0);
        assert!(kp.last_practiced_at().is_none());
        assert_eq!(kp.consecutive_mastery_sessions(), 0);
        assert_eq!(kp.regression_sessions(), 0);
        assert_eq!(kp.mastery_state(), MasteryState::Unknown);
    }

    #[test]
    fn rn11_chaves_iguais_devem_ser_iguais() {
        assert!(fresh().equals(&fresh()));
    }

    #[test]
    fn rn11_layouts_diferentes_devem_ser_chaves_diferentes() {
        let kp2 = KeyPerformance::create(KeyPerformanceProps {
            layout: Layout::create("US-INTERNATIONAL").unwrap(),
            ..key_props()
        })
        .unwrap();
        assert!(!fresh().equals(&kp2));
    }

    #[test]
    fn rn11_usuarios_diferentes_devem_ser_chaves_diferentes() {
        let kp2 = KeyPerformance::create(KeyPerformanceProps {
            user_id: SessionId::generate(),
            ..key_props()
        })
        .unwrap();
        assert!(!fresh().equals(&kp2));
    }

    fn key_props() -> KeyPerformanceProps {
        KeyPerformanceProps {
            id: None,
            user_id: user_id(),
            logical_key: "a".to_string(),
            layout: abnt2(),
            attempts: None,
            errors: None,
            average_latency_ms: None,
            last_practiced_at: None,
            consecutive_mastery_sessions: None,
            regression_sessions: None,
            mastery_state: None,
        }
    }

    #[test]
    fn rn05_error_rate_zero_sem_tentativas() {
        assert_eq!(fresh().error_rate(), 0.0);
    }

    #[test]
    fn rn05_error_rate_correto() {
        let kp = fresh();
        let kp = kp.record_attempt(
            KeyAttempt {
                is_error: false,
                latency_ms: 100,
            },
            now(),
        );
        let kp = kp.record_attempt(
            KeyAttempt {
                is_error: true,
                latency_ms: 200,
            },
            now(),
        );
        let kp = kp.record_attempt(
            KeyAttempt {
                is_error: true,
                latency_ms: 150,
            },
            now(),
        );
        // 2 errors / 3 attempts = 0.666...
        assert!((kp.error_rate() - 2.0 / 3.0).abs() < 1e-5);
    }

    #[test]
    fn rn20_key_accuracy() {
        assert_eq!(fresh().key_accuracy(), 1.0);

        let kp = fresh();
        let kp = kp.record_attempt(
            KeyAttempt {
                is_error: false,
                latency_ms: 100,
            },
            now(),
        );
        let kp = kp.record_attempt(
            KeyAttempt {
                is_error: true,
                latency_ms: 200,
            },
            now(),
        );
        // 1 error / 2 attempts = 0.5 errorRate → keyAccuracy 0.5
        assert_eq!(kp.key_accuracy(), 0.5);
    }

    #[test]
    fn rn06_latency_score() {
        assert_eq!(fresh().latency_score(), 0.0);

        let kp = fresh().record_attempt(
            KeyAttempt {
                is_error: false,
                latency_ms: 250,
            },
            now(),
        );
        assert_eq!(kp.latency_score(), 0.5); // 250/500

        let kp = fresh().record_attempt(
            KeyAttempt {
                is_error: false,
                latency_ms: 1000,
            },
            now(),
        );
        assert_eq!(kp.latency_score(), 1.0); // limitado
    }

    #[test]
    fn rn07_recency_score() {
        // Nunca praticado → 1.
        assert_eq!(fresh().recency_score(now()), 1.0);

        // 10 dias desde a última prática: 1 - e^(-0.1·10).
        let ten_days_ago = now() - chrono::Duration::days(10);
        let kp = reconstruct_with(
            &fresh(),
            10,
            1,
            200.0,
            Some(ten_days_ago),
            0,
            0,
            MasteryState::Unknown,
        );
        let expected = 1.0 - (-0.1f64 * 10.0).exp();
        assert!((kp.recency_score(now()) - expected).abs() < 1e-5);
    }

    #[test]
    fn rn04_weak_key_score_pesos_corretos() {
        // Fresh: errorRate 0, latencyScore 0, recency 1 → 0.2·1 = 0.20.
        assert!((fresh().weak_key_score(now()) - 0.20).abs() < 1e-2);

        // Após tentativa com erro: errorRate 1, latencyScore 400/500 = 0.8,
        // recency 0 (praticou agora) → 0.5 + 0.24 + 0 = 0.74.
        let kp = fresh().record_attempt(
            KeyAttempt {
                is_error: true,
                latency_ms: 400,
            },
            now(),
        );
        assert!((kp.weak_key_score(now()) - 0.74).abs() < 1e-2);
    }

    #[test]
    fn rn08_unknown_quando_attempts_menores_que_5() {
        let mut kp = fresh();
        for _ in 0..3 {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: false,
                    latency_ms: 100,
                },
                now(),
            );
        }
        assert_eq!(kp.mastery_state(), MasteryState::Unknown);

        let mut kp = fresh();
        for _ in 0..5 {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: false,
                    latency_ms: 100,
                },
                now(),
            );
        }
        assert_ne!(kp.mastery_state(), MasteryState::Unknown);
    }

    #[test]
    fn rn09_mastery_apos_3_sessoes_aprovadas_consecutivas() {
        let mut kp = fresh();
        for _ in 0..30 {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: false,
                    latency_ms: 200,
                },
                now(),
            );
        }

        let kp = kp.record_session_end(true, now());
        assert_eq!(kp.consecutive_mastery_sessions(), 1);
        let kp = kp.record_session_end(true, now());
        assert_eq!(kp.consecutive_mastery_sessions(), 2);
        let kp = kp.record_session_end(true, now());
        assert_eq!(kp.mastery_state(), MasteryState::Mastered);
        assert_eq!(kp.consecutive_mastery_sessions(), 0); // reset após MASTERED
    }

    #[test]
    fn rn10_regressao_apos_3_sessoes_nao_aprovadas() {
        let mut kp = fresh();
        for _ in 0..30 {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: false,
                    latency_ms: 200,
                },
                now(),
            );
        }
        let kp = kp.record_session_end(true, now());
        let kp = kp.record_session_end(true, now());
        let kp = kp.record_session_end(true, now());
        assert_eq!(kp.mastery_state(), MasteryState::Mastered);

        let kp = kp.record_session_end(false, now());
        assert_eq!(kp.regression_sessions(), 1);
        let kp = kp.record_session_end(false, now());
        assert_eq!(kp.regression_sessions(), 2);
        let kp = kp.record_session_end(false, now());
        assert_ne!(kp.mastery_state(), MasteryState::Mastered);
        assert_eq!(kp.regression_sessions(), 0); // reset após regressão
    }

    #[test]
    fn contadores_nunca_incrementam_juntos() {
        // RN09/RN10 — consecutive só antes de MASTERED; regression só depois.
        let mut kp = fresh();
        for _ in 0..30 {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: false,
                    latency_ms: 200,
                },
                now(),
            );
        }

        let kp = kp.record_session_end(true, now());
        assert_eq!(kp.consecutive_mastery_sessions(), 1);
        assert_eq!(kp.regression_sessions(), 0);
        let kp = kp.record_session_end(true, now());
        assert_eq!(kp.consecutive_mastery_sessions(), 2);
        let kp = kp.record_session_end(true, now());
        assert_eq!(kp.mastery_state(), MasteryState::Mastered);
        assert_eq!(kp.consecutive_mastery_sessions(), 0);

        let kp = kp.record_session_end(false, now());
        assert_eq!(kp.regression_sessions(), 1);
        assert_eq!(kp.consecutive_mastery_sessions(), 0);
    }

    #[test]
    fn record_attempt_incrementa_contadores_e_media() {
        let kp = fresh().record_attempt(
            KeyAttempt {
                is_error: false,
                latency_ms: 100,
            },
            now(),
        );
        assert_eq!(kp.attempts(), 1);
        assert_eq!(kp.errors(), 0);

        let kp = fresh().record_attempt(
            KeyAttempt {
                is_error: true,
                latency_ms: 100,
            },
            now(),
        );
        assert_eq!(kp.attempts(), 1);
        assert_eq!(kp.errors(), 1);

        let kp = fresh().record_attempt(
            KeyAttempt {
                is_error: false,
                latency_ms: 200,
            },
            now(),
        );
        assert_eq!(kp.average_latency_ms(), 200.0);
        assert!(kp.last_practiced_at().is_some());
    }

    #[test]
    fn classificacao_por_weak_key_score() {
        // WEAK: 5 tentativas, todas erro, latência 500 → 0.5·1 + 0.3·1 + 0 = 0.80.
        let mut kp = fresh();
        for _ in 0..5 {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: true,
                    latency_ms: 500,
                },
                now(),
            );
        }
        assert_eq!(kp.mastery_state(), MasteryState::Weak);

        // CONSOLIDATING: 3 erros + 2 acertos, latência 300 → 0.5·0.6 + 0.3·0.6 = 0.48.
        let mut kp = fresh();
        for _ in 0..3 {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: true,
                    latency_ms: 300,
                },
                now(),
            );
        }
        for _ in 0..2 {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: false,
                    latency_ms: 300,
                },
                now(),
            );
        }
        assert_eq!(kp.mastery_state(), MasteryState::Consolidating);

        // LEARNING: 5 acertos, latência 50 → 0.3·0.1 = 0.03.
        let mut kp = fresh();
        for _ in 0..5 {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: false,
                    latency_ms: 50,
                },
                now(),
            );
        }
        assert_eq!(kp.mastery_state(), MasteryState::Learning);
    }

    #[test]
    fn deve_rejeitar_logical_key_vazia() {
        let err = KeyPerformance::create(KeyPerformanceProps {
            logical_key: "".to_string(),
            ..key_props()
        })
        .unwrap_err();
        assert_eq!(err.to_string(), "logicalKey é obrigatório");
    }

    #[test]
    fn rn09_manter_mastered_apos_novo_attempt() {
        let kp = reconstruct_with(&fresh(), 10, 0, 0.0, None, 0, 0, MasteryState::Mastered);
        let after = kp.record_attempt(
            KeyAttempt {
                is_error: false,
                latency_ms: 100,
            },
            now(),
        );
        assert_eq!(after.mastery_state(), MasteryState::Mastered);
    }

    #[test]
    fn rn09_promover_quando_criterios_atingidos() {
        let kp = reconstruct_with(
            &fresh(),
            30,
            0,
            0.0,
            None,
            3,
            0,
            MasteryState::Consolidating,
        );
        let after = kp.record_attempt(
            KeyAttempt {
                is_error: false,
                latency_ms: 100,
            },
            now(),
        );
        assert_eq!(after.mastery_state(), MasteryState::Mastered);
    }

    #[test]
    fn rn10_zerar_regression_em_sessao_aprovada() {
        let kp = reconstruct_with(&fresh(), 10, 0, 0.0, None, 0, 2, MasteryState::Mastered);
        let after = kp.record_session_end(true, now());
        assert_eq!(after.mastery_state(), MasteryState::Mastered);
        assert_eq!(after.regression_sessions(), 0);
    }

    #[test]
    fn rn10_zerar_consecutive_em_sessao_nao_aprovada() {
        let kp = reconstruct_with(&fresh(), 5, 0, 0.0, None, 2, 0, MasteryState::Consolidating);
        let after = kp.record_session_end(false, now());
        assert_eq!(after.consecutive_mastery_sessions(), 0);
    }

    #[test]
    fn to_dto_retorna_dados_corretos() {
        let kp = fresh();
        let json = serde_json::to_value(kp.to_dto(now())).unwrap();
        assert_eq!(json["userId"], user_id().value());
        assert_eq!(json["logicalKey"], "a");
        assert_eq!(json["layout"], "ABNT2");
        assert_eq!(json["attempts"], 0);
        assert_eq!(json["errors"], 0);
        assert_eq!(json["masteryState"], "UNKNOWN");
        // Scores derivados presentes (paridade do DTO da referência).
        assert_eq!(json["errorRate"], 0);
        assert_eq!(json["keyAccuracy"], 1);
        assert_eq!(json["recencyScore"], 1);
        assert_eq!(json["weakKeyScore"], 0.2);
    }
}
