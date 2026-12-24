//! DTOs do dashboard (Fase 9 — RN34–RN37, ADR-020) — espelhos de
//! `src/application/dtos/DashboardDTOs.ts`. Respostas dos
//! `GET /me/dashboard/*`.

use domain::entities::MasteryState;
use serde::Serialize;

/// KPIs do painel de hábitos (janela 30d).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardKpi {
    #[serde(with = "domain::wire::parity_f64")]
    pub net_wpm: f64,
    /// 0..1
    #[serde(with = "domain::wire::parity_f64")]
    pub accuracy: f64,
    pub average_latency_ms: i64,
    pub sessions_completed: i64,
    pub days_active: i64,
    pub keys_practiced: i64,
}

/// Ponto da série diária (janela 90d).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardTrendPoint {
    /// YYYY-MM-DD local do usuário (RN37).
    pub date: String,
    #[serde(with = "domain::wire::parity_f64")]
    pub net_wpm: f64,
    #[serde(with = "domain::wire::parity_f64")]
    pub accuracy: f64,
    pub average_latency_ms: i64,
    pub sessions_completed: i64,
}

/// Chave do mapa de calor (janela 7d).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardHeatmapKey {
    pub logical_key: String,
    /// Acionamentos na janela (RN34).
    pub count: i64,
    /// Dias distintos com prática na janela (RN34).
    pub active_days: i64,
}

/// `GetDashboardHabitsResponseDTO`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetDashboardHabitsResponse {
    pub kpis: DashboardKpi,
    pub trend: Vec<DashboardTrendPoint>,
    pub heatmap: Vec<DashboardHeatmapKey>,
}

/// Distribuição por estado de mastery — as chaves JSON são os próprios nomes
/// de wire dos estados (caixa alta).
#[derive(Debug, Clone, Serialize)]
pub struct DashboardCountsByState {
    #[serde(rename = "UNKNOWN")]
    pub unknown: i64,
    #[serde(rename = "LEARNING")]
    pub learning: i64,
    #[serde(rename = "CONSOLIDATING")]
    pub consolidating: i64,
    #[serde(rename = "MASTERED")]
    pub mastered: i64,
    #[serde(rename = "WEAK")]
    pub weak: i64,
}

/// Transição da timeline de mastery.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardMasteryTransition {
    pub logical_key: String,
    /// YYYY-MM-DD local do usuário (RN37).
    pub date: String,
    pub from: MasteryState,
    pub to: MasteryState,
}

/// `GetDashboardMasteryResponseDTO`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetDashboardMasteryResponse {
    pub transitions: Vec<DashboardMasteryTransition>,
    pub counts_by_state: DashboardCountsByState,
}

/// Chave de proximidade da maestria (RN36).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardProximityKey {
    pub logical_key: String,
    /// [0,1] (RN36), arredondado em 2 casas como na referência.
    #[serde(with = "domain::wire::parity_f64")]
    pub mpi: f64,
    /// Rótulo pt-BR junto da cor (cor nunca sozinha — RN36).
    pub band: String,
}

/// `GetDashboardProximityResponseDTO`.
#[derive(Debug, Clone, Serialize)]
pub struct GetDashboardProximityResponse {
    pub keys: Vec<DashboardProximityKey>,
}
