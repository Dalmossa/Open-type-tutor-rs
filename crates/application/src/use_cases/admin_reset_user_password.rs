//! AdminResetUserPassword — port de
//! `src/application/use-cases/AdminResetUserPassword.ts`.
//!
//! Reset de senha de outro usuário pelo admin (role `admin` na borda). Além de
//! trocar o hash, **revoga todas as sessões** do usuário — sem isso, a conta
//! recuperada continuaria com os refresh tokens antigos válidos por 30 dias e
//! o reset não expulsaria quem tivesse a conta comprometida.

use std::sync::Arc;

use domain::errors::DomainError;
use domain::repositories::UserRepository;
use domain::value_objects::SessionId;

use crate::dtos::auth::{AdminResetUserPasswordDto, AdminResetUserPasswordResponse};
use crate::error::UseCaseError;
use crate::ports::{PasswordHasher, TokenService};

pub struct AdminResetUserPassword {
    user_repository: Arc<dyn UserRepository>,
    password_hasher: Arc<dyn PasswordHasher>,
    token_service: Arc<dyn TokenService>,
}

impl AdminResetUserPassword {
    pub fn new(
        user_repository: Arc<dyn UserRepository>,
        password_hasher: Arc<dyn PasswordHasher>,
        token_service: Arc<dyn TokenService>,
    ) -> Self {
        Self {
            user_repository,
            password_hasher,
            token_service,
        }
    }

    pub fn execute(
        &self,
        dto: &AdminResetUserPasswordDto,
    ) -> Result<AdminResetUserPasswordResponse, UseCaseError> {
        let user_id = SessionId::parse(&dto.user_id).map_err(UseCaseError::Validation)?;

        let user = self
            .user_repository
            .find_by_id(&user_id)
            .map_err(UseCaseError::Storage)?
            .ok_or_else(|| {
                UseCaseError::Domain(DomainError::UserNotFound(
                    "Usuário não encontrado".to_string(),
                ))
            })?;

        let new_password_hash = self
            .password_hasher
            .hash(&dto.new_password)
            .map_err(UseCaseError::Port)?;
        self.user_repository
            .update_password(user.id(), &new_password_hash)
            .map_err(UseCaseError::Storage)?;

        // Revoga as sessões existentes — é o que dá sentido ao reset. `id.value`
        // e não `id`: Login assina o token com `user.id.value`, e o mapa de
        // revogação é chaveado pelo mesmo userId do JWT.
        self.token_service
            .revoke_all_refresh_tokens_for_user(user.id().value());

        Ok(AdminResetUserPasswordResponse {
            message: "Senha do usuário redefinida pelo administrador.".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{FakePasswordHasher, FakeTokenService, FakeUserRepository, test_user};
    use chrono::{DateTime, TimeZone, Utc};
    use domain::entities::UserRole;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";
    const OUTRO_ID: &str = "550e8400-e29b-41d4-a716-4466554407b2";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 9, 26, 12, 0, 0).unwrap()
    }

    fn setup() -> (
        Arc<FakeUserRepository>,
        Arc<FakeTokenService>,
        AdminResetUserPassword,
    ) {
        let users = Arc::new(FakeUserRepository::default());
        users.with_user(test_user(
            USER_ID,
            "Alvo",
            "alvo@exemplo.com",
            "hashed:senha-antiga",
            now(),
            UserRole::User,
        ));
        users.with_user(test_user(
            OUTRO_ID,
            "Outro",
            "outro@exemplo.com",
            "hashed:senha-antiga",
            now(),
            UserRole::User,
        ));
        let token_service = Arc::new(FakeTokenService::default());
        let use_case = AdminResetUserPassword::new(
            users.clone(),
            Arc::new(FakePasswordHasher),
            token_service.clone(),
        );
        (users, token_service, use_case)
    }

    #[test]
    fn redefine_a_senha_do_usuario() {
        let (users, _ts, use_case) = setup();
        use_case
            .execute(&AdminResetUserPasswordDto {
                user_id: USER_ID.to_string(),
                new_password: "senha-nova-123".to_string(),
            })
            .unwrap();

        let user = users
            .find_by_id(&SessionId::parse(USER_ID).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(user.password_hash(), "hashed:senha-nova-123");
    }

    #[test]
    fn lanca_user_not_found_para_usuario_inexistente() {
        let (_users, _ts, use_case) = setup();
        let err = use_case
            .execute(&AdminResetUserPasswordDto {
                user_id: "550e8400-e29b-41d4-a716-446655440999".to_string(),
                new_password: "senha-nova-123".to_string(),
            })
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::UserNotFound(message)) => {
                assert_eq!(message, "Usuário não encontrado");
            }
            other => panic!("esperava UserNotFound, veio: {other:?}"),
        }
    }

    #[test]
    fn invalida_os_refresh_tokens_existentes_o_reset_expulsa_a_sessao() {
        // A propriedade que faltava antes: trocar a senha deixava as sessões
        // antigas válidas por mais 30 dias.
        let (_users, token_service, use_case) = setup();
        let token_celular = token_service.sign_refresh_token(USER_ID).unwrap();
        let token_notebook = token_service.sign_refresh_token(USER_ID).unwrap();
        assert!(token_service.is_refresh_token_active(&token_celular));
        assert!(token_service.is_refresh_token_active(&token_notebook));

        use_case
            .execute(&AdminResetUserPasswordDto {
                user_id: USER_ID.to_string(),
                new_password: "senha-nova-123".to_string(),
            })
            .unwrap();

        assert!(!token_service.is_refresh_token_active(&token_celular));
        assert!(!token_service.is_refresh_token_active(&token_notebook));
    }

    #[test]
    fn nao_invalida_as_sessoes_de_outro_usuario() {
        let (_users, token_service, use_case) = setup();
        let token_dele = token_service.sign_refresh_token(OUTRO_ID).unwrap();

        use_case
            .execute(&AdminResetUserPasswordDto {
                user_id: USER_ID.to_string(),
                new_password: "senha-nova-123".to_string(),
            })
            .unwrap();

        assert!(token_service.is_refresh_token_active(&token_dele));
    }

    #[test]
    fn permite_login_novo_depois_do_reset() {
        // O reset não revoga as sessões para sempre: um novo login precisa
        // funcionar (o caso de uso é o caminho de recuperação de conta).
        let (_users, token_service, use_case) = setup();
        use_case
            .execute(&AdminResetUserPasswordDto {
                user_id: USER_ID.to_string(),
                new_password: "senha-nova-123".to_string(),
            })
            .unwrap();

        let novo_token = token_service.sign_refresh_token(USER_ID).unwrap();
        assert!(token_service.is_refresh_token_active(&novo_token));
        assert_eq!(
            token_service
                .verify_refresh_token(&novo_token)
                .unwrap()
                .user_id,
            USER_ID
        );
    }
}
