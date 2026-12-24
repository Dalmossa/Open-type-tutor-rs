//! LessonPerformanceEngine — port de
//! `src/domain/services/LessonPerformanceEngine.ts`.
//!
//! RN32: status visual por lição. Precedência: MASTERED (best ≥ 0.95) > REVIEW
//! (≥2 tentativas e last < 0.60) > PRACTICING. REVIEW nunca é aplicado na
//! primeira tentativa (guarda `LESSON_REVIEW_MIN_ATTEMPTS`). Limiares
//! centralizados em `AdaptiveParams` (§26).

use serde::Serialize;

use crate::config::AdaptiveParams;

/// Status de performance da lição (valores de wire da referência).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum LessonPerformanceStatus {
    #[serde(rename = "NOT_STARTED")]
    NotStarted,
    #[serde(rename = "MASTERED")]
    Mastered,
    #[serde(rename = "REVIEW")]
    Review,
    #[serde(rename = "PRACTICING")]
    Practicing,
}

/// Entrada do cálculo — espelho de `LessonPerformanceInput`.
#[derive(Debug, Clone, Copy)]
pub struct LessonPerformanceInput {
    pub attempts: i64,
    pub best_accuracy: f64,
    pub last_accuracy: f64,
}

/// RN32 - status visual por lição (função livre, como na referência).
pub fn compute_lesson_performance_status(
    input: &LessonPerformanceInput,
) -> LessonPerformanceStatus {
    let params = AdaptiveParams::defaults();

    if input.attempts == 0 {
        return LessonPerformanceStatus::NotStarted;
    }

    if input.best_accuracy >= params.lesson_mastery_accuracy {
        return LessonPerformanceStatus::Mastered;
    }

    if input.attempts >= params.lesson_review_min_attempts
        && input.last_accuracy < params.lesson_review_accuracy
    {
        return LessonPerformanceStatus::Review;
    }

    LessonPerformanceStatus::Practicing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rn32_sem_tentativas_nao_started() {
        let input = LessonPerformanceInput {
            attempts: 0,
            best_accuracy: 0.0,
            last_accuracy: 0.0,
        };
        assert_eq!(
            compute_lesson_performance_status(&input),
            LessonPerformanceStatus::NotStarted
        );
    }

    #[test]
    fn rn32_best_across_above_mastery_wins_even_with_weak_last() {
        let input = LessonPerformanceInput {
            attempts: 3,
            best_accuracy: 0.97,
            last_accuracy: 0.5,
        };
        assert_eq!(
            compute_lesson_performance_status(&input),
            LessonPerformanceStatus::Mastered
        );
    }

    #[test]
    fn rn32_attempts_ge_2_and_last_below_060_is_review() {
        let input = LessonPerformanceInput {
            attempts: 2,
            best_accuracy: 0.8,
            last_accuracy: 0.5,
        };
        assert_eq!(
            compute_lesson_performance_status(&input),
            LessonPerformanceStatus::Review
        );
    }

    #[test]
    fn rn32_primeira_tentativa_fraca_nao_e_review() {
        // Guarda attempts ≥ 2 (LESSON_REVIEW_MIN_ATTEMPTS).
        let input = LessonPerformanceInput {
            attempts: 1,
            best_accuracy: 0.5,
            last_accuracy: 0.5,
        };
        assert_eq!(
            compute_lesson_performance_status(&input),
            LessonPerformanceStatus::Practicing
        );
    }

    #[test]
    fn rn32_caso_contrario_practicing() {
        let input = LessonPerformanceInput {
            attempts: 2,
            best_accuracy: 0.8,
            last_accuracy: 0.7,
        };
        assert_eq!(
            compute_lesson_performance_status(&input),
            LessonPerformanceStatus::Practicing
        );
    }
}
