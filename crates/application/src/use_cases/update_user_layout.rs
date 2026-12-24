//! UpdateUserLayout — port de
//! `src/application/use-cases/UpdateUserLayout.ts`.
//!
//! RN11: troca o layout ativo do usuário (desempenho por tecla é isolado por
//! layout). Posse verificada aqui (RN16/RN17): `authUserId` deve casar com
//! `dto.userId`, senão `ProfileNotOwned`.

use std::sync::Arc;

use domain::entities::{UserProfile, UserProfileProps};
use domain::errors::DomainError;
use domain::repositories::UserProfileRepository;
use domain::value_objects::{Layout, SessionId};

use crate::dtos::user::{UpdateUserLayoutDto, UpdateUserLayoutResponse};
use crate::error::UseCaseError;

pub struct UpdateUserLayout {
    profile_repository: Arc<dyn UserProfileRepository>,
}

impl UpdateUserLayout {
    pub fn new(profile_repository: Arc<dyn UserProfileRepository>) -> Self {
        Self { profile_repository }
    }

    pub fn execute(
        &self,
        auth_user_id: &str,
        dto: &UpdateUserLayoutDto,
    ) -> Result<UpdateUserLayoutResponse, UseCaseError> {
        let auth_id = SessionId::parse(auth_user_id).map_err(UseCaseError::Validation)?;
        let user_id = SessionId::parse(&dto.user_id).map_err(UseCaseError::Validation)?;

        if !auth_id.equals(&user_id) {
            return Err(UseCaseError::Domain(DomainError::ProfileNotOwned(
                "Perfil não pertence ao usuário autenticado".to_string(),
            )));
        }

        let new_layout = Layout::create(&dto.layout).map_err(UseCaseError::Validation)?;

        let existing = self
            .profile_repository
            .find_by_user_id(&user_id)
            .map_err(UseCaseError::Storage)?;
        let updated = match existing {
            Some(existing) => existing.change_layout(new_layout)?,
            None => UserProfile::create(UserProfileProps {
                user_id,
                active_layout: Some(new_layout),
                current_level: None,
                timezone: None,
            })?,
        };

        self.profile_repository
            .save(&updated)
            .map_err(UseCaseError::Storage)?;

        Ok(UpdateUserLayoutResponse {
            user_id: updated.user_id().value().to_string(),
            active_layout: updated.active_layout().value().to_string(),
            current_level: updated.current_level(),
            timezone: updated.timezone().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::FakeUserProfileRepository;

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    #[test]
    fn deve_trocar_layout_do_perfil_existente() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let use_case = UpdateUserLayout::new(profiles.clone());

        let result = use_case
            .execute(
                user_id().value(),
                &UpdateUserLayoutDto {
                    user_id: user_id().value().to_string(),
                    layout: "US-INTERNATIONAL".to_string(),
                },
            )
            .unwrap();

        assert_eq!(result.active_layout, "US-INTERNATIONAL");
        let saved = profiles.find_by_user_id(&user_id()).unwrap().unwrap();
        assert_eq!(saved.active_layout().value(), "US-INTERNATIONAL");
    }

    #[test]
    fn deve_criar_perfil_quando_inexistente() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let use_case = UpdateUserLayout::new(profiles.clone());

        let result = use_case
            .execute(
                user_id().value(),
                &UpdateUserLayoutDto {
                    user_id: user_id().value().to_string(),
                    layout: "ABNT2".to_string(),
                },
            )
            .unwrap();

        assert_eq!(result.current_level, 1); // perfil novo: nível default
        assert!(profiles.find_by_user_id(&user_id()).unwrap().is_some());
    }

    #[test]
    fn rn16_rn17_rejeita_layout_de_outro_usuario() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let use_case = UpdateUserLayout::new(profiles);

        let outro = SessionId::generate();
        let err = use_case
            .execute(
                user_id().value(),
                &UpdateUserLayoutDto {
                    user_id: outro.value().to_string(),
                    layout: "ABNT2".to_string(),
                },
            )
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::ProfileNotOwned(message)) => {
                assert_eq!(message, "Perfil não pertence ao usuário autenticado");
            }
            other => panic!("esperava ProfileNotOwned, veio: {other:?}"),
        }
    }

    #[test]
    fn deve_rejeitar_layout_invalido() {
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let use_case = UpdateUserLayout::new(profiles);
        let err = use_case
            .execute(
                user_id().value(),
                &UpdateUserLayoutDto {
                    user_id: user_id().value().to_string(),
                    layout: "QWERTZ".to_string(),
                },
            )
            .unwrap_err();
        assert!(matches!(err, UseCaseError::Validation(_)));
    }
}
