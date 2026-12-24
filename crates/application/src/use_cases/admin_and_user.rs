//! GetAdminSettings + UpdateAdminSettings + GetUser — port de
//! `src/application/use-cases/{GetAdminSettings,UpdateAdminSettings,GetUser}.ts`.
//!
//! GetAdminSettings: sem linha persistida, o fallback é a **fábrica** da
//! entidade (`AdminSettings::create()` já lê `AdaptiveParams`) — fonte única,
//! como no comentário da referência (a versão antiga repetia os 5 valores e
//! divergia do motor quando o parâmetro mudava).
//! GetUser: posse verificada (RN16/RN17); perfil opcional (defaults ABNT2/nível
//! 1/America/Sao_Paulo).

use std::sync::Arc;

use domain::entities::{AdminSettings, AdminSettingsProps};
use domain::errors::DomainError;
use domain::repositories::{AdminSettingsRepository, UserProfileRepository, UserRepository};
use domain::value_objects::{DEFAULT_TIMEZONE, SessionId};

use crate::dtos::admin_settings::UpdateAdminSettingsRequestDto;
use crate::dtos::user::GetUserResponse;
use crate::error::UseCaseError;

pub struct GetAdminSettings {
    settings_repository: Arc<dyn AdminSettingsRepository>,
}

impl GetAdminSettings {
    pub fn new(settings_repository: Arc<dyn AdminSettingsRepository>) -> Self {
        Self {
            settings_repository,
        }
    }

    pub fn execute(&self) -> Result<domain::entities::AdminSettingsDto, UseCaseError> {
        let settings = self
            .settings_repository
            .find()
            .map_err(UseCaseError::Storage)?;
        Ok(settings
            .map(|settings| settings.to_dto())
            .unwrap_or_else(|| AdminSettings::create(AdminSettingsProps::default()).to_dto()))
    }
}

pub struct UpdateAdminSettings {
    settings_repository: Arc<dyn AdminSettingsRepository>,
}

impl UpdateAdminSettings {
    pub fn new(settings_repository: Arc<dyn AdminSettingsRepository>) -> Self {
        Self {
            settings_repository,
        }
    }

    pub fn execute(
        &self,
        dto: &UpdateAdminSettingsRequestDto,
    ) -> Result<domain::entities::AdminSettingsDto, UseCaseError> {
        let settings = self
            .settings_repository
            .find()
            .map_err(UseCaseError::Storage)?
            .unwrap_or_else(|| AdminSettings::create(AdminSettingsProps::default()));

        let updated = settings.update(AdminSettingsProps {
            macro_break_enabled: dto.macro_break_enabled,
            macro_lessons_threshold: dto.macro_lessons_threshold,
            macro_break_duration_ms: dto.macro_break_duration_ms,
            micro_block_duration_ms: dto.micro_block_duration_ms,
            micro_break_duration_ms: dto.micro_break_duration_ms,
        });

        self.settings_repository
            .save(&updated)
            .map_err(UseCaseError::Storage)?;

        Ok(updated.to_dto())
    }
}

pub struct GetUser {
    user_repository: Arc<dyn UserRepository>,
    profile_repository: Arc<dyn UserProfileRepository>,
}

impl GetUser {
    pub fn new(
        user_repository: Arc<dyn UserRepository>,
        profile_repository: Arc<dyn UserProfileRepository>,
    ) -> Self {
        Self {
            user_repository,
            profile_repository,
        }
    }

    pub fn execute(
        &self,
        auth_user_id: &str,
        user_id: &str,
    ) -> Result<GetUserResponse, UseCaseError> {
        let auth_id = SessionId::parse(auth_user_id).map_err(UseCaseError::Validation)?;
        let target_id = SessionId::parse(user_id).map_err(UseCaseError::Validation)?;

        if !auth_id.equals(&target_id) {
            return Err(UseCaseError::Domain(DomainError::ProfileNotOwned(
                "Perfil não pertence ao usuário autenticado".to_string(),
            )));
        }

        let user = self
            .user_repository
            .find_by_id(&target_id)
            .map_err(UseCaseError::Storage)?
            .ok_or_else(|| {
                UseCaseError::Domain(DomainError::UserNotFound(
                    "Usuário não encontrado".to_string(),
                ))
            })?;

        let profile = self
            .profile_repository
            .find_by_user_id(&target_id)
            .map_err(UseCaseError::Storage)?;

        Ok(GetUserResponse {
            id: user.id().value().to_string(),
            name: user.name().to_string(),
            email: user.email().value().to_string(),
            role: user.role().as_str().to_string(),
            created_at: domain::wire::to_iso_string(user.created_at()),
            active_layout: profile
                .as_ref()
                .map(|p| p.active_layout().value().to_string())
                .unwrap_or_else(|| "ABNT2".to_string()),
            current_level: profile.as_ref().map(|p| p.current_level()).unwrap_or(1),
            timezone: profile
                .as_ref()
                .map(|p| p.timezone().to_string())
                .unwrap_or_else(|| DEFAULT_TIMEZONE.to_string()),
        })
    }
}
