//! Engines de domínio — port de `src/domain/services/` (F1.2–F1.4):
//! MetricsEngine, AdaptiveLessonEngine, MasteryProximityIndex, ProgressionEngine,
//! PedagogicalProgressionEngine, LessonPerformanceEngine.

pub mod adaptive_lesson_engine;
pub mod lesson_performance_engine;
pub mod mastery_proximity_index;
pub mod metrics_engine;
pub mod pedagogical_progression_engine;
pub mod progression_engine;

pub use adaptive_lesson_engine::{AdaptiveLessonEngine, ReinforcementLessonError};
pub use lesson_performance_engine::{
    LessonPerformanceInput, LessonPerformanceStatus, compute_lesson_performance_status,
};
pub use mastery_proximity_index::MasteryProximityIndex;
pub use metrics_engine::MetricsEngine;
pub use pedagogical_progression_engine::{NextLessonResult, PedagogicalProgressionEngine, Reason};
pub use progression_engine::{LessonCompletionData, ProgressionEngine};
