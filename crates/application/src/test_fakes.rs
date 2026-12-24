//! Dobros de teste da camada de aplicação (apenas `cfg(test)`).
//!
//! Espelham os dublês que a referência usa nos testes de caso de uso
//! (`InMemoryUserRepository`, `BcryptPasswordHasher`, `AuthPasswordValidator`,
//! `JwtTokenService`). As implementações **reais** chegam no F3
//! (infrastructure); aqui o contrato basta: hasher determinístico
//! (`hashed:<senha>` — o mesmo do `fakeHasher` dos testes da referência),
//! validator de mínimo 8 caracteres e token service opaco com revogação por
//! `jti` e por usuário.

use std::sync::Mutex;

use domain::entities::{User, UserRole};
use domain::errors::RepoError;
use domain::repositories::UserRepository;
use domain::value_objects::{Email, SessionId};

use crate::error::PortError;
use crate::ports::token::{
    AccessTokenClaims, RefreshTokenClaims, TokenHasher, TokenService, TokenVerifyError,
};
use crate::ports::{PasswordHasher, PasswordValidation, PasswordValidator};

/// `InMemoryUserRepository` — repositório de usuário em memória.
#[derive(Default)]
pub struct FakeUserRepository {
    users: Mutex<Vec<User>>,
}

impl FakeUserRepository {
    pub fn with_user(&self, user: User) {
        self.users.lock().unwrap().push(user);
    }
}

impl UserRepository for FakeUserRepository {
    fn save(&self, user: &User) -> Result<(), RepoError> {
        let mut users = self.users.lock().unwrap();
        if let Some(slot) = users.iter_mut().position(|u| u.id().equals(user.id())) {
            users[slot] = user.clone();
        } else {
            users.push(user.clone());
        }
        Ok(())
    }

    fn find_by_id(&self, id: &SessionId) -> Result<Option<User>, RepoError> {
        Ok(self
            .users
            .lock()
            .unwrap()
            .iter()
            .find(|u| u.id().equals(id))
            .cloned())
    }

    fn find_by_email(&self, email: &Email) -> Result<Option<User>, RepoError> {
        Ok(self
            .users
            .lock()
            .unwrap()
            .iter()
            .find(|u| u.email().equals(email))
            .cloned())
    }

    fn exists_by_email(&self, email: &Email) -> Result<bool, RepoError> {
        Ok(self
            .users
            .lock()
            .unwrap()
            .iter()
            .any(|u| u.email().equals(email)))
    }

    fn update_password(
        &self,
        user_id: &SessionId,
        new_password_hash: &str,
    ) -> Result<(), RepoError> {
        let mut users = self.users.lock().unwrap();
        let user = users
            .iter_mut()
            .find(|u| u.id().equals(user_id))
            .ok_or_else(|| RepoError::new("usuário não encontrado"))?;
        // User é imutável: reconstrói com o novo hash.
        let rebuilt = User::create(
            domain::entities::UserProps {
                id: Some(user.id().clone()),
                name: user.name().to_string(),
                email: user.email().clone(),
                password_hash: new_password_hash.to_string(),
                created_at: Some(user.created_at()),
                role: Some(user.role()),
            },
            user.created_at(),
        )
        .map_err(|e| RepoError::new(e.to_string()))?;
        *user = rebuilt;
        Ok(())
    }
}

/// `BcryptPasswordHasher` substituto determinístico — o mesmo formato do
/// `fakeHasher` dos testes da referência (`hashed:<senha>`). O hash bcrypt real
/// (12 rounds, `$2b$`) é testado no F3.
pub struct FakePasswordHasher;

impl PasswordHasher for FakePasswordHasher {
    fn hash(&self, password: &str) -> Result<String, PortError> {
        Ok(format!("hashed:{password}"))
    }

    fn compare(&self, password: &str, hash: &str) -> Result<bool, PortError> {
        Ok(hash == format!("hashed:{password}"))
    }
}

/// `AuthPasswordValidator` substituto — mínimo de 8 caracteres
/// (`MIN_PASSWORD_LENGTH`). A política real é portada no F3.
pub struct FakePasswordValidator;

impl PasswordValidator for FakePasswordValidator {
    fn validate(&self, password: &str) -> PasswordValidation {
        if password.chars().count() < 8 {
            PasswordValidation::invalid("Senha deve ter pelo menos 8 caracteres")
        } else {
            PasswordValidation::ok()
        }
    }
}

/// `JwtTokenService` substituto — tokens opacos determinísticos com revogação
/// por `jti` e por usuário (a mesma propriedade que o serviço real garante:
/// reset de senha expulsa todas as sessões). A criptografia JWT real (HS256,
/// expiração 15m/30d) é testada no F3.
#[derive(Default)]
pub struct FakeTokenService {
    issued: Mutex<Vec<(String, String)>>, // (token, jti)
    revoked: Mutex<Vec<String>>,          // tokens revogados
    counter: Mutex<u64>,
}

impl FakeTokenService {
    /// Um token já emitido e **não** revogado? (espelho de
    /// `isRefreshTokenRevoked` negativa dos testes da referência)
    pub fn is_refresh_token_active(&self, token: &str) -> bool {
        self.verify_refresh_token(token).is_ok()
    }

    pub fn revoked_count(&self) -> usize {
        self.revoked.lock().unwrap().len()
    }
}

impl TokenService for FakeTokenService {
    fn sign_access_token(&self, user_id: &str, role: UserRole) -> Result<String, PortError> {
        Ok(format!("access:{user_id}:{role:?}"))
    }

    fn sign_refresh_token(&self, user_id: &str) -> Result<String, PortError> {
        let mut counter = self.counter.lock().unwrap();
        *counter += 1;
        let jti = format!("jti{counter}");
        let token = format!("refresh:{user_id}:{jti}");
        self.issued.lock().unwrap().push((token.clone(), jti));
        Ok(token)
    }

    fn verify_access_token(&self, token: &str) -> Result<AccessTokenClaims, TokenVerifyError> {
        let rest = token
            .strip_prefix("access:")
            .ok_or(TokenVerifyError::Invalid)?;
        let (user_id, role) = rest.rsplit_once(':').ok_or(TokenVerifyError::Invalid)?;
        let role = match role {
            "User" => UserRole::User,
            "Admin" => UserRole::Admin,
            _ => return Err(TokenVerifyError::Invalid),
        };
        Ok(AccessTokenClaims {
            user_id: user_id.to_string(),
            role,
        })
    }

    fn verify_refresh_token(&self, token: &str) -> Result<RefreshTokenClaims, TokenVerifyError> {
        if self.revoked.lock().unwrap().iter().any(|t| t == token) {
            return Err(TokenVerifyError::Invalid);
        }
        let rest = token
            .strip_prefix("refresh:")
            .ok_or(TokenVerifyError::Invalid)?;
        let (user_id, jti) = rest.rsplit_once(':').ok_or(TokenVerifyError::Invalid)?;
        // Só vale token que este serviço emitiu (paridade: o JWT real exige
        // assinatura válida).
        if !self
            .issued
            .lock()
            .unwrap()
            .iter()
            .any(|(issued, _)| issued == token)
        {
            return Err(TokenVerifyError::Invalid);
        }
        Ok(RefreshTokenClaims {
            user_id: user_id.to_string(),
            jti: jti.to_string(),
        })
    }

    fn revoke_refresh_token(&self, jti: &str) {
        let matching: Vec<String> = self
            .issued
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, issued_jti)| issued_jti == jti)
            .map(|(token, _)| token.clone())
            .collect();
        self.revoked.lock().unwrap().extend(matching);
    }

    fn revoke_all_refresh_tokens_for_user(&self, user_id: &str) -> usize {
        let prefix = format!("refresh:{user_id}:");
        let matching: Vec<String> = self
            .issued
            .lock()
            .unwrap()
            .iter()
            .filter(|(token, _)| token.starts_with(&prefix))
            .map(|(token, _)| token.clone())
            .collect();
        let count = matching.len();
        self.revoked.lock().unwrap().extend(matching);
        count
    }
}

/// `Sha256TokenHasher` substituto — determinístico (o requisito do
/// `ITokenHasher`: mesmo token ⇒ mesmo hash). O SHA-256 real é portado no F3.
pub struct FakeTokenHasher;

impl TokenHasher for FakeTokenHasher {
    fn hash(&self, token: &str) -> String {
        format!("sha:{token}")
    }
}

/// Usuário de teste pronto (para seeds de repositório).
pub fn test_user(
    id: &str,
    name: &str,
    email: &str,
    password_hash: &str,
    created_at: chrono::DateTime<chrono::Utc>,
    role: UserRole,
) -> User {
    User::create(
        domain::entities::UserProps {
            id: Some(SessionId::parse(id).expect("id de teste é UUID válido")),
            name: name.to_string(),
            email: Email::create(email).expect("email de teste é válido"),
            password_hash: password_hash.to_string(),
            created_at: Some(created_at),
            role: Some(role),
        },
        created_at,
    )
    .expect("usuário de teste é válido")
}
