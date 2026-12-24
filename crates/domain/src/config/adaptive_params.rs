//! Port de `src/domain/config/adaptiveParams.ts` — parâmetros do motor adaptativo.
//!
//! Fonte única dos limiares pedagógicos (RN09/RN10/RN19/RN22/RN33/RN34/RN36).
//! [`AdaptiveParams::defaults`] é o objeto `adaptiveParams` da referência; o
//! `AdaptiveLessonEngine` aceita params sobrepostos (convenção do construtor
//! da referência, que recebe `params = adaptiveParams`).

/// Parâmetros adaptativos do produto (RN01–RN40).
#[derive(Debug, Clone, PartialEq)]
pub struct AdaptiveParams {
    // Pools de reforço (RN19 / PRD §24.1). LEARNING é derivado por subtração
    // (1 - weak - consolidating - mastered), nunca paramétrico.
    pub weak_pool_weight: f64,
    pub consolidating_pool_weight: f64,
    pub mastered_pool_weight: f64,

    // RN09 — critérios de mastery por tecla.
    pub mastery_accuracy: f64,
    pub mastery_attempts: i64,
    pub mastery_latency_ms: i64,
    pub mastery_consecutive_sessions: i64,

    // RN08 — tecla com menos tentativas é UNKNOWN.
    pub unknown_attempts: i64,

    // Referência de latência para `latencyScore` (PRD §16.5).
    pub latency_reference_ms: i64,

    // RN08/RN09 — faixas de classificação por WeakKeyScore.
    pub weak_threshold: f64,
    pub consolidating_threshold: f64,

    // Decaimento de recência (RecencyScore).
    pub recency_lambda: f64,

    // PRD §24.3 — alvo de caracteres da lição de reforço.
    pub reinforcement_target_characters: i64,

    // RN21/PRD — epsilon de duração ativa (evita divisão por zero no WPM).
    pub active_duration_epsilon_ms: i64,

    // RN32 — status de performance por lição.
    pub lesson_mastery_accuracy: f64,
    pub lesson_review_accuracy: f64,
    pub lesson_review_min_attempts: i64,

    // RN33 — pacing de prática: bloco de 15 min de prática ativa → pausa mínima
    // de 3 min (micro-pausa).
    pub practice_block_duration_ms: i64,
    pub min_break_duration_ms: i64,

    // RN34 — macro-pausa: após N lições completadas → pausa longa (3 aulas → 3h).
    pub macro_lessons_threshold: i64,
    pub macro_break_duration_ms: i64,
    pub macro_break_enabled: bool,

    // RN36 — MasteryProximityIndex: pesos da distância à maestria (Σ = 1, PRD §26).
    pub mpi_w_accuracy: f64,
    pub mpi_w_latency: f64,
    pub mpi_w_streak: f64,
    pub mpi_w_attempts: f64,

    // RN36 — faixas do índice para a UI (nunca cor sozinha — rótulo junto).
    pub mpi_band_far_threshold: f64,
    pub mpi_band_close_threshold: f64,
    pub mpi_band_verge_threshold: f64,

    // RN22 — janela de dados insuficiente: sessão com menos de 3s ativos ou
    // 5 caracteres não gera WPM.
    pub insufficient_data_min_duration_ms: i64,
    pub insufficient_data_min_chars: i64,

    // RN35 — janelas de tendência do dashboard (períodos agregáveis, em dias).
    pub dashboard_trend_windows_days: [i64; 3],
    pub dashboard_heatmap_window_days: i64,

    // RN10 (PRD §19) — regressão: tecla MASTERED entra em regressão após N
    // sessões consecutivas não mastery-approved. Valor distinto de
    // `mastery_consecutive_sessions` (promoção); os dois contadores nunca sobem
    // juntos (PRD §19).
    pub mastery_regression_sessions: i64,

    // PRD §24.1 — piso de ruído de ponto flutuante: pool derivado com peso ~0
    // (LEARNING subtraído de 1.0) não é reforço real, e resto ~0 é empate no
    // desempate do maior resto (RN19). Tolerâncias numéricas, não pesos
    // pedagógicos.
    pub min_pool_weight_epsilon: f64,
    pub pool_remainder_tie_epsilon: f64,

    // Progressão de nível: quantas lições completadas sobem um nível.
    pub lessons_per_level: i64,

    // PRD §16.5 — pesos do WeakKeyScore (Σ = 1).
    pub weak_key_score_w_error_rate: f64,
    pub weak_key_score_w_latency: f64,
    pub weak_key_score_w_recency: f64,
}

impl AdaptiveParams {
    /// Defaults do produto — idênticos ao objeto `adaptiveParams` da referência
    /// (`src/domain/config/adaptiveParams.ts`).
    pub fn defaults() -> Self {
        Self {
            weak_pool_weight: 0.6,
            consolidating_pool_weight: 0.25,
            mastered_pool_weight: 0.15,
            mastery_accuracy: 0.95,
            mastery_attempts: 30,
            mastery_latency_ms: 500,
            mastery_consecutive_sessions: 3,
            unknown_attempts: 5,
            latency_reference_ms: 500,
            weak_threshold: 0.7,
            consolidating_threshold: 0.4,
            recency_lambda: 0.1,
            reinforcement_target_characters: 150,
            active_duration_epsilon_ms: 1000,
            lesson_mastery_accuracy: 0.95,
            lesson_review_accuracy: 0.6,
            lesson_review_min_attempts: 2,
            practice_block_duration_ms: 900_000,
            min_break_duration_ms: 180_000,
            macro_lessons_threshold: 3,
            macro_break_duration_ms: 10_800_000,
            macro_break_enabled: true,
            mpi_w_accuracy: 0.35,
            mpi_w_latency: 0.25,
            mpi_w_streak: 0.25,
            mpi_w_attempts: 0.15,
            mpi_band_far_threshold: 0.2,
            mpi_band_close_threshold: 0.5,
            mpi_band_verge_threshold: 0.8,
            insufficient_data_min_duration_ms: 3_000,
            insufficient_data_min_chars: 5,
            dashboard_trend_windows_days: [7, 30, 90],
            dashboard_heatmap_window_days: 7,
            mastery_regression_sessions: 3,
            min_pool_weight_epsilon: 0.000001,
            pool_remainder_tie_epsilon: 0.0001,
            lessons_per_level: 3,
            weak_key_score_w_error_rate: 0.5,
            weak_key_score_w_latency: 0.3,
            weak_key_score_w_recency: 0.2,
        }
    }
}

impl Default for AdaptiveParams {
    fn default() -> Self {
        Self::defaults()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_espelham_o_objeto_adaptiveparams_da_referencia() {
        // Espelho literal de adaptiveParams.ts — qualquer divergência aqui é
        // bug de port (os parâmetros são contrato pedagógico, não implementação).
        let p = AdaptiveParams::defaults();
        assert_eq!(p.weak_pool_weight, 0.6);
        assert_eq!(p.consolidating_pool_weight, 0.25);
        assert_eq!(p.mastered_pool_weight, 0.15);
        assert_eq!(p.mastery_accuracy, 0.95);
        assert_eq!(p.mastery_attempts, 30);
        assert_eq!(p.mastery_latency_ms, 500);
        assert_eq!(p.mastery_consecutive_sessions, 3);
        assert_eq!(p.unknown_attempts, 5);
        assert_eq!(p.latency_reference_ms, 500);
        assert_eq!(p.weak_threshold, 0.7);
        assert_eq!(p.consolidating_threshold, 0.4);
        assert_eq!(p.recency_lambda, 0.1);
        assert_eq!(p.reinforcement_target_characters, 150);
        assert_eq!(p.active_duration_epsilon_ms, 1000);
        assert_eq!(p.lesson_mastery_accuracy, 0.95);
        assert_eq!(p.lesson_review_accuracy, 0.6);
        assert_eq!(p.lesson_review_min_attempts, 2);
        assert_eq!(p.practice_block_duration_ms, 900_000);
        assert_eq!(p.min_break_duration_ms, 180_000);
        assert_eq!(p.macro_lessons_threshold, 3);
        assert_eq!(p.macro_break_duration_ms, 10_800_000);
        assert!(p.macro_break_enabled);
        assert_eq!(p.mpi_w_accuracy, 0.35);
        assert_eq!(p.mpi_w_latency, 0.25);
        assert_eq!(p.mpi_w_streak, 0.25);
        assert_eq!(p.mpi_w_attempts, 0.15);
        assert_eq!(p.mpi_band_far_threshold, 0.2);
        assert_eq!(p.mpi_band_close_threshold, 0.5);
        assert_eq!(p.mpi_band_verge_threshold, 0.8);
        assert_eq!(p.insufficient_data_min_duration_ms, 3_000);
        assert_eq!(p.insufficient_data_min_chars, 5);
        assert_eq!(p.dashboard_trend_windows_days, [7, 30, 90]);
        assert_eq!(p.dashboard_heatmap_window_days, 7);
        assert_eq!(p.mastery_regression_sessions, 3);
        assert_eq!(p.min_pool_weight_epsilon, 0.000001);
        assert_eq!(p.pool_remainder_tie_epsilon, 0.0001);
        assert_eq!(p.lessons_per_level, 3);
        assert_eq!(p.weak_key_score_w_error_rate, 0.5);
        assert_eq!(p.weak_key_score_w_latency, 0.3);
        assert_eq!(p.weak_key_score_w_recency, 0.2);
    }

    #[test]
    fn pesos_do_weak_key_score_summary_um() {
        // PRD §16.5 — Σ = 1.
        let p = AdaptiveParams::defaults();
        let soma =
            p.weak_key_score_w_error_rate + p.weak_key_score_w_latency + p.weak_key_score_w_recency;
        assert!((soma - 1.0).abs() < 1e-12, "soma = {soma}");
    }

    #[test]
    fn pesos_do_mpi_summary_um() {
        // RN36 / PRD §26 — Σ = 1.
        let p = AdaptiveParams::defaults();
        let soma = p.mpi_w_accuracy + p.mpi_w_latency + p.mpi_w_streak + p.mpi_w_attempts;
        assert!((soma - 1.0).abs() < 1e-12, "soma = {soma}");
    }
}
