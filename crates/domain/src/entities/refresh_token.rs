//! RefreshToken — entidade de domínio para refresh tokens persistentes
//! (RN16, RNF08; ADR-034).
//!
//! A fonte da verdade da revogação é a coluna `revoked` da tabela
//! `refresh_tokens` no SQLite: diferente do cache em memória da referência,
//! um token revogado não volta a valer após restart do processo.
//!
//! `create` exige `expiresAt` no futuro e `jti`/`userId` não vazios;
//! `rehydrate` (caminho do repositório) não revalida expiração — um token
//! expirado no banco é um fato, e a verificação do JWT decide o erro
//! (`REFRESH_TOKEN_EXPIRED` vs `INVALID_REFRESH_TOKEN`).

use chrono::{DateTime, Utc};

use crate::errors::ValidationError;

/// Refresh token persistido, identificado pelo `jti` do JWT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshToken {
    user_id: String,
    jti: String,
    expires_at: DateTime<Utc>,
    revoked: bool,
    created_at: DateTime<Utc>,
}

impl RefreshToken {
    /// Cria um refresh token recém-emitido — `expiresAt` precisa estar no
    /// futuro em relação ao clock injetado.
    pub fn create(
        user_id: impl Into<String>,
        jti: impl Into<String>,
        expires_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<Self, ValidationError> {
        let user_id = user_id.into();
        let jti = jti.into();
        validate_shape(&user_id, &jti)?;
        if expires_at <= now {
            return Err(ValidationError::new("expiresAt deve ser no futuro"));
        }
        Ok(Self {
            user_id,
            jti,
            expires_at,
            revoked: false,
            created_at: now,
        })
    }

    /// Reidrata um token vindo do storage. Não valida expiração contra o agora.
    pub fn rehydrate(
        user_id: impl Into<String>,
        jti: impl Into<String>,
        expires_at: DateTime<Utc>,
        revoked: bool,
        created_at: DateTime<Utc>,
    ) -> Result<Self, ValidationError> {
        let user_id = user_id.into();
        let jti = jti.into();
        validate_shape(&user_id, &jti)?;
        Ok(Self {
            user_id,
            jti,
            expires_at,
            revoked,
            created_at,
        })
    }

    pub fn user_id(&self) -> &str {
        &self.user_id
    }

    pub fn jti(&self) -> &str {
        &self.jti
    }

    pub fn expires_at(&self) -> DateTime<Utc> {
        self.expires_at
    }

    pub fn created_at(&self) -> DateTime<Utc> {
        self.created_at
    }

    pub fn is_revoked(&self) -> bool {
        self.revoked
    }

    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        now >= self.expires_at
    }

    /// Devolve o token revogado, sem mutar o original.
    pub fn revoke(&self) -> Self {
        Self {
            revoked: true,
            ..self.clone()
        }
    }
}

fn validate_shape(user_id: &str, jti: &str) -> Result<(), ValidationError> {
    if user_id.is_empty() {
        return Err(ValidationError::new("userId é obrigatório"));
    }
    if jti.is_empty() {
        return Err(ValidationError::new("jti é obrigatório"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 27, 12, 0, 0).unwrap()
    }

    #[test]
    fn rn16_refresh_token_criado_e_ativo_com_jti_e_expiracao() {
        let expires_at = now() + Duration::days(30);
        let token = RefreshToken::create("user-123", "jti-uuid-v4", expires_at, now()).unwrap();

        assert_eq!(token.user_id(), "user-123");
        assert_eq!(token.jti(), "jti-uuid-v4");
        assert_eq!(token.expires_at(), expires_at);
        assert_eq!(token.created_at(), now());
        assert!(!token.is_revoked());
        assert!(!token.is_expired(now() + Duration::days(29)));
        assert!(token.is_expired(now() + Duration::days(31)));
    }

    #[test]
    fn rn16_create_rejeita_jti_ou_user_id_vazios_e_expiracao_no_passado() {
        let future = now() + Duration::days(30);
        assert!(RefreshToken::create("", "jti", future, now()).is_err());
        assert!(RefreshToken::create("user-123", "", future, now()).is_err());
        assert!(RefreshToken::create("user-123", "jti", now(), now()).is_err());
        assert!(
            RefreshToken::create("user-123", "jti", now() - Duration::seconds(1), now()).is_err()
        );
    }

    #[test]
    fn rn16_revoke_e_imutavel() {
        let token =
            RefreshToken::create("user-123", "jti", now() + Duration::days(30), now()).unwrap();
        let revoked = token.revoke();

        assert!(!token.is_revoked());
        assert!(revoked.is_revoked());
        assert_eq!(revoked.jti(), token.jti());
    }

    #[test]
    fn rn16_rehydrate_preserva_revoked_e_created_at_sem_revalidar_expiracao() {
        let created_at = now() - Duration::days(31);
        let expires_at = now() - Duration::days(1);
        let token =
            RefreshToken::rehydrate("user-123", "jti", expires_at, true, created_at).unwrap();

        assert!(token.is_revoked());
        assert_eq!(token.created_at(), created_at);
        assert!(token.is_expired(now()));
    }
}
