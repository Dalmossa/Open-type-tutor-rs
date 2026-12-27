//! RequestPasswordReset (RN16/RN17): token de uso único, TTL de 1h, enviado
//! por e-mail. A resposta é igual com ou sem usuário cadastrado. O
//! `devToken` só volta na resposta em desenvolvimento.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::config::auth_params::PASSWORD_RESET_TOKEN_TTL_MS;
use domain::entities::PasswordResetToken;
use domain::repositories::{PasswordResetTokenRepository, UserRepository};
use domain::value_objects::{Email, SessionId};

use crate::dtos::auth::{RequestPasswordResetDto, RequestPasswordResetResponse};
use crate::error::UseCaseError;
use crate::ports::TokenHasher;
use crate::ports::email::{EmailMessage, EmailSender};

const SAME_MESSAGE: &str =
    "Se o e-mail estiver cadastrado, você receberá instruções para redefinir a senha.";

pub struct RequestPasswordReset {
    user_repository: Arc<dyn UserRepository>,
    token_repository: Arc<dyn PasswordResetTokenRepository>,
    token_hasher: Arc<dyn TokenHasher>,
    web_base_url: String,
    email_sender: Arc<dyn EmailSender>,
    is_development: bool,
}

impl RequestPasswordReset {
    pub fn new(
        user_repository: Arc<dyn UserRepository>,
        token_repository: Arc<dyn PasswordResetTokenRepository>,
        token_hasher: Arc<dyn TokenHasher>,
        web_base_url: String,
        email_sender: Arc<dyn EmailSender>,
        is_development: bool,
    ) -> Self {
        Self {
            user_repository,
            token_repository,
            token_hasher,
            web_base_url,
            email_sender,
            is_development,
        }
    }

    pub fn execute(
        &self,
        dto: &RequestPasswordResetDto,
        now: DateTime<Utc>,
    ) -> Result<RequestPasswordResetResponse, UseCaseError> {
        let email = Email::create(&dto.email)?;
        let Some(user) = self.user_repository.find_by_email(&email)? else {
            return Ok(RequestPasswordResetResponse {
                message: SAME_MESSAGE.to_string(),
                dev_token: None,
            });
        };

        let token = SessionId::generate();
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

        let reset_link = format!(
            "{}/reset-password?token={}",
            self.web_base_url.trim_end_matches('/'),
            token.value()
        );
        self.email_sender.send(EmailMessage {
            to: dto.email.trim().to_string(),
            subject: "Redefinição de senha - OpenType Tutor".to_string(),
            body: format!(
                "Olá!\n\nPara definir uma nova senha, abra o link:\n{reset_link}\n\nO link expira em 1 hora. Se você não pediu isso, ignore este e-mail."
            ),
        });

        Ok(RequestPasswordResetResponse {
            message: SAME_MESSAGE.to_string(),
            dev_token: self.is_development.then(|| token.value().to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{FakeEmailSender, FakeTokenHasher, FakeUserRepository, test_user};
    use chrono::TimeZone;
    use domain::entities::UserRole;
    use domain::errors::RepoError;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeTokens(Mutex<Vec<PasswordResetToken>>);

    impl PasswordResetTokenRepository for FakeTokens {
        fn find_by_token_hash(&self, hash: &str) -> Result<Option<PasswordResetToken>, RepoError> {
            let tokens = self.0.lock().unwrap();
            Ok(tokens.iter().find(|t| t.token_hash() == hash).cloned())
        }
        fn save(&self, token: &PasswordResetToken) -> Result<(), RepoError> {
            self.0.lock().unwrap().push(token.clone());
            Ok(())
        }
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn run(
        address: &str,
        is_development: bool,
    ) -> (
        RequestPasswordResetResponse,
        Arc<FakeTokens>,
        Arc<FakeEmailSender>,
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
        let tokens = Arc::new(FakeTokens::default());
        let sender = Arc::new(FakeEmailSender::default());
        let use_case = RequestPasswordReset::new(
            users,
            tokens.clone(),
            Arc::new(FakeTokenHasher),
            "http://localhost:3002/".to_string(),
            sender.clone(),
            is_development,
        );
        let dto = RequestPasswordResetDto {
            email: address.to_string(),
        };
        (use_case.execute(&dto, now()).unwrap(), tokens, sender)
    }

    #[test]
    fn rn16_envia_link_e_guarda_apenas_o_hash() {
        let (response, tokens, sender) = run("joao@example.com", false);
        assert!(response.dev_token.is_none());

        let sent = sender.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, "joao@example.com");
        let link = "http://localhost:3002/reset-password?token=";
        let token = sent[0].body.split(link).nth(1).unwrap();
        let token = token.split_whitespace().next().unwrap();

        let stored = tokens
            .find_by_token_hash(&FakeTokenHasher.hash(token))
            .unwrap()
            .expect("token persistido pelo hash");
        assert!(!stored.is_used());
        assert_eq!(stored.expires_at(), now() + chrono::Duration::hours(1));
    }

    #[test]
    fn rn16_dev_token_so_em_desenvolvimento() {
        let (response, _, _) = run("joao@example.com", true);
        assert!(response.dev_token.is_some());
    }

    #[test]
    fn rn17_email_inexistente_nao_envia_nada() {
        let (response, tokens, sender) = run("ninguem@example.com", true);
        assert_eq!(response.message, SAME_MESSAGE);
        assert!(response.dev_token.is_none());
        assert!(tokens.0.lock().unwrap().is_empty());
        assert!(sender.sent.lock().unwrap().is_empty());
    }
}
