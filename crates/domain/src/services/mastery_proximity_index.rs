//! MasteryProximityIndex — port de `src/domain/services/MasteryProximityIndex.ts`.
//!
//! RN36: distância ao envelope da regra de mastery (RN09), em [0,1], monótono:
//! `MPI = w_acc·min(1, keyAccuracy/MASTERY_ACCURACY) + w_lat·latTerm +
//! w_streak·min(1, streak/MASTERY_CONSECUTIVE_SESSIONS) +
//! w_attempts·min(1, attempts/MASTERY_ATTEMPTS)`, com `latTerm = 0` quando
//! `averageLatencyMs = 0` (sem dados de latência não credita), senão
//! `clamp(1 − averageLatencyMs/MASTERY_LATENCY_MS, 0, 1)`. Σw = 1 (PRD §26).
//! Satura em 1,0 conforme os 4 gates do RN09 são satisfeitos.

use crate::config::AdaptiveParams;
use crate::entities::KeyPerformance;

/// Motor estático (como na referência).
pub struct MasteryProximityIndex;

impl MasteryProximityIndex {
    /// RN36 - índice de proximidade da maestria para uma tecla.
    pub fn compute(kp: &KeyPerformance) -> f64 {
        if kp.attempts() == 0 {
            // Tecla nunca praticada → distância máxima do envelope de mastery.
            return 0.0;
        }
        let params = AdaptiveParams::defaults();

        let accuracy_term = (kp.key_accuracy() / params.mastery_accuracy).min(1.0);
        let latency_term = if kp.average_latency_ms() == 0.0 {
            0.0
        } else {
            (1.0 - kp.average_latency_ms() / params.mastery_latency_ms as f64).clamp(0.0, 1.0)
        };
        let streak_term = (kp.consecutive_mastery_sessions() as f64
            / params.mastery_consecutive_sessions as f64)
            .min(1.0);
        let attempts_term = (kp.attempts() as f64 / params.mastery_attempts as f64).min(1.0);

        params.mpi_w_accuracy * accuracy_term
            + params.mpi_w_latency * latency_term
            + params.mpi_w_streak * streak_term
            + params.mpi_w_attempts * attempts_term
    }

    /// RN36 - faixas para a UI (nunca cor sozinha — rótulo junto).
    pub fn band(score: f64) -> &'static str {
        let params = AdaptiveParams::defaults();
        if score < params.mpi_band_far_threshold {
            "longe"
        } else if score < params.mpi_band_close_threshold {
            "em progresso"
        } else if score < params.mpi_band_verge_threshold {
            "próximo"
        } else {
            "às vésperas"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{KeyPerformanceProps, MasteryState};
    use crate::value_objects::{Layout, SessionId};

    fn key(
        attempts: i64,
        errors: i64,
        average_latency_ms: f64,
        consecutive: i64,
    ) -> KeyPerformance {
        KeyPerformance::create(KeyPerformanceProps {
            id: None,
            user_id: SessionId::generate(),
            logical_key: "a".to_string(),
            layout: Layout::create("ABNT2").unwrap(),
            attempts: Some(attempts),
            errors: Some(errors),
            average_latency_ms: Some(average_latency_ms),
            last_practiced_at: None,
            consecutive_mastery_sessions: Some(consecutive),
            regression_sessions: None,
            mastery_state: Some(MasteryState::Unknown),
        })
        .unwrap()
    }

    #[test]
    fn rn36_mpi_satura_em_1_conforme_latencia_tende_a_zero() {
        // Gates RN09: acc ≥ 95% | attempts ≥ 30 | avgLatency ≤ 500ms | streak ≥ 3.
        let candidate = key(30, 0, 1.0, 3);
        let mpi = MasteryProximityIndex::compute(&candidate);
        assert!(mpi <= 1.0);
        assert!(mpi > 0.99);
        let params = AdaptiveParams::defaults();
        assert!(mpi > params.mpi_band_verge_threshold);
    }

    #[test]
    fn rn36_mpi_nao_atinge_1_quando_qualquer_gate_falha() {
        let missing_streak = key(30, 0, 1.0, 2);
        let missing_attempts = key(29, 0, 1.0, 3);
        let missing_accuracy = key(30, 2, 1.0, 3); // accuracy 93,3% < 95%
        let missing_latency_gate = key(30, 0, 1000.0, 3);

        for kp in [
            missing_streak,
            missing_attempts,
            missing_accuracy,
            missing_latency_gate,
        ] {
            assert!(MasteryProximityIndex::compute(&kp) < 1.0);
        }
    }

    #[test]
    fn rn36_lat_term_e_zero_sem_dados_de_latencia() {
        // MPI = w_acc·1 + w_lat·0 + w_streak·1 + w_attempts·1 = 0.75
        let no_latency = key(30, 0, 0.0, 3);
        assert!((MasteryProximityIndex::compute(&no_latency) - 0.75).abs() < 1e-10);
    }

    #[test]
    fn rn36_mpi_e_monotonico() {
        // Melhorar em qualquer dimensão não reduz o índice.
        let base = key(20, 4, 600.0, 1);
        let base_mpi = MasteryProximityIndex::compute(&base);

        let better_accuracy = key(20, 0, 600.0, 1);
        let better_latency = key(20, 4, 200.0, 1);
        let better_streak = key(20, 4, 600.0, 2);
        let better_attempts = key(25, 4, 600.0, 1);

        for kp in [
            better_accuracy,
            better_latency,
            better_streak,
            better_attempts,
        ] {
            assert!(MasteryProximityIndex::compute(&kp) >= base_mpi);
        }
    }

    #[test]
    fn rn36_pesos_somam_um_e_indice_em_0_1() {
        let params = AdaptiveParams::defaults();
        let sum = params.mpi_w_accuracy
            + params.mpi_w_latency
            + params.mpi_w_streak
            + params.mpi_w_attempts;
        assert!((sum - 1.0).abs() < 1e-10);

        let fresh = key(0, 0, 0.0, 0);
        assert_eq!(MasteryProximityIndex::compute(&fresh), 0.0);
    }

    #[test]
    fn rn36_band_classifica_o_indice() {
        assert_eq!(MasteryProximityIndex::band(0.19), "longe");
        assert_eq!(MasteryProximityIndex::band(0.2), "em progresso");
        assert_eq!(MasteryProximityIndex::band(0.5), "próximo");
        assert_eq!(MasteryProximityIndex::band(0.8), "às vésperas");
        assert_eq!(MasteryProximityIndex::band(1.0), "às vésperas");
        assert_eq!(MasteryProximityIndex::band(0.49), "em progresso");
        assert_eq!(MasteryProximityIndex::band(0.79), "próximo");
    }
}
