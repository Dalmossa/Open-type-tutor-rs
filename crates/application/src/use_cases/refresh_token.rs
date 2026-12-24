//! RefreshToken — port de `src/application/use-cases/RefreshToken.ts`.
//!
//! TASK-034c: rotação de refresh token — verifica, **revoga o antigo** (por
//! `jti`), emite o par novo. Token revogado/inválido ⇒ erro de token (401 na
//! borda).

use std::sync::Arc;

use domain::errors::DomainError;
use domain::repositories::UserRepository;
use domain::value_objects::SessionId;

use crate::dtos::auth::{RefreshTokenDto, RefreshTokenResponse};
use crate::error::UseCaseError;
use crate::ports::TokenService;

pub struct RefreshToken {
    token_service: Arc<dyn TokenService>,
    user_repository: Arc<dyn UserRepository>,
}

impl RefreshToken {
    pub fn new(
        token_service: Arc<dyn TokenService>,
        user_repository: Arc<dyn UserRepository>,
    ) -> Self {
        Self {
            token_service,
            user_repository,
        }
    }

    pub fn execute(&self, dto: &RefreshTokenDto) -> Result<RefreshTokenResponse, UseCaseError> {
        let payload = self
            .token_service
            .verify_refresh_token(&dto.refresh_token)?;

        // Rotação: o token usado morre aqui (revogação por jti).
        self.token_service.revoke_refresh_token(&payload.jti);

        let user = self
            .user_repository
            .find_by_id(&SessionId::parse(&payload.user_id).map_err(UseCaseError::Validation)?)
            .map_err(UseCaseError::Storage)?
            .ok_or_else(|| {
                UseCaseError::Domain(DomainError::UserNotFound(
                    "Usuário não encontrado".to_string(),
                ))
            })?;

        let access_token = self
            .token_service
            .sign_access_token(user.id().value(), user.role())
            .map_err(UseCaseError::Port)?;
        let new_refresh_token = self
            .token_service
            .sign_refresh_token(user.id().value())
            .map_err(UseCaseError::Port)?;

        Ok(RefreshTokenResponse {
            access_token,
            refresh_token: new_refresh_token,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dtos::auth::{LoginDto, RegisterUserDto};
    use crate::test_fakes::{
        FakePasswordHasher, FakePasswordValidator, FakeTokenService, FakeUserRepository,
    };
    use crate::use_cases::{Login, RegisterUser};
    use chrono::{TimeZone, Utc};

    fn setup() -> (
        Arc<FakeUserRepository>,
        Arc<FakeTokenService>,
        Login,
        RefreshToken,
    ) {
        let repo = Arc::new(FakeUserRepository::default());
        let register = RegisterUser::new(
            repo.clone(),
            Arc::new(FakePasswordHasher),
            Arc::new(FakePasswordValidator),
        );
        register
            .execute(
                &RegisterUserDto {
                    name: "João Silva".to_string(),
                    email: "joao@example.com".to_string(),
                    password: "senha1234".to_string(),
                },
                Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap(),
            )
            .unwrap();
        let token_service = Arc::new(FakeTokenService::default());
        let login = Login::new(
            repo.clone(),
            Arc::new(FakePasswordHasher),
            token_service.clone(),
        );
        let refresh = RefreshToken::new(token_service.clone(), repo.clone());
        (repo, token_service, login, refresh)
    }

    fn login_refresh_token(refresh_case: &Login) -> String {
        refresh_case
            .execute(&LoginDto {
                email: "joao@example.com".to_string(),
                password: "senha1234".to_string(),
            })
            .unwrap()
            .refresh_token
    }

    #[test]
    fn task034c_deve_retornar_novos_tokens_para_refresh_valido() {
        let (_repo, _ts, login, refresh) = setup();
        let old_refresh = login_refresh_token(&login);

        let result = refresh
            .execute(&RefreshTokenDto {
                refresh_token: old_refresh.clone(),
            })
            .unwrap();

        assert!(!result.access_token.is_empty());
        assert!(!result.refresh_token.is_empty());
        assert_ne!(result.refresh_token, old_refresh); // rotacionou
    }

    #[test]
    fn task034c_deve_revogar_refresh_antigo_apos_rotacao() {
        let (_repo, token_service, login, refresh) = setup();
        let old_refresh = login_refresh_token(&login);
        let old_jti = token_service
            .verify_refresh_token(&old_refresh)
            .unwrap()
            .jti;

        refresh
            .execute(&RefreshTokenDto {
                refresh_token: old_refresh.clone(),
            })
            .unwrap();

        assert!(!token_service.is_refresh_token_active(&old_refresh));
        // O novo token continua válido.
        let result = refresh.execute(&RefreshTokenDto {
            refresh_token: old_refresh.clone(),
        });
        assert!(result.is_err());
        let _ = old_jti;
    }

    #[test]
    fn task034c_deve_rejeitar_refresh_token_revogado() {
        let (_repo, _ts, login, refresh) = setup();
        let old_refresh = login_refresh_token(&login);

        refresh
            .execute(&RefreshTokenDto {
                refresh_token: old_refresh.clone(),
            })
            .unwrap();

        let err = refresh
            .execute(&RefreshTokenDto {
                refresh_token: old_refresh,
            })
            .unwrap_err();
        assert!(matches!(err, UseCaseError::Token(_)));
    }

    #[test]
    fn task034c_deve_rejeitar_refresh_token_invalido() {
        let (_repo, _ts, _login, refresh) = setup();
        let err = refresh
            .execute(&RefreshTokenDto {
                refresh_token: "tokeninvalido".to_string(),
            })
            .unwrap_err();
        assert!(matches!(err, UseCaseError::Token(_)));
    }
}
