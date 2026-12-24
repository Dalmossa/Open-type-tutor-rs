//! Entidade PasswordResetToken — port de
//! `src/domain/entities/PasswordResetToken.ts`.
//!
//! Recuperação de senha (ADR-013 da referência): token de uso único com TTL de
//! 1h (`PASSWORD_RESET_TOKEN_TTL_MS`). A própria referência já injeta `now` em
//! `create`/`isExpired`/`markAsUsed` ("com Clock mockada no passado, `new
//! Date()` interno rejeitaria um token válido"); o port mantém o clock
//! explícito.
//!
//! `create` exige `expiresAt` no futuro; `rehydrate` (caminho do repositório)
//! NÃO valida expiração — token expirado no banco é um fato, e cabe ao caso de
//! uso decidir o erro (senão um `Error` cru virava 500 em vez do 401
//! TOKEN_EXPIRED).

use chrono::{DateTime, Utc};

use crate::errors::{DomainError, ValidationError};
use crate::value_objects::SessionId;

/// Parâmetros — espelho de `PasswordResetTokenProps`.
#[derive(Debug, Clone)]
pub struct PasswordResetTokenProps {
    pub user_id: SessionId,
    pub token_hash: String,
    pub expires_at: DateTime<Utc>,
    pub used_at: Option<DateTime<Utc>>,
}

/// Token de recuperação de senha. Imutável.
#[derive(Debug, Clone)]
pub struct PasswordResetToken {
    user_id: SessionId,
    token_hash: String,
    expires_at: DateTime<Utc>,
    used_at: Option<DateTime<Utc>>,
}

impl PasswordResetToken {
    /// Cria um token **novo**: `expiresAt` precisa estar no futuro относительно
    /// do clock injetado.
    pub fn create(
        props: PasswordResetTokenProps,
        now: DateTime<Utc>,
    ) -> Result<Self, ValidationError> {
        validate_shape(&props)?;
        if props.expires_at <= now {
            return Err(ValidationError::new("expiresAt deve ser no futuro"));
        }
        Ok(Self {
            user_id: props.user_id,
            token_hash: props.token_hash,
            expires_at: props.expires_at,
            used_at: props.used_at,
        })
    }

    /// Reidrata um token **vindo do storage**. Não valida `expiresAt` contra o
    /// agora (ver módulo).
    pub fn rehydrate(props: PasswordResetTokenProps) -> Result<Self, ValidationError> {
        validate_shape(&props)?;
        Ok(Self {
            user_id: props.user_id,
            token_hash: props.token_hash,
            expires_at: props.expires_at,
            used_at: props.used_at,
        })
    }

    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        now >= self.expires_at
    }

    pub fn is_used(&self) -> bool {
        self.used_at.is_some()
    }

    /// Marca como usado. Token já usado ⇒ `TokenAlreadyUsed` (erro codificado:
    /// 409 TOKEN_ALREADY_USED na borda, nunca 500).
    pub fn mark_as_used(&self, now: DateTime<Utc>) -> Result<Self, DomainError> {
        if self.is_used() {
            return Err(DomainError::TokenAlreadyUsed(
                "Token de recuperação já utilizado".to_string(),
            ));
        }
        Ok(Self {
            used_at: Some(now),
            ..self.clone()
        })
    }

    pub fn user_id(&self) -> &SessionId {
        &self.user_id
    }

    pub fn token_hash(&self) -> &str {
        &self.token_hash
    }

    pub fn expires_at(&self) -> DateTime<Utc> {
        self.expires_at
    }

    pub fn used_at(&self) -> Option<DateTime<Utc>> {
        self.used_at
    }
}

/// Validações estruturais, comuns a `create` e `rehydrate`. Em Rust, userId é
/// tipo válido por construção; faltam tokenHash e (nada mais — `expires_at` é
/// `DateTime` não-nulo).
fn validate_shape(props: &PasswordResetTokenProps) -> Result<(), ValidationError> {
    if props.token_hash.is_empty() {
        return Err(ValidationError::new("tokenHash é obrigatório"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    const TOKEN_HASH: &str = "hashed-token-123";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn minutes(m: i64) -> Duration {
        Duration::minutes(m)
    }

    fn props(expires_in_minutes: i64) -> PasswordResetTokenProps {
        PasswordResetTokenProps {
            user_id: user_id(),
            token_hash: TOKEN_HASH.to_string(),
            expires_at: now() + minutes(expires_in_minutes),
            used_at: None,
        }
    }

    #[test]
    fn create_gera_token_valido() {
        let token = PasswordResetToken::create(props(60), now()).unwrap();
        assert!(token.user_id().equals(&user_id()));
        assert_eq!(token.token_hash(), TOKEN_HASH);
        assert_eq!(token.expires_at(), now() + minutes(60));
        assert!(token.used_at().is_none());
    }

    #[test]
    fn create_rejeita_token_hash_vazio() {
        let err = PasswordResetToken::create(
            PasswordResetTokenProps {
                token_hash: "".to_string(),
                ..props(60)
            },
            now(),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "tokenHash é obrigatório");
    }

    #[test]
    fn create_rejeita_expires_at_no_passado() {
        let err = PasswordResetToken::create(props(-10), now()).unwrap_err();
        assert_eq!(err.to_string(), "expiresAt deve ser no futuro");
    }

    #[test]
    fn is_expired() {
        let token = PasswordResetToken::create(props(60), now()).unwrap();
        assert!(!token.is_expired(now() + minutes(30)));
        assert!(token.is_expired(now() + minutes(90)));
    }

    #[test]
    fn is_used_e_mark_as_used_sao_imutaveis() {
        let token = PasswordResetToken::create(props(60), now()).unwrap();
        assert!(!token.is_used());

        let used = token.mark_as_used(now() + minutes(30)).unwrap();
        assert!(used.is_used());
        assert_eq!(used.used_at(), Some(now() + minutes(30)));
        assert!(!token.is_used()); // imutável
    }

    #[test]
    fn mark_as_used_lanca_token_already_used() {
        // TokenAlreadyUsedError (codificado), e não `Error` cru: um erro sem
        // `code` cai em 500 em vez do 409 TOKEN_ALREADY_USED.
        let used = PasswordResetToken::create(props(60), now())
            .unwrap()
            .mark_as_used(now() + minutes(30))
            .unwrap();

        let err = used.mark_as_used(now() + minutes(40)).unwrap_err();
        assert_eq!(err.code(), "TOKEN_ALREADY_USED");
        assert_eq!(err.to_string(), "Token de recuperação já utilizado");
    }

    #[test]
    fn rehydrate_idrata_token_expirado_sem_lancar() {
        // Caminho do repositório: token expirado no banco é um fato — o caso
        // de uso decide o erro (com `create`, ler do banco estourava e virava 500).
        let token = PasswordResetToken::rehydrate(PasswordResetTokenProps {
            expires_at: now() - minutes(10),
            ..props(60)
        })
        .unwrap();
        assert!(token.is_expired(now()));
    }

    #[test]
    fn rehydrate_preserva_used_at() {
        let used_at = now() - minutes(5);
        let token = PasswordResetToken::rehydrate(PasswordResetTokenProps {
            used_at: Some(used_at),
            ..props(60)
        })
        .unwrap();
        assert!(token.is_used());
        assert_eq!(token.used_at(), Some(used_at));
    }

    #[test]
    fn create_usa_o_now_injetado_nao_o_relogio_de_parede() {
        // Com clock no passado, o token de +60min continua válido.
        let past = now() - minutes(120);
        assert!(PasswordResetToken::create(props(60), past).is_ok());
    }
}
