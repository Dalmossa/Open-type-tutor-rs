//! Engines de domínio — port de `src/domain/services/` (F1.2–F1.4):
//! MetricsEngine, AdaptiveLessonEngine, MasteryProximityIndex, ProgressionEngine,
//! PedagogicalProgressionEngine, LessonPerformanceEngine.

pub mod metrics_engine;

pub use metrics_engine::MetricsEngine;
