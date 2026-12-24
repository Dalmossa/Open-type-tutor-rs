//! GetPracticeStatus + GetLessonPacingStatus — port de
//! `src/application/use-cases/{GetPracticeStatus,GetLessonPacingStatus}.ts`.
//!
//! RN33/RN34: consulta de pacing para a UI (clientes não reimplementam a
//! regra, ADR-018). Admin settings efetivas > defaults de produto.
//!
//! Clock: a referência usa `new Date()` interno em GetPracticeStatus e
//! `Clock` injetado em GetLessonPacingStatus; o port padroniza `now` como
//! parâmetro de `execute` (ADR-029).

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::entities::{PracticePacingState, PracticePacingStateProps, default_pacing_params};
use domain::repositories::{AdminSettingsRepository, PracticePacingRepository};
use domain::value_objects::SessionId;

use crate::dtos::pacing::{LessonPacingStatusDto, PracticeStatusDto};
use crate::error::UseCaseError;
use domain::wire::to_iso_string;

/// Admin settings efetivas para o pacing (`undefined` na referência ⇒ defaults
/// de produto — mesma semântica do `unwrap_or_else`).
fn effective_params(
    admin_settings_repository: &dyn AdminSettingsRepository,
) -> Result<domain::entities::PacingParams, UseCaseError> {
    Ok(admin_settings_repository
        .find()
        .map_err(UseCaseError::Storage)?
        .map(|settings| settings.get_effective_params())
        .unwrap_or_else(default_pacing_params))
}

fn pacing_for(
    pacing_repository: &dyn PracticePacingRepository,
    user_id: &SessionId,
) -> Result<PracticePacingState, UseCaseError> {
    Ok(pacing_repository
        .find_by_user_id(user_id)
        .map_err(UseCaseError::Storage)?
        .unwrap_or_else(|| {
            PracticePacingState::create(PracticePacingStateProps {
                user_id: user_id.clone(),
                accumulated_active_ms: None,
                last_session_ended_at: None,
                completed_lessons_since_macro_break: None,
                macro_break_ends_at: None,
            })
            .expect("props default são válidas")
        }))
}

pub struct GetPracticeStatus {
    pacing_repository: Arc<dyn PracticePacingRepository>,
    admin_settings_repository: Arc<dyn AdminSettingsRepository>,
}

impl GetPracticeStatus {
    pub fn new(
        pacing_repository: Arc<dyn PracticePacingRepository>,
        admin_settings_repository: Arc<dyn AdminSettingsRepository>,
    ) -> Self {
        Self {
            pacing_repository,
            admin_settings_repository,
        }
    }

    pub fn execute(
        &self,
        user_id: &str,
        now: DateTime<Utc>,
    ) -> Result<PracticeStatusDto, UseCaseError> {
        let target_user_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;
        let pacing = pacing_for(self.pacing_repository.as_ref(), &target_user_id)?;
        let params = effective_params(self.admin_settings_repository.as_ref())?;

        Ok(PracticeStatusDto {
            accumulated_active_ms: pacing.accumulated_active_ms(),
            practice_block_ms: params.practice_block_duration_ms,
            min_break_ms: params.min_break_duration_ms,
            break_required: pacing.is_break_required(now, &params),
            break_remaining_ms: pacing.break_remaining_ms(now, &params),
        })
    }
}

pub struct GetLessonPacingStatus {
    pacing_repository: Arc<dyn PracticePacingRepository>,
    admin_settings_repository: Arc<dyn AdminSettingsRepository>,
}

impl GetLessonPacingStatus {
    pub fn new(
        pacing_repository: Arc<dyn PracticePacingRepository>,
        admin_settings_repository: Arc<dyn AdminSettingsRepository>,
    ) -> Self {
        Self {
            pacing_repository,
            admin_settings_repository,
        }
    }

    pub fn execute(
        &self,
        user_id: &str,
        now: DateTime<Utc>,
    ) -> Result<LessonPacingStatusDto, UseCaseError> {
        let target_user_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;
        let pacing = pacing_for(self.pacing_repository.as_ref(), &target_user_id)?;
        let params = effective_params(self.admin_settings_repository.as_ref())?;

        let macro_break_required = pacing.is_macro_break_required(now, &params);
        let macro_break_remaining_ms = pacing.macro_break_remaining_ms(now, &params);

        // Só há data quando a pausa está de fato em curso: com
        // `macro_break_required` falso, `nextAvailableAt` é null mesmo que
        // `macroBreakEndsAt` exista no storage (pausa cumprida sem reinício).
        let next_available_at = if macro_break_required {
            pacing.macro_break_ends_at().map(to_iso_string)
        } else {
            None
        };

        Ok(LessonPacingStatusDto {
            lessons_since_macro_break: pacing.completed_lessons_since_macro_break(),
            macro_lessons_threshold: params.macro_lessons_threshold,
            macro_break_enabled: params.macro_break_enabled,
            macro_break_duration_ms: params.macro_break_duration_ms,
            macro_break_required,
            macro_break_remaining_ms,
            next_available_at,
        })
    }
}
