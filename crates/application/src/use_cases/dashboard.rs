//! Dashboard (Fase 9 — RN34–RN37, ADR-020): GetDashboardHabits,
//! GetDashboardMastery e GetDashboardProximity — port de
//! `src/application/use-cases/{GetDashboardHabits,GetDashboardMastery,GetDashboardProximity,dashboardWindows}.ts`.
//!
//! Só lê agregados pré-computados (RNF11). Janelas: KPIs 30d, tendência 90d
//! (última janela de `DASHBOARD_TREND_WINDOWS_DAYS`), heatmap 7d. Datas são
//! chaves locais (YYYY-MM-DD); o deslocamento usa aritmética de data UTC
//! (independe do relógio/fuso do servidor), como o `Date.UTC` da referência.
//!
//! Clock: a referência injeta `Clock` no construtor dos dois primeiros; o port
//! padroniza `now` como parâmetro de `execute` (ADR-029). GetDashboardProximity
//! não precisa de clock (MPI é função dos campos persistidos).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, Utc};
use domain::config::AdaptiveParams;
use domain::config::time_units::{CHARS_PER_WORD, MS_PER_MINUTE};
use domain::entities::MasteryState;
use domain::repositories::{
    DailyMetricsAggregateRepository, KeyMasteryTransitionRepository, KeyPerformanceRepository,
    UserProfileRepository,
};
use domain::services::MasteryProximityIndex;
use domain::value_objects::{Layout, SessionId, Timezone};

use crate::dtos::dashboard::{
    DashboardCountsByState, DashboardHeatmapKey, DashboardKpi, DashboardMasteryTransition,
    DashboardProximityKey, DashboardTrendPoint, GetDashboardHabitsResponse,
    GetDashboardMasteryResponse, GetDashboardProximityResponse,
};
use crate::error::UseCaseError;

/// RN35 - deslocamento de dia calendário local (YYYY-MM-DD). Datas são chaves
/// locais; o cálculo usa aritmética de data (equivalente ao `Date.UTC` da
/// referência — não depende do relógio/UTC do servidor).
///
/// Chaves inválidas voltam inalteradas (defensivo: as chaves nascem válidas —
/// regex em `DailyMetricsAggregate`/`Timezone::toLocalDateKey`).
pub fn shift_local_date(date_key: &str, days: i64) -> String {
    match NaiveDate::parse_from_str(date_key, "%Y-%m-%d") {
        Ok(date) => date
            .checked_add_signed(chrono::Duration::days(days))
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| date_key.to_string()),
        Err(_) => date_key.to_string(),
    }
}

/// Round em 2 casas com a semântica do `Math.round(x * 100) / 100` da
/// referência (metades para +∞ — `js_round`).
fn round_2_decimals(x: f64) -> f64 {
    domain::math::js_round(x * 100.0) as f64 / 100.0
}

/// RN34/RN35/RN37 - painel de hábitos: KPIs (30d), série diária (90d) e mapa
/// de calor por tecla (7d).
pub struct GetDashboardHabits {
    profile_repository: Arc<dyn UserProfileRepository>,
    aggregate_repository: Arc<dyn DailyMetricsAggregateRepository>,
}

impl GetDashboardHabits {
    pub fn new(
        profile_repository: Arc<dyn UserProfileRepository>,
        aggregate_repository: Arc<dyn DailyMetricsAggregateRepository>,
    ) -> Self {
        Self {
            profile_repository,
            aggregate_repository,
        }
    }

    pub fn execute(
        &self,
        user_id: &str,
        now: DateTime<Utc>,
    ) -> Result<GetDashboardHabitsResponse, UseCaseError> {
        let target_user_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;
        let (layout, timezone) = self.layout_and_timezone(&target_user_id)?;

        let local_today = timezone.to_local_date_key(now);
        let params = AdaptiveParams::defaults();
        let trend_days = *params.dashboard_trend_windows_days.last().unwrap_or(&90);
        let heatmap_days = params.dashboard_heatmap_window_days;

        let from_trend = shift_local_date(&local_today, -(trend_days - 1));
        let aggregates = self
            .aggregate_repository
            .find_by_user_between(&target_user_id, layout, &from_trend, &local_today)
            .map_err(UseCaseError::Storage)?;

        let trend = build_trend(&aggregates, &from_trend, &local_today, trend_days);
        let kpi_window_from = shift_local_date(&local_today, -(30 - 1));
        let kpis = build_kpis(&aggregates, &kpi_window_from);
        let heatmap_from = shift_local_date(&local_today, -(heatmap_days - 1));
        let heatmap = build_heatmap(&aggregates, &heatmap_from);

        Ok(GetDashboardHabitsResponse {
            kpis,
            trend,
            heatmap,
        })
    }

    fn layout_and_timezone(&self, user_id: &SessionId) -> Result<(Layout, Timezone), UseCaseError> {
        let profile = self
            .profile_repository
            .find_by_user_id(user_id)
            .map_err(UseCaseError::Storage)?;
        let layout = profile
            .as_ref()
            .map(|p| p.active_layout())
            .unwrap_or(Layout::Abnt2);
        let timezone = match &profile {
            Some(profile) => {
                Timezone::create(profile.timezone()).map_err(UseCaseError::Validation)?
            }
            None => Timezone::create_default(),
        };
        Ok((layout, timezone))
    }
}

fn build_trend(
    aggregates: &[domain::entities::DailyMetricsAggregate],
    from_date: &str,
    to_date: &str,
    days: i64,
) -> Vec<DashboardTrendPoint> {
    let mut by_date: HashMap<&str, &domain::entities::DailyMetricsAggregate> = HashMap::new();
    for aggregate in aggregates {
        by_date.insert(aggregate.date(), aggregate);
    }

    let mut points = Vec::new();
    let mut cursor = from_date.to_string();
    for _ in 0..days {
        if cursor.as_str() > to_date {
            break;
        }
        let aggregate = by_date.get(cursor.as_str()).copied();
        points.push(DashboardTrendPoint {
            date: cursor.clone(),
            net_wpm: aggregate.map_or(0.0, |a| round_2_decimals(a.net_wpm())),
            accuracy: aggregate.map_or(0.0, |a| a.accuracy()),
            average_latency_ms: aggregate
                .map_or(0, |a| domain::math::js_round(a.average_latency_ms())),
            sessions_completed: aggregate.map_or(0, |a| a.sessions_completed()),
        });
        cursor = shift_local_date(&cursor, 1);
    }
    points
}

fn build_kpis(
    aggregates: &[domain::entities::DailyMetricsAggregate],
    from_date: &str,
) -> DashboardKpi {
    let mut sessions_completed = 0i64;
    let mut total_active_ms = 0i64;
    let mut total_gross_chars = 0i64;
    let mut total_correct_chars = 0i64;
    let mut total_latency_ms = 0f64;
    let mut total_latency_samples = 0i64;
    let mut keys: HashSet<String> = HashSet::new();
    let mut active_dates: HashSet<&str> = HashSet::new();

    for aggregate in aggregates {
        if aggregate.date() < from_date {
            continue;
        }
        sessions_completed += aggregate.sessions_completed();
        total_active_ms += aggregate.total_active_ms();
        total_gross_chars += aggregate.total_gross_chars();
        total_correct_chars += aggregate.total_correct_chars();
        total_latency_ms += aggregate.total_latency_ms();
        total_latency_samples += aggregate.total_latency_samples();
        for key in aggregate.keys_practiced() {
            keys.insert(key.clone());
        }
        active_dates.insert(aggregate.date());
    }

    let net_wpm = if total_active_ms == 0 {
        0.0
    } else {
        total_correct_chars as f64
            / CHARS_PER_WORD
            / (total_active_ms as f64 / MS_PER_MINUTE as f64)
    };
    let accuracy = if total_gross_chars == 0 {
        0.0
    } else {
        total_correct_chars as f64 / total_gross_chars as f64
    };
    let average_latency_ms = if total_latency_samples == 0 {
        0.0
    } else {
        total_latency_ms / total_latency_samples as f64
    };

    DashboardKpi {
        net_wpm: round_2_decimals(net_wpm),
        accuracy,
        average_latency_ms: domain::math::js_round(average_latency_ms),
        sessions_completed,
        days_active: active_dates.len() as i64,
        keys_practiced: keys.len() as i64,
    }
}

fn build_heatmap(
    aggregates: &[domain::entities::DailyMetricsAggregate],
    from_date: &str,
) -> Vec<DashboardHeatmapKey> {
    // BTreeMap dá ordem determinística por tecla; o sort final reordena por
    // count desc + tecla asc (paridade com o `sort` da referência).
    let mut counts: BTreeMap<String, (i64, HashSet<String>)> = BTreeMap::new();

    for aggregate in aggregates {
        if aggregate.date() < from_date {
            continue;
        }
        for (key, count) in aggregate.key_counts_by_key() {
            let entry = counts
                .entry(key.clone())
                .or_insert_with(|| (0, HashSet::new()));
            entry.0 += count;
            entry.1.insert(aggregate.date().to_string());
        }
    }

    let mut keys: Vec<DashboardHeatmapKey> = counts
        .into_iter()
        .map(|(logical_key, (count, active_days))| DashboardHeatmapKey {
            logical_key,
            count,
            active_days: active_days.len() as i64,
        })
        .collect();

    keys.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.logical_key.cmp(&b.logical_key))
    });
    keys
}

/// RN09/RN10/RN36/RN37 - timeline de mudanças de mastery e distribuição atual
/// por estado (janela 90d). Isolado por userId (RN17) e layout ativo (RN11).
pub struct GetDashboardMastery {
    profile_repository: Arc<dyn UserProfileRepository>,
    key_performance_repository: Arc<dyn KeyPerformanceRepository>,
    transition_repository: Arc<dyn KeyMasteryTransitionRepository>,
}

impl GetDashboardMastery {
    pub fn new(
        profile_repository: Arc<dyn UserProfileRepository>,
        key_performance_repository: Arc<dyn KeyPerformanceRepository>,
        transition_repository: Arc<dyn KeyMasteryTransitionRepository>,
    ) -> Self {
        Self {
            profile_repository,
            key_performance_repository,
            transition_repository,
        }
    }

    pub fn execute(
        &self,
        user_id: &str,
        now: DateTime<Utc>,
    ) -> Result<GetDashboardMasteryResponse, UseCaseError> {
        let target_user_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;
        let profile = self
            .profile_repository
            .find_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;
        let layout = profile
            .as_ref()
            .map(|p| p.active_layout())
            .unwrap_or(Layout::Abnt2);
        let timezone = match &profile {
            Some(profile) => {
                Timezone::create(profile.timezone()).map_err(UseCaseError::Validation)?
            }
            None => Timezone::create_default(),
        };

        let local_today = timezone.to_local_date_key(now);
        let params = AdaptiveParams::defaults();
        let trend_days = *params.dashboard_trend_windows_days.last().unwrap_or(&90);
        let from_trend = shift_local_date(&local_today, -(trend_days - 1));

        let transitions = self
            .transition_repository
            .find_by_user_between(&target_user_id, &from_trend, &local_today)
            .map_err(UseCaseError::Storage)?;
        let performances = self
            .key_performance_repository
            .find_by_user_id_and_layout(&target_user_id, layout)
            .map_err(UseCaseError::Storage)?;

        Ok(GetDashboardMasteryResponse {
            transitions: transitions
                .iter()
                .map(|transition| DashboardMasteryTransition {
                    logical_key: transition.logical_key().to_string(),
                    date: transition.date().to_string(),
                    from: transition.from(),
                    to: transition.to(),
                })
                .collect(),
            counts_by_state: counts_by_state(&performances),
        })
    }
}

fn counts_by_state(performances: &[domain::entities::KeyPerformance]) -> DashboardCountsByState {
    let mut counts = DashboardCountsByState {
        unknown: 0,
        learning: 0,
        consolidating: 0,
        mastered: 0,
        weak: 0,
    };
    for performance in performances {
        match performance.mastery_state() {
            MasteryState::Unknown => counts.unknown += 1,
            MasteryState::Learning => counts.learning += 1,
            MasteryState::Consolidating => counts.consolidating += 1,
            MasteryState::Mastered => counts.mastered += 1,
            MasteryState::Weak => counts.weak += 1,
        }
    }
    counts
}

/// RN36 - teclas do layout ativo ordenadas pela distância ao mastery (MPI
/// asc); banda pt-BR junto do índice (cor nunca sozinha). Isolado por
/// userId+layout (RN17, RN11).
pub struct GetDashboardProximity {
    profile_repository: Arc<dyn UserProfileRepository>,
    key_performance_repository: Arc<dyn KeyPerformanceRepository>,
}

impl GetDashboardProximity {
    pub fn new(
        profile_repository: Arc<dyn UserProfileRepository>,
        key_performance_repository: Arc<dyn KeyPerformanceRepository>,
    ) -> Self {
        Self {
            profile_repository,
            key_performance_repository,
        }
    }

    pub fn execute(&self, user_id: &str) -> Result<GetDashboardProximityResponse, UseCaseError> {
        let target_user_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;
        let profile = self
            .profile_repository
            .find_by_user_id(&target_user_id)
            .map_err(UseCaseError::Storage)?;
        let layout = profile
            .as_ref()
            .map(|p| p.active_layout())
            .unwrap_or(Layout::Abnt2);

        let performances = self
            .key_performance_repository
            .find_by_user_id_and_layout(&target_user_id, layout)
            .map_err(UseCaseError::Storage)?;

        let mut keys: Vec<DashboardProximityKey> = performances
            .iter()
            .map(|performance| {
                // MPI arredondado em 2 casas; a banda é calculada sobre o
                // valor arredondado (paridade com a referência).
                let mpi = round_2_decimals(MasteryProximityIndex::compute(performance));
                DashboardProximityKey {
                    logical_key: performance.logical_key().to_string(),
                    mpi,
                    band: MasteryProximityIndex::band(mpi).to_string(),
                }
            })
            .collect();

        keys.sort_by(|a, b| {
            a.mpi
                .partial_cmp(&b.mpi)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.logical_key.cmp(&b.logical_key))
        });

        Ok(GetDashboardProximityResponse { keys })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{
        FakeDailyMetricsAggregateRepository, FakeKeyMasteryTransitionRepository,
        FakeKeyPerformanceRepository, FakeUserProfileRepository,
    };
    use chrono::{DateTime, TimeZone, Utc};
    use domain::entities::{
        DailyMetricsAggregate, DailyMetricsAggregateProps, KeyMasteryTransition,
        KeyMasteryTransitionProps, KeyPerformance, KeyPerformanceProps, MasteryState,
    };

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn aggregate(
        user_id: &SessionId,
        date: &str,
        sessions: i64,
        correct: i64,
        gross: i64,
        active_ms: i64,
        keys: &[&str],
    ) -> DailyMetricsAggregate {
        DailyMetricsAggregate::create(DailyMetricsAggregateProps {
            user_id: user_id.clone(),
            layout: Layout::create("ABNT2").unwrap(),
            date: date.to_string(),
            sessions_completed: Some(sessions),
            total_active_ms: Some(active_ms),
            total_gross_chars: Some(gross),
            total_correct_chars: Some(correct),
            total_errors: Some(gross - correct),
            total_latency_ms: Some(200.0 * gross as f64),
            total_latency_samples: Some(gross),
            keys_practiced: Some(keys.iter().map(|k| k.to_string()).collect()),
            key_counts: None,
        })
        .unwrap()
    }

    #[test]
    fn shift_local_date_desloca_sem_depender_do_fuso_do_servidor() {
        // Espelhos do `shiftLocalDate` da referência.
        assert_eq!(shift_local_date("2026-01-01", -1), "2025-12-31");
        assert_eq!(shift_local_date("2024-02-28", 1), "2024-02-29"); // ano bissexto
        assert_eq!(shift_local_date("2026-12-31", 1), "2027-01-01");
        assert_eq!(shift_local_date("2026-03-01", -2), "2026-02-27");
        assert_eq!(shift_local_date("2026-06-15", 0), "2026-06-15");
    }

    #[test]
    fn habits_trend_preenche_a_janela_completa_com_zeros() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let aggregates = Arc::new(FakeDailyMetricsAggregateRepository::default());
        let user_id = SessionId::parse(USER_ID).unwrap();
        // Um único dia com prática dentro da janela de 90d.
        aggregates
            .save(&aggregate(
                &user_id,
                "2026-12-20",
                2,
                190,
                200,
                120_000,
                &["a", "b"],
            ))
            .unwrap();
        let use_case = GetDashboardHabits::new(profiles, aggregates);

        let result = use_case.execute(USER_ID, now()).unwrap();

        // Janela de 90 dias: today=2026-12-24 (UTC, sem perfil) → from=2026-09-26.
        assert_eq!(result.trend.len(), 90);
        assert_eq!(result.trend[0].date, "2026-09-26");
        assert_eq!(result.trend.last().unwrap().date, "2026-12-24");
        // O dia com prática tem ponto próprio; os demais são zero.
        let active: Vec<_> = result
            .trend
            .iter()
            .filter(|p| p.sessions_completed > 0)
            .collect();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].date, "2026-12-20");
        assert_eq!(active[0].sessions_completed, 2);
    }

    #[test]
    fn habits_kpis_somente_na_janela_de_30_dias() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let aggregates = Arc::new(FakeDailyMetricsAggregateRepository::default());
        let user_id = SessionId::parse(USER_ID).unwrap();
        // Fora da janela de 30d (from = 2026-11-25): não entra no KPI.
        aggregates
            .save(&aggregate(
                &user_id,
                "2026-11-01",
                9,
                900,
                1000,
                600_000,
                &["z"],
            ))
            .unwrap();
        // Dentro da janela.
        aggregates
            .save(&aggregate(
                &user_id,
                "2026-12-20",
                2,
                190,
                200,
                120_000,
                &["a", "b"],
            ))
            .unwrap();
        let use_case = GetDashboardHabits::new(profiles, aggregates);

        let result = use_case.execute(USER_ID, now()).unwrap();

        assert_eq!(result.kpis.sessions_completed, 2);
        assert_eq!(result.kpis.days_active, 1);
        assert_eq!(result.kpis.keys_practiced, 2);
        // netWpm = (190/5) / (120000/60000) = 38/2 = 19
        assert!((result.kpis.net_wpm - 19.0).abs() < 1e-9);
        assert!((result.kpis.accuracy - 0.95).abs() < 1e-9);
        assert_eq!(result.kpis.average_latency_ms, 200);
    }

    #[test]
    fn habits_heatmap_ordena_por_count_desc_e_tecla() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let aggregates = Arc::new(FakeDailyMetricsAggregateRepository::default());
        let user_id = SessionId::parse(USER_ID).unwrap();
        let mut counts = std::collections::BTreeMap::new();
        counts.insert("a".to_string(), 5);
        counts.insert("b".to_string(), 5);
        counts.insert("c".to_string(), 9);
        aggregates
            .save(
                &DailyMetricsAggregate::create(DailyMetricsAggregateProps {
                    user_id: user_id.clone(),
                    layout: Layout::create("ABNT2").unwrap(),
                    date: "2026-12-20".to_string(),
                    sessions_completed: Some(1),
                    total_active_ms: Some(60_000),
                    total_gross_chars: Some(10),
                    total_correct_chars: Some(10),
                    total_errors: Some(0),
                    total_latency_ms: Some(100.0),
                    total_latency_samples: Some(10),
                    keys_practiced: None,
                    key_counts: Some(counts),
                })
                .unwrap(),
            )
            .unwrap();
        let use_case = GetDashboardHabits::new(profiles, aggregates);

        let result = use_case.execute(USER_ID, now()).unwrap();

        // count desc; empate (5) ⇒ tecla asc: c, a, b.
        let heatmap = &result.heatmap;
        assert_eq!(heatmap[0].logical_key, "c");
        assert_eq!(heatmap[0].count, 9);
        assert_eq!(heatmap[1].logical_key, "a");
        assert_eq!(heatmap[2].logical_key, "b");
        assert_eq!(heatmap[0].active_days, 1);
    }

    #[test]
    fn mastery_conta_estados_e_timeline_da_janela() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let kps = Arc::new(FakeKeyPerformanceRepository::default());
        let transitions = Arc::new(FakeKeyMasteryTransitionRepository::default());
        let user_id = SessionId::parse(USER_ID).unwrap();

        fn kp(user_id: &SessionId, key: &str, state: MasteryState) -> KeyPerformance {
            KeyPerformance::create(KeyPerformanceProps {
                id: None,
                user_id: user_id.clone(),
                logical_key: key.to_string(),
                layout: Layout::create("ABNT2").unwrap(),
                attempts: Some(10),
                errors: None,
                average_latency_ms: None,
                last_practiced_at: None,
                consecutive_mastery_sessions: None,
                regression_sessions: None,
                mastery_state: Some(state),
            })
            .unwrap()
        }

        kps.save(&kp(&user_id, "a", MasteryState::Mastered))
            .unwrap();
        kps.save(&kp(&user_id, "b", MasteryState::Weak)).unwrap();
        kps.save(&kp(&user_id, "c", MasteryState::Learning))
            .unwrap();
        transitions
            .save(
                &KeyMasteryTransition::create(KeyMasteryTransitionProps {
                    user_id: user_id.clone(),
                    logical_key: "a".to_string(),
                    layout: Layout::create("ABNT2").unwrap(),
                    date: "2026-12-20".to_string(),
                    from: MasteryState::Learning,
                    to: MasteryState::Mastered,
                })
                .unwrap(),
            )
            .unwrap();

        let use_case = GetDashboardMastery::new(profiles, kps, transitions);
        let result = use_case.execute(USER_ID, now()).unwrap();

        assert_eq!(result.transitions.len(), 1);
        assert_eq!(result.transitions[0].logical_key, "a");
        assert_eq!(result.transitions[0].from, MasteryState::Learning);
        assert_eq!(result.transitions[0].to, MasteryState::Mastered);
        assert_eq!(result.counts_by_state.mastered, 1);
        assert_eq!(result.counts_by_state.weak, 1);
        assert_eq!(result.counts_by_state.learning, 1);
        assert_eq!(result.counts_by_state.unknown, 0);
    }

    #[test]
    fn proximity_ordenado_por_mpi_asc_com_banda_pt_br() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let kps = Arc::new(FakeKeyPerformanceRepository::default());
        let user_id = SessionId::parse(USER_ID).unwrap();

        // Tecla forte (MPI alto) e tecla fraca (MPI baixo).
        let strong = KeyPerformance::create(KeyPerformanceProps {
            id: None,
            user_id: user_id.clone(),
            logical_key: "z".to_string(),
            layout: Layout::create("ABNT2").unwrap(),
            attempts: Some(30),
            errors: Some(0),
            average_latency_ms: Some(100.0),
            last_practiced_at: None,
            consecutive_mastery_sessions: Some(3),
            regression_sessions: None,
            mastery_state: Some(MasteryState::Mastered),
        })
        .unwrap();
        let weak = KeyPerformance::create(KeyPerformanceProps {
            id: None,
            user_id: user_id.clone(),
            logical_key: "a".to_string(),
            layout: Layout::create("ABNT2").unwrap(),
            attempts: Some(5),
            errors: Some(5),
            average_latency_ms: Some(500.0),
            last_practiced_at: None,
            consecutive_mastery_sessions: None,
            regression_sessions: None,
            mastery_state: Some(MasteryState::Weak),
        })
        .unwrap();
        kps.save(&strong).unwrap();
        kps.save(&weak).unwrap();

        let use_case = GetDashboardProximity::new(profiles, kps);
        let result = use_case.execute(USER_ID).unwrap();

        // MPI asc: a (baixa) primeiro, z (alta) depois.
        assert_eq!(result.keys[0].logical_key, "a");
        assert_eq!(result.keys[1].logical_key, "z");
        assert!(result.keys[1].mpi > result.keys[0].mpi);
        assert!(result.keys[1].mpi <= 1.0);
        // Banda é rótulo pt-BR (nunca cor sozinha).
        assert!(
            ["longe", "em progresso", "próximo", "às vésperas"]
                .contains(&result.keys[0].band.as_str())
        );
        assert!(
            ["longe", "em progresso", "próximo", "às vésperas"]
                .contains(&result.keys[1].band.as_str())
        );
    }
}
