//! RegisterUser — port de `src/application/use-cases/RegisterUser.ts`.
//!
//! US-001: registro com validação de nome, política de senha e email único
//! (RN16/RN17). Clock injetado no `execute` (o `User.create` da referência usa
//! `new Date()` interno — ADR-029 item 1).

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::entities::{User, UserProps};
use domain::errors::{DomainError, ValidationError};
use domain::repositories::UserRepository;
use domain::value_objects::Email;

use crate::dtos::auth::{RegisterUserDto, RegisterUserResponse};
use crate::error::UseCaseError;
use crate::ports::{PasswordHasher, PasswordValidator};

pub struct RegisterUser {
    user_repository: Arc<dyn UserRepository>,
    password_hasher: Arc<dyn PasswordHasher>,
    password_validator: Arc<dyn PasswordValidator>,
}

impl RegisterUser {
    pub fn new(
        user_repository: Arc<dyn UserRepository>,
        password_hasher: Arc<dyn PasswordHasher>,
        password_validator: Arc<dyn PasswordValidator>,
    ) -> Self {
        Self {
            user_repository,
            password_hasher,
            password_validator,
        }
    }

    pub fn execute(
        &self,
        dto: &RegisterUserDto,
        now: DateTime<Utc>,
    ) -> Result<RegisterUserResponse, UseCaseError> {
        if dto.name.trim().is_empty() {
            return Err(UseCaseError::Validation(ValidationError::new(
                "Nome é obrigatório",
            )));
        }

        let validation = self.password_validator.validate(&dto.password);
        if !validation.valid {
            return Err(UseCaseError::Validation(ValidationError::new(
                validation
                    .error
                    .unwrap_or_else(|| "Senha inválida".to_string()),
            )));
        }

        let email = Email::create(&dto.email)?;

        if self.user_repository.exists_by_email(&email)? {
            return Err(UseCaseError::Domain(DomainError::UserAlreadyExists(
                "Usuário com este email já existe".to_string(),
            )));
        }

        let password_hash = self.password_hasher.hash(&dto.password)?;

        let user = User::create(
            UserProps {
                id: None,
                name: dto.name.clone(),
                email,
                password_hash,
                created_at: None,
                role: None,
            },
            now,
        )?;

        self.user_repository.save(&user)?;

        Ok(RegisterUserResponse {
            user_id: user.id().value().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{FakePasswordHasher, FakePasswordValidator, FakeUserRepository};
    use chrono::TimeZone;
    use domain::value_objects::{Email, SessionId};
    use std::sync::Arc;

    fn setup() -> (Arc<FakeUserRepository>, RegisterUser) {
        let repo = Arc::new(FakeUserRepository::default());
        let use_case = RegisterUser::new(
            repo.clone(),
            Arc::new(FakePasswordHasher),
            Arc::new(FakePasswordValidator),
        );
        (repo, use_case)
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn dto(name: &str, email: &str, password: &str) -> RegisterUserDto {
        RegisterUserDto {
            name: name.to_string(),
            email: email.to_string(),
            password: password.to_string(),
        }
    }

    #[test]
    fn us001_deve_registrar_usuario_com_dados_validos() {
        // US-001 - Registro de usuário
        let (_repo, use_case) = setup();
        let result = use_case
            .execute(&dto("João Silva", "joao@example.com", "senha1234"), now())
            .unwrap();
        assert!(!result.user_id.is_empty());
        assert!(SessionId::parse(&result.user_id).is_ok());
    }

    #[test]
    fn us001_deve_salvar_usuario_no_repositorio() {
        let (repo, use_case) = setup();
        let result = use_case
            .execute(&dto("João Silva", "joao@example.com", "senha1234"), now())
            .unwrap();

        let user = repo
            .find_by_id(&SessionId::parse(&result.user_id).unwrap())
            .unwrap()
            .expect("usuário salvo");
        assert_eq!(user.name(), "João Silva");
        assert_eq!(user.email().value(), "joao@example.com");
    }

    #[test]
    fn us001_deve_armazenar_senha_hasheada_nao_texto_puro() {
        // A paridade com o formato bcrypt (`$2a$`/`$2b$`) é do F3
        // (BcryptPasswordHasher); aqui trava-se "não texto puro".
        let (repo, use_case) = setup();
        use_case
            .execute(&dto("João Silva", "joao@example.com", "senha1234"), now())
            .unwrap();

        let user = repo
            .find_by_email(&Email::create("joao@example.com").unwrap())
            .unwrap()
            .expect("usuário salvo");
        assert_ne!(user.password_hash(), "senha1234");
        assert!(user.password_hash().starts_with("hashed:"));
    }

    #[test]
    fn us001_deve_rejeitar_email_duplicado() {
        let (_repo, use_case) = setup();
        use_case
            .execute(&dto("João Silva", "joao@example.com", "senha1234"), now())
            .unwrap();

        let err = use_case
            .execute(
                &dto("Outro João", "joao@example.com", "outrasenha123"),
                now(),
            )
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::UserAlreadyExists(message)) => {
                assert_eq!(message, "Usuário com este email já existe");
            }
            other => panic!("esperava UserAlreadyExists, veio: {other:?}"),
        }
    }

    #[test]
    fn us001_deve_rejeitar_senha_curta() {
        let (_repo, use_case) = setup();
        let err = use_case
            .execute(&dto("João Silva", "joao@example.com", "1234567"), now())
            .unwrap_err();
        assert!(err.to_string().contains("pelo menos 8 caracteres"));
    }

    #[test]
    fn us001_deve_rejeitar_nome_vazio() {
        let (_repo, use_case) = setup();
        let err = use_case
            .execute(&dto("", "joao@example.com", "senha1234"), now())
            .unwrap_err();
        assert_eq!(err.to_string(), "Nome é obrigatório");
    }

    #[test]
    fn us001_deve_rejeitar_email_invalido() {
        let (_repo, use_case) = setup();
        assert!(
            use_case
                .execute(&dto("João Silva", "emailinvalido", "senha1234"), now())
                .is_err()
        );
    }
}
