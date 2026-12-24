//! RequestPasswordReset — port de
//! `src/application/use-cases/RequestPasswordReset.ts`.
//!
//! RN16/RN17 — "esqueci a senha": token de uso único com TTL de 1h
//! (`PASSWORD_RESET_TOKEN_TTL_MS`). O provedor de e-mail está fora de escopo
//! (ADR-013): em desenvolvimento o token volta na resposta (`devToken`) para
//! dar fluxo ao teste local; em produção **nunca** é devolvido (seria canal de
//! vazamento) e logar também não serve — token em log é proibido.
//!
//! A resposta é idêntica com ou sem usuário cadastrado (não revelar existência
//! do e-mail). `is_development` vem do composition root (na referência,
//! `NODE_ENV !== 'production'` no módulo).

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::config::auth_params::PASSWORD_RESET_TOKEN_TTL_MS;
use domain::entities::PasswordResetToken;
use domain::repositories::{PasswordResetTokenRepository, UserRepository};
use domain::value_objects::{Email, SessionId};

use crate::dtos::auth::{RequestPasswordResetDto, RequestPasswordResetResponse};
use crate::error::UseCaseError;
use crate::ports::TokenHasher;

const SAME_MESSAGE: &str =
    "Se o e-mail estiver cadastrado, você receberá instruções para redefinir a senha.";

pub struct RequestPasswordReset {
    user_repository: Arc<dyn UserRepository>,
    token_repository: Arc<dyn PasswordResetTokenRepository>,
    token_hasher: Arc<dyn TokenHasher>,
    is_development: bool,
}

impl RequestPasswordReset {
    pub fn new(
        user_repository: Arc<dyn UserRepository>,
        token_repository: Arc<dyn PasswordResetTokenRepository>,
        token_hasher: Arc<dyn TokenHasher>,
        is_development: bool,
    ) -> Self {
        Self {
            user_repository,
            token_repository,
            token_hasher,
            is_development,
        }
    }

    /// Clock injetado por parâmetro (a referência injeta `Clock` no construtor;
    /// ADR-029 padroniza o parâmetro — um único `now` por execução, mais
    /// determinístico que os dois `this.now()` da referência).
    pub fn execute(
        &self,
        dto: &RequestPasswordResetDto,
        now: DateTime<Utc>,
    ) -> Result<RequestPasswordResetResponse, UseCaseError> {
        let email = Email::create(&dto.email)?;
        let user = self.user_repository.find_by_email(&email)?;

        // Não revelamos se o e-mail existe: a resposta é a mesma nos dois casos.
        let Some(user) = user else {
            return Ok(RequestPasswordResetResponse {
                message: SAME_MESSAGE.to_string(),
                dev_token: None,
            });
        };

        let token = SessionId::generate(); // UUID criptograficamente seguro
        let expires_at = now + chrono::Duration::milliseconds(PASSWORD_RESET_TOKEN_TTL_MS);

        let reset_token = PasswordResetToken::create(
            domain::entities::PasswordResetTokenProps {
                user_id: user.id().clone(),
                token_hash: self.token_hasher.hash(token.value()),
                expires_at,
                used_at: None,
            },
            now,
        )
        .map_err(UseCaseError::Validation)?;

        self.token_repository.save(&reset_token)?;

        Ok(RequestPasswordResetResponse {
            message: SAME_MESSAGE.to_string(),
            // Só em desenvolvimento; em produção a chave é omitida do JSON.
            dev_token: self.is_development.then(|| token.value().to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{FakeTokenHasher, FakeUserRepository, test_user};
    use chrono::TimeZone;
    use domain::entities::UserRole;
    use domain::errors::RepoError;
    use domain::value_objects::SessionId;
    use std::sync::Mutex;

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

    fn setup(
        is_development: bool,
    ) -> (
        Arc<FakeUserRepository>,
        Arc<FakePasswordResetTokenRepository>,
        RequestPasswordReset,
    ) {
        let users = Arc::new(FakeUserRepository::default());
        users.with_user(test_user(
            "550e8400-e29b-41d4-a716-446655440000",
            "João Silva",
            "joao@example.com",
            "hashed:senha1234",
            now(),
            UserRole::User,
        ));
        let tokens = Arc::new(FakePasswordResetTokenRepository::default());
        let use_case = RequestPasswordReset::new(
            users.clone(),
            tokens.clone(),
            Arc::new(FakeTokenHasher),
            is_development,
        );
        (users, tokens, use_case)
    }

    #[test]
    fn deve_gerar_token_e_retornar_dev_token_em_desenvolvimento() {
        let (_users, tokens, use_case) = setup(true);
        let result = use_case
            .execute(
                &RequestPasswordResetDto {
                    email: "joao@example.com".to_string(),
                },
                now(),
            )
            .unwrap();

        assert_eq!(result.message, SAME_MESSAGE);
        let dev_token = result.dev_token.expect("dev token em dev");
        assert!(SessionId::parse(&dev_token).is_ok());

        // O token foi persistido com hash (nunca em claro) e expira em 1h.
        let hasher = FakeTokenHasher;
        let stored = tokens.find_by_token_hash(&hasher.hash(&dev_token)).unwrap();
        assert!(stored.is_some());
        let stored = stored.unwrap();
        assert!(!stored.is_used());
        assert_eq!(stored.expires_at(), now() + chrono::Duration::hours(1));
    }

    #[test]
    fn em_producao_nao_revela_o_token() {
        let (_users, _tokens, use_case) = setup(false);
        let result = use_case
            .execute(
                &RequestPasswordResetDto {
                    email: "joao@example.com".to_string(),
                },
                now(),
            )
            .unwrap();
        assert!(result.dev_token.is_none());
        let json = serde_json::to_value(&result).unwrap();
        assert!(json.get("devToken").is_none()); // chave omitida, não null
    }

    #[test]
    fn email_inexistente_recebe_a_mesma_resposta() {
        // RN16/RN17 — não revelar existência do e-mail.
        let (_users, tokens, use_case) = setup(true);
        let result = use_case
            .execute(
                &RequestPasswordResetDto {
                    email: "ninguem@example.com".to_string(),
                },
                now(),
            )
            .unwrap();
        assert_eq!(result.message, SAME_MESSAGE);
        assert!(result.dev_token.is_none());
        assert!(tokens.tokens.lock().unwrap().is_empty());
    }

    #[test]
    fn email_invalido_e_erro() {
        let (_users, _tokens, use_case) = setup(true);
        assert!(
            use_case
                .execute(
                    &RequestPasswordResetDto {
                        email: "invalido".to_string(),
                    },
                    now(),
                )
                .is_err()
        );
    }
}
