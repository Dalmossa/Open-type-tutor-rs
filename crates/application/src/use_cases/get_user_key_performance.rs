//! GetUserKeyPerformance — port de
//! `src/application/use-cases/GetUserKeyPerformance.ts`.
//!
//! RN11/RN04: desempenho por tecla do layout ativo do usuário (default
//! ABNT2), ordenado por `weakKeyScore + (1 - keyAccuracy)` desc; empate ⇒
//! `logicalKey` (localeCompare na referência; ordem byte a byte documentada no
//! domínio — para chaves ASCII é idêntica).
//!
//! Clock: o `toDTO` da referência lê `Date.now()` para os scores derivados
//! (recency/weak) — aqui `now` é parâmetro de `execute` (ADR-029).

use std::cmp::Ordering;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::entities::KeyPerformanceDto;
use domain::repositories::{KeyPerformanceRepository, UserProfileRepository};
use domain::value_objects::{Layout, SessionId};

use crate::error::UseCaseError;

pub struct GetUserKeyPerformance {
    profile_repository: Arc<dyn UserProfileRepository>,
    key_performance_repository: Arc<dyn KeyPerformanceRepository>,
}

impl GetUserKeyPerformance {
    pub fn new(
        profile_repository: Arc<dyn UserProfileRepository>,
        key_performance_repository: Arc<dyn KeyPerformanceRepository>,
    ) -> Self {
        Self {
            profile_repository,
            key_performance_repository,
        }
    }

    pub fn execute(
        &self,
        user_id: &str,
        now: DateTime<Utc>,
    ) -> Result<Vec<KeyPerformanceDto>, UseCaseError> {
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

        let mut dtos: Vec<KeyPerformanceDto> = performances
            .iter()
            .map(|performance| performance.to_dto(now))
            .collect();

        // Ordenação da referência: score desc; empate ⇒ logicalKey asc.
        // (localeCompare → ordem byte a byte para as chaves do teclado.)
        dtos.sort_by(|a, b| {
            let a_score = a.weak_key_score + (1.0 - a.key_accuracy);
            let b_score = b.weak_key_score + (1.0 - b.key_accuracy);
            b_score
                .partial_cmp(&a_score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.logical_key.cmp(&b.logical_key))
        });

        Ok(dtos)
    }
}
