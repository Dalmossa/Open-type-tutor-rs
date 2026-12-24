//! Login — port de `src/application/use-cases/Login.ts`.
//!
//! US-002: credenciais → access/refresh tokens. Email inexistente e senha
//! incorreta devolvem o **mesmo** erro (`InvalidCredentials` — não revelar
//! qual dos dois falhou).

use std::sync::Arc;

use domain::errors::DomainError;
use domain::repositories::UserRepository;
use domain::value_objects::Email;

use crate::dtos::auth::{LoginDto, LoginResponse};
use crate::error::UseCaseError;
use crate::ports::{PasswordHasher, TokenService};

pub struct Login {
    user_repository: Arc<dyn UserRepository>,
    password_hasher: Arc<dyn PasswordHasher>,
    token_service: Arc<dyn TokenService>,
}

impl Login {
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

    pub fn execute(&self, dto: &LoginDto) -> Result<LoginResponse, UseCaseError> {
        let email = Email::create(&dto.email)?;

        let user = self.user_repository.find_by_email(&email)?.ok_or_else(|| {
            UseCaseError::Domain(DomainError::InvalidCredentials(
                "Credenciais inválidas".to_string(),
            ))
        })?;

        let password_match = self
            .password_hasher
            .compare(&dto.password, user.password_hash())?;
        if !password_match {
            return Err(UseCaseError::Domain(DomainError::InvalidCredentials(
                "Credenciais inválidas".to_string(),
            )));
        }

        let access_token = self
            .token_service
            .sign_access_token(user.id().value(), user.role())?;
        let refresh_token = self.token_service.sign_refresh_token(user.id().value())?;

        Ok(LoginResponse {
            access_token,
            refresh_token,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dtos::auth::RegisterUserDto;
    use crate::test_fakes::{
        FakePasswordHasher, FakePasswordValidator, FakeTokenService, FakeUserRepository,
    };
    use crate::use_cases::register_user::RegisterUser;
    use chrono::{TimeZone, Utc};
    use std::sync::Arc;

    fn setup() -> (Arc<FakeUserRepository>, Login) {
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
        let login = Login::new(
            repo.clone(),
            Arc::new(FakePasswordHasher),
            Arc::new(FakeTokenService::default()),
        );
        (repo, login)
    }

    fn dto(email: &str, password: &str) -> LoginDto {
        LoginDto {
            email: email.to_string(),
            password: password.to_string(),
        }
    }

    #[test]
    fn us002_deve_retornar_tokens_para_credenciais_corretas() {
        let (_repo, login) = setup();
        let result = login
            .execute(&dto("joao@example.com", "senha1234"))
            .unwrap();
        assert!(!result.access_token.is_empty());
        assert!(!result.refresh_token.is_empty());
    }

    #[test]
    fn us002_tokens_sao_emitidos_pelo_servico_de_tokens() {
        // A inspeção de payload JWT real (userId/iat/exp) é do F3; aqui trava-se
        // o formato de emissão dos tokens opacos do dobra.
        let token_service = Arc::new(FakeTokenService::default());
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
        let login = Login::new(repo, Arc::new(FakePasswordHasher), token_service.clone());

        let result = login
            .execute(&dto("joao@example.com", "senha1234"))
            .unwrap();

        // O access token verifica contra o próprio serviço que o emitiu.
        let claims = token_service
            .verify_access_token(&result.access_token)
            .unwrap();
        assert_eq!(claims.role, domain::entities::UserRole::User);
        // O refresh token é válido antes de qualquer rotação.
        assert!(token_service.is_refresh_token_active(&result.refresh_token));
    }

    #[test]
    fn us002_deve_rejeitar_email_inexistente() {
        let (_repo, login) = setup();
        let err = login
            .execute(&dto("inexistente@example.com", "senha1234"))
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::InvalidCredentials(message)) => {
                assert_eq!(message, "Credenciais inválidas");
            }
            other => panic!("esperava InvalidCredentials, veio: {other:?}"),
        }
    }

    #[test]
    fn us002_deve_rejeitar_senha_incorreta() {
        let (_repo, login) = setup();
        let err = login
            .execute(&dto("joao@example.com", "senhaerrada"))
            .unwrap_err();
        assert!(matches!(
            err,
            UseCaseError::Domain(DomainError::InvalidCredentials(_))
        ));
    }

    #[test]
    fn us002_deve_rejeitar_email_invalido() {
        let (_repo, login) = setup();
        assert!(login.execute(&dto("emailinvalido", "senha1234")).is_err());
    }
}
