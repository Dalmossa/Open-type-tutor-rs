//! Entidade DailyMetricsAggregate — port de
//! `src/domain/entities/DailyMetricsAggregate.ts`.
//!
//! RN35: agregado diário pré-computado por `(userId, layout, date local RN37)`.
//! Contadores somáveis alimentados pelo submit (RN14 idempotente — re-submit não
//! chega aqui duplicado pela camada de aplicação); derivações só na leitura.
//!
//! Ordem (ADR-029 item 5): `keys_practiced` preserva a ordem de inserção
//! (`Vec`, como o `Set` do JS); `key_counts` é `BTreeMap` determinístico (o
//! objeto JS não tem ordem semântica; o harness de paridade compara JSON
//! parseado).

use std::collections::BTreeMap;

use regex::Regex;

use crate::config::time_units::{CHARS_PER_WORD, MS_PER_MINUTE};
use crate::errors::ValidationError;
use crate::value_objects::{Layout, SessionId};

use super::SessionMetrics;

/// Parâmetros de criação — espelho de `DailyMetricsAggregateProps`.
#[derive(Debug, Clone)]
pub struct DailyMetricsAggregateProps {
    pub user_id: SessionId,
    pub layout: Layout,
    /// Dia calendário local YYYY-MM-DD (RN37).
    pub date: String,
    pub sessions_completed: Option<i64>,
    pub total_active_ms: Option<i64>,
    pub total_gross_chars: Option<i64>,
    pub total_correct_chars: Option<i64>,
    pub total_errors: Option<i64>,
    pub total_latency_ms: Option<f64>,
    pub total_latency_samples: Option<i64>,
    pub keys_practiced: Option<Vec<String>>,
    pub key_counts: Option<BTreeMap<String, i64>>,
}

/// Estado interno completo — formato de `to_internal`/`reconstruct` (F3).
#[derive(Debug, Clone)]
pub struct DailyMetricsAggregateInternal {
    pub user_id: SessionId,
    pub layout: Layout,
    pub date: String,
    pub sessions_completed: i64,
    pub total_active_ms: i64,
    pub total_gross_chars: i64,
    pub total_correct_chars: i64,
    pub total_errors: i64,
    pub total_latency_ms: f64,
    pub total_latency_samples: i64,
    pub keys: Vec<String>,
    pub key_counts: BTreeMap<String, i64>,
}

/// Agregado diário. Imutável (`merge` devolve novo agregado).
#[derive(Debug, Clone)]
pub struct DailyMetricsAggregate {
    user_id: SessionId,
    layout: Layout,
    date: String,
    sessions_completed: i64,
    total_active_ms: i64,
    total_gross_chars: i64,
    total_correct_chars: i64,
    total_errors: i64,
    total_latency_ms: f64,
    total_latency_samples: i64,
    keys: Vec<String>,
    key_counts: BTreeMap<String, i64>,
}

impl DailyMetricsAggregate {
    /// Cria validado (defaults: contadores 0, sem chaves).
    pub fn create(props: DailyMetricsAggregateProps) -> Result<Self, ValidationError> {
        if !local_date_regex().is_match(&props.date) {
            return Err(ValidationError::new(
                "date deve ser um dia calendário local YYYY-MM-DD (RN37)",
            ));
        }
        Ok(Self {
            user_id: props.user_id,
            layout: props.layout,
            date: props.date,
            sessions_completed: props.sessions_completed.unwrap_or(0),
            total_active_ms: props.total_active_ms.unwrap_or(0),
            total_gross_chars: props.total_gross_chars.unwrap_or(0),
            total_correct_chars: props.total_correct_chars.unwrap_or(0),
            total_errors: props.total_errors.unwrap_or(0),
            total_latency_ms: props.total_latency_ms.unwrap_or(0.0),
            total_latency_samples: props.total_latency_samples.unwrap_or(0),
            keys: props.keys_practiced.unwrap_or_default(),
            key_counts: props.key_counts.unwrap_or_default(),
        })
    }

    /// Reidrata do storage (F3) sem revalidação.
    pub fn reconstruct(internal: DailyMetricsAggregateInternal) -> Self {
        Self {
            user_id: internal.user_id,
            layout: internal.layout,
            date: internal.date,
            sessions_completed: internal.sessions_completed,
            total_active_ms: internal.total_active_ms,
            total_gross_chars: internal.total_gross_chars,
            total_correct_chars: internal.total_correct_chars,
            total_errors: internal.total_errors,
            total_latency_ms: internal.total_latency_ms,
            total_latency_samples: internal.total_latency_samples,
            keys: internal.keys,
            key_counts: internal.key_counts,
        }
    }

    /// RN35 - incorpora uma sessão concluída ao dia. Chaves vazias são
    /// ignoradas (como no `Set` da referência: `key.length > 0`).
    pub fn merge(&self, session: &SessionMetrics, keys: &[String]) -> Self {
        let mut next_keys = self.keys.clone();
        let mut next_counts = self.key_counts.clone();
        for key in keys {
            if !key.is_empty() {
                if !next_keys.iter().any(|k| k == key) {
                    next_keys.push(key.clone());
                }
                *next_counts.entry(key.clone()).or_insert(0) += 1;
            }
        }

        Self {
            user_id: self.user_id.clone(),
            layout: self.layout,
            date: self.date.clone(),
            sessions_completed: self.sessions_completed + 1,
            total_active_ms: self.total_active_ms + session.active_duration_ms(),
            total_gross_chars: self.total_gross_chars + session.characters_typed(),
            total_correct_chars: self.total_correct_chars + session.correct_characters(),
            total_errors: self.total_errors + session.incorrect_characters(),
            total_latency_ms: self.total_latency_ms
                + session.average_latency_ms() * session.characters_typed() as f64,
            total_latency_samples: self.total_latency_samples + session.characters_typed(),
            keys: next_keys,
            key_counts: next_counts,
        }
    }

    /// RN35 - teclas praticadas no dia (ordem de inserção, como o `Set` do JS).
    pub fn keys_practiced(&self) -> &[String] {
        &self.keys
    }

    /// RN34 - contagem de acionamentos por tecla no dia (mapa de calor).
    pub fn key_counts_by_key(&self) -> &BTreeMap<String, i64> {
        &self.key_counts
    }

    /// RN35 - netWpm do dia (palavras/5 chars por minuto ativo).
    pub fn net_wpm(&self) -> f64 {
        if self.total_active_ms == 0 {
            return 0.0;
        }
        (self.total_correct_chars as f64 / CHARS_PER_WORD)
            / (self.total_active_ms as f64 / MS_PER_MINUTE as f64)
    }

    /// RN35 - precisão do dia.
    pub fn accuracy(&self) -> f64 {
        if self.total_gross_chars == 0 {
            return 0.0;
        }
        self.total_correct_chars as f64 / self.total_gross_chars as f64
    }

    /// RN35 - latência média do dia.
    pub fn average_latency_ms(&self) -> f64 {
        if self.total_latency_samples == 0 {
            return 0.0;
        }
        self.total_latency_ms / self.total_latency_samples as f64
    }

    pub fn user_id(&self) -> &SessionId {
        &self.user_id
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn date(&self) -> &str {
        &self.date
    }

    pub fn sessions_completed(&self) -> i64 {
        self.sessions_completed
    }

    pub fn total_active_ms(&self) -> i64 {
        self.total_active_ms
    }

    pub fn total_gross_chars(&self) -> i64 {
        self.total_gross_chars
    }

    pub fn total_correct_chars(&self) -> i64 {
        self.total_correct_chars
    }

    pub fn total_errors(&self) -> i64 {
        self.total_errors
    }

    pub fn total_latency_ms(&self) -> f64 {
        self.total_latency_ms
    }

    pub fn total_latency_samples(&self) -> i64 {
        self.total_latency_samples
    }

    pub fn to_internal(&self) -> DailyMetricsAggregateInternal {
        DailyMetricsAggregateInternal {
            user_id: self.user_id.clone(),
            layout: self.layout,
            date: self.date.clone(),
            sessions_completed: self.sessions_completed,
            total_active_ms: self.total_active_ms,
            total_gross_chars: self.total_gross_chars,
            total_correct_chars: self.total_correct_chars,
            total_errors: self.total_errors,
            total_latency_ms: self.total_latency_ms,
            total_latency_samples: self.total_latency_samples,
            keys: self.keys.clone(),
            key_counts: self.key_counts.clone(),
        }
    }
}

fn local_date_regex() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\d{4}-\d{2}-\d{2}$").expect("regex de data local é válida por construção")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{SessionMetrics, SessionMetricsProps};

    fn user_id() -> SessionId {
        SessionId::generate()
    }

    fn abnt2() -> Layout {
        Layout::create("ABNT2").unwrap()
    }

    fn session_metrics(minutes_active: i64) -> SessionMetrics {
        SessionMetrics::create(SessionMetricsProps {
            characters_typed: 100,
            correct_characters: 95,
            incorrect_characters: 5,
            corrected_errors: 0,
            final_uncorrected_errors: 5,
            accuracy: 0.95,
            gross_wpm: 40.0,
            net_wpm: 38.0,
            active_duration_ms: minutes_active * 60_000,
            average_latency_ms: 400.0,
        })
        .unwrap()
    }

    fn day() -> DailyMetricsAggregate {
        DailyMetricsAggregate::create(DailyMetricsAggregateProps {
            user_id: user_id(),
            layout: abnt2(),
            date: "2026-01-01".to_string(),
            sessions_completed: None,
            total_active_ms: None,
            total_gross_chars: None,
            total_correct_chars: None,
            total_errors: None,
            total_latency_ms: None,
            total_latency_samples: None,
            keys_practiced: None,
            key_counts: None,
        })
        .unwrap()
    }

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn rn35_merge_acumula_contadores_somaveis() {
        let merged = day()
            .merge(&session_metrics(1), &keys(&["a", "b"]))
            .merge(&session_metrics(1), &keys(&["b", "c"]));

        assert_eq!(merged.sessions_completed(), 2);
        assert_eq!(merged.total_active_ms(), 120_000);
        assert_eq!(merged.total_gross_chars(), 200);
        assert_eq!(merged.total_correct_chars(), 190);
        assert_eq!(merged.total_errors(), 10);
        assert_eq!(merged.total_latency_ms(), 80_000.0);
        assert_eq!(merged.total_latency_samples(), 200);
        let mut sorted = merged.keys_practiced().to_vec();
        sorted.sort();
        assert_eq!(sorted, keys(&["a", "b", "c"]));
    }

    #[test]
    fn rn34_merge_acumula_contagem_por_tecla() {
        let merged = day()
            .merge(&session_metrics(1), &keys(&["a", "a", "b"]))
            .merge(&session_metrics(1), &keys(&["a", "c"]));

        let counts = merged.key_counts_by_key();
        assert_eq!(counts.get("a"), Some(&3));
        assert_eq!(counts.get("b"), Some(&1));
        assert_eq!(counts.get("c"), Some(&1));
    }

    #[test]
    fn rn35_derivacoes_do_dia() {
        let merged = day().merge(&session_metrics(1), &keys(&["a"]));
        // (95/5) palavras / 1 min = 19
        assert!((merged.net_wpm() - 19.0).abs() < 1e-10);
        assert!((merged.accuracy() - 0.95).abs() < 1e-10);
        assert!((merged.average_latency_ms() - 400.0).abs() < 1e-10);
    }

    #[test]
    fn rn35_derivacoes_com_zero_pratica_nao_dividem_por_zero() {
        let d = day();
        assert_eq!(d.net_wpm(), 0.0);
        assert_eq!(d.accuracy(), 0.0);
        assert_eq!(d.average_latency_ms(), 0.0);
    }

    #[test]
    fn rn37_date_valida_formato_local() {
        let invalid = DailyMetricsAggregate::create(DailyMetricsAggregateProps {
            date: "01/01/2026".to_string(),
            ..day_props()
        });
        assert!(invalid.is_err());

        let valid = DailyMetricsAggregate::create(DailyMetricsAggregateProps {
            date: "2026-01-01".to_string(),
            ..day_props()
        });
        assert!(valid.is_ok());
    }

    fn day_props() -> DailyMetricsAggregateProps {
        DailyMetricsAggregateProps {
            user_id: user_id(),
            layout: abnt2(),
            date: "2026-01-01".to_string(),
            sessions_completed: None,
            total_active_ms: None,
            total_gross_chars: None,
            total_correct_chars: None,
            total_errors: None,
            total_latency_ms: None,
            total_latency_samples: None,
            keys_practiced: None,
            key_counts: None,
        }
    }

    #[test]
    fn rn11_agregacao_isolada_por_layout() {
        let us_intl = Layout::create("US-INTERNATIONAL").unwrap();
        let abnt2_day = day().merge(&session_metrics(1), &keys(&["a", "b", "c"]));
        let us_day = DailyMetricsAggregate::create(DailyMetricsAggregateProps {
            layout: us_intl,
            ..day_props()
        })
        .unwrap();

        assert!(abnt2_day.keys_practiced().contains(&"c".to_string()));
        assert!(!us_day.keys_practiced().contains(&"c".to_string()));
        assert_eq!(abnt2_day.sessions_completed(), 1);
        assert_eq!(us_day.sessions_completed(), 0);
    }

    #[test]
    fn merge_ignora_chaves_vazias() {
        let merged = day().merge(&session_metrics(1), &keys(&["", "a", ""]));
        assert_eq!(merged.keys_practiced(), &keys(&["a"]));
    }
}
