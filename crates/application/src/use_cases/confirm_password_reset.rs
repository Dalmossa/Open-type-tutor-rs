//! ConfirmPasswordReset — port de
//! `src/application/use-cases/ConfirmPasswordReset.ts`.
//!
//! Fluxo "esqueci a senha" (parte 2): hash do token → busca → inválido /
//! expirado / já usado (erros **codificados**: 401/401/409 — nunca 500) →
//! usuário → nova senha → marca token como usado.
//!
//! Dependências agrupadas no construtor (mesma razão da referência: a
//! assinatura posicional com 5 dependências estourava o limite de parâmetros,
//! e o objeto nomeia as dependências — `password_hasher` e `token_hasher` são
//! structuralmente iguais e o compilador não os distingue se trocados em
//! silêncio; em Rust os tipos distintos já protegem, e o struct mantém a
//! clareza).

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::errors::DomainError;
use domain::repositories::{PasswordResetTokenRepository, UserRepository};

use crate::dtos::auth::{ConfirmPasswordResetDto, ConfirmPasswordResetResponse};
use crate::error::UseCaseError;
use crate::ports::{PasswordHasher, TokenHasher};

pub struct ConfirmPasswordReset {
    user_repository: Arc<dyn UserRepository>,
    token_repository: Arc<dyn PasswordResetTokenRepository>,
    password_hasher: Arc<dyn PasswordHasher>,
    token_hasher: Arc<dyn TokenHasher>,
}

impl ConfirmPasswordReset {
    pub fn new(
        user_repository: Arc<dyn UserRepository>,
        token_repository: Arc<dyn PasswordResetTokenRepository>,
        password_hasher: Arc<dyn PasswordHasher>,
        token_hasher: Arc<dyn TokenHasher>,
    ) -> Self {
        Self {
            user_repository,
            token_repository,
            password_hasher,
            token_hasher,
        }
    }

    pub fn execute(
        &self,
        dto: &ConfirmPasswordResetDto,
        now: DateTime<Utc>,
    ) -> Result<ConfirmPasswordResetResponse, UseCaseError> {
        let token_hash = self.token_hasher.hash(&dto.token);
        let token = self
            .token_repository
            .find_by_token_hash(&token_hash)
            .map_err(UseCaseError::Storage)?;

        let Some(token) = token else {
            return Err(UseCaseError::Domain(DomainError::TokenInvalid(
                "Token de recuperação inválido".to_string(),
            )));
        };

        if token.is_expired(now) {
            return Err(UseCaseError::Domain(DomainError::TokenExpired(
                "Token de recuperação expirado".to_string(),
            )));
        }

        if token.is_used() {
            return Err(UseCaseError::Domain(DomainError::TokenAlreadyUsed(
                "Token de recuperação já utilizado".to_string(),
            )));
        }

        let user = self
            .user_repository
            .find_by_id(token.user_id())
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

        // Marca token como usado (uso único).
        let used_token = token.mark_as_used(now).map_err(UseCaseError::Domain)?;
        self.token_repository
            .save(&used_token)
            .map_err(UseCaseError::Storage)?;

        Ok(ConfirmPasswordResetResponse {
            message: "Senha redefinida com sucesso.".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{FakePasswordHasher, FakeTokenHasher, FakeUserRepository, test_user};
    use chrono::TimeZone;
    use domain::entities::{PasswordResetToken, PasswordResetTokenProps, UserRole};
    use domain::errors::RepoError;
    use domain::value_objects::SessionId;
    use std::sync::Mutex;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";

    #[derive(Default)]
    struct FakePasswordResetTokenRepository {
        tokens: Mutex<Vec<PasswordResetToken>>,
    }

    impl PasswordResetTokenRepository for FakePasswordResetTokenRepository {
        fn find_by_token_hash(
            &self,
            token_hash: &str,
        ) -> Result<Option<PasswordResetToken>, RepoError> {
            Ok(self
                .tokens
                .lock()
                .unwrap()
                .iter()
                .find(|t| t.token_hash() == token_hash)
                .cloned())
        }
        fn save(&self, token: &PasswordResetToken) -> Result<(), RepoError> {
            let mut tokens = self.tokens.lock().unwrap();
            if let Some(slot) = tokens
                .iter_mut()
                .position(|t| t.user_id().equals(token.user_id()))
            {
                tokens[slot] = token.clone();
            } else {
                tokens.push(token.clone());
            }
            Ok(())
        }
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn setup() -> (
        Arc<FakeUserRepository>,
        Arc<FakePasswordResetTokenRepository>,
        ConfirmPasswordReset,
    ) {
        let users = Arc::new(FakeUserRepository::default());
        users.with_user(test_user(
            USER_ID,
            "João Silva",
            "joao@example.com",
            "hashed:senha1234",
            now(),
            UserRole::User,
        ));
        let tokens = Arc::new(FakePasswordResetTokenRepository::default());
        let use_case = ConfirmPasswordReset::new(
            users.clone(),
            tokens.clone(),
            Arc::new(FakePasswordHasher),
            Arc::new(FakeTokenHasher),
        );
        (users, tokens, use_case)
    }

    fn store_token(
        tokens: &FakePasswordResetTokenRepository,
        expires_at: chrono::DateTime<Utc>,
        used_at: Option<chrono::DateTime<Utc>>,
    ) -> String {
        let raw = "token-raw-123";
        let token = PasswordResetToken::rehydrate(PasswordResetTokenProps {
            user_id: SessionId::parse(USER_ID).unwrap(),
            token_hash: FakeTokenHasher.hash(raw),
            expires_at,
            used_at,
        })
        .unwrap();
        tokens.save(&token).unwrap();
        raw.to_string()
    }

    #[test]
    fn token_valido_troca_a_senha_e_marca_o_token() {
        let (users, tokens, use_case) = setup();
        let raw = store_token(&tokens, now() + chrono::Duration::hours(1), None);

        let result = use_case
            .execute(
                &ConfirmPasswordResetDto {
                    token: raw,
                    new_password: "senha-nova-123".to_string(),
                },
                now(),
            )
            .unwrap();
        assert_eq!(result.message, "Senha redefinida com sucesso.");

        let user = users
            .find_by_id(&SessionId::parse(USER_ID).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(user.password_hash(), "hashed:senha-nova-123");

        // Token marcado como usado (uso único).
        let stored = tokens
            .find_by_token_hash(&FakeTokenHasher.hash("token-raw-123"))
            .unwrap()
            .unwrap();
        assert!(stored.is_used());
    }

    #[test]
    fn token_desconhecido_e_invalido() {
        let (_users, _tokens, use_case) = setup();
        let err = use_case
            .execute(
                &ConfirmPasswordResetDto {
                    token: "nao-existe".to_string(),
                    new_password: "senha-nova-123".to_string(),
                },
                now(),
            )
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::TokenInvalid(message)) => {
                assert_eq!(message, "Token de recuperação inválido");
            }
            other => panic!("esperava TokenInvalid, veio: {other:?}"),
        }
    }

    #[test]
    fn token_expirado_e_erro_codificado() {
        let (_users, tokens, use_case) = setup();
        let raw = store_token(&tokens, now() - chrono::Duration::minutes(10), None);
        let err = use_case
            .execute(
                &ConfirmPasswordResetDto {
                    token: raw,
                    new_password: "senha-nova-123".to_string(),
                },
                now(),
            )
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::TokenExpired(message)) => {
                assert_eq!(message, "Token de recuperação expirado");
            }
            other => panic!("esperava TokenExpired, veio: {other:?}"),
        }
    }

    #[test]
    fn token_ja_usado_repete_token_already_used_nao_500() {
        // RN: uso único — a segunda tentativa com o mesmo token devolve
        // TOKEN_ALREADY_USED (409), nunca 500 (lição do e2e da referência).
        let (_users, tokens, use_case) = setup();
        let raw = store_token(&tokens, now() + chrono::Duration::hours(1), None);
        let dto = ConfirmPasswordResetDto {
            token: raw,
            new_password: "senha-nova-123".to_string(),
        };

        use_case.execute(&dto, now()).unwrap();

        let err = use_case.execute(&dto, now()).unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::TokenAlreadyUsed(message)) => {
                assert_eq!(message, "Token de recuperação já utilizado");
            }
            other => panic!("esperava TokenAlreadyUsed, veio: {other:?}"),
        }
    }
}
