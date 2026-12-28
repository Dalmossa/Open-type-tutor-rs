//! Serviço de tokens JWT — port de `JwtTokenService.ts` + `jwt.ts` +
//! `refreshToken.ts` + `secrets.ts` da referência, com revogação **persistida**
//! (RN16, RNF08; ADR-034).
//!
//! HS256 com `JWT_SECRET` do ambiente. Access: 15m, claims `{userId, role}`.
//! Refresh: 30d, claims `{userId, jti}` (jti = UUID v4), gravado na tabela
//! `refresh_tokens` no ato da emissão e marcado `revoked = 1` na rotação ou no
//! reset de senha. Diferentemente do cache em memória da referência, um token
//! revogado **não revive** após restart do processo.
//!
//! `JWT_SECRET`: fora de `NODE_ENV=development` é obrigatório, não pode ser o
//! fallback dev e deve ter ≥ 32 bytes; nunca é ecoado em erro ou log (RNF08).
//!
//! Erros: `TokenVerifyError::{Expired, Invalid}` — a borda (F4) mapeia por
//! caminho: access ⇒ `TOKEN_EXPIRED`/`INVALID_TOKEN`; refresh ⇒
//! `REFRESH_TOKEN_EXPIRED`/`INVALID_REFRESH_TOKEN` (catálogo PRD §28.5).

use std::sync::Arc;

use application::error::PortError;
use application::ports::token::{
    AccessTokenClaims, RefreshTokenClaims, TokenService, TokenVerifyError,
};
use application::ports::transaction::{RefreshTokenRepositoryTx, TransactionalTokenService};
use chrono::{Duration, Utc};
use domain::entities::{RefreshToken, UserRole};
use domain::repositories::RefreshTokenRepository;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Segredo dev de fallback — string pública de fixture (32 bytes), aceita
/// **apenas** com `NODE_ENV=development`. Nunca usar em produção.
pub const FALLBACK_DEV_SECRET: &str = "dev-secret-change-in-production!";

/// Comprimento mínimo do `JWT_SECRET` em bytes (HS256: 256 bits).
pub const MIN_JWT_SECRET_BYTES: usize = 32;

/// Validade do access token: 15 minutos (`authParams.JWT_ACCESS_EXPIRATION`).
pub const ACCESS_TOKEN_TTL_SECONDS: i64 = 15 * 60;

/// Validade do refresh token: 30 dias (`authParams.JWT_REFRESH_EXPIRATION`).
pub const REFRESH_TOKEN_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

/// Resolve `JWT_SECRET` do ambiente segundo o modo de execução.
///
/// - `NODE_ENV=development`: fallback dev permitido quando a variável não está
///   definida (aviso em log); `JWT_SECRET` definido ainda exige ≥ 32 bytes.
/// - Qualquer outro modo: `JWT_SECRET` obrigatório, ≥ 32 bytes e diferente do
///   fallback dev — caso contrário o boot falha sem ecoar o valor.
pub fn jwt_secret() -> Result<String, PortError> {
    let is_development = std::env::var("NODE_ENV").as_deref() == Ok("development");
    resolve_jwt_secret(std::env::var("JWT_SECRET").ok(), is_development)
}

/// Versão pura (testável sem mutar o env do processo) da resolução de segredo.
pub(crate) fn resolve_jwt_secret(
    from_env: Option<String>,
    is_development: bool,
) -> Result<String, PortError> {
    let secret = match from_env {
        Some(secret) => secret,
        None if is_development => {
            tracing::warn!("JWT_SECRET não definido: usando segredo de desenvolvimento");
            return Ok(FALLBACK_DEV_SECRET.to_string());
        }
        None => {
            return Err(PortError::new(
                "jwt: JWT_SECRET é obrigatório fora de development",
            ));
        }
    };
    if secret.len() < MIN_JWT_SECRET_BYTES {
        return Err(PortError::new(
            "jwt: JWT_SECRET deve ter no mínimo 32 bytes",
        ));
    }
    if !is_development && secret == FALLBACK_DEV_SECRET {
        return Err(PortError::new(
            "jwt: JWT_SECRET não pode usar o fallback de desenvolvimento",
        ));
    }
    Ok(secret)
}

fn now_seconds() -> i64 {
    Utc::now().timestamp()
}

/// Claims do access token — `{ userId, role, iat, exp }` da referência.
#[derive(Debug, Serialize, Deserialize)]
struct AccessClaims {
    #[serde(rename = "userId")]
    user_id: String,
    role: String,
    iat: u64,
    exp: u64,
}

/// Claims do refresh token — `{ userId, jti, iat, exp }` da referência.
#[derive(Debug, Serialize, Deserialize)]
struct RefreshClaims {
    #[serde(rename = "userId")]
    user_id: String,
    jti: String,
    iat: u64,
    exp: u64,
}

pub struct JwtTokenService {
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
    refresh_repository: Arc<dyn RefreshTokenRepository>,
}

impl JwtTokenService {
    /// Cria o serviço com segredo explícito e repositório de refresh tokens.
    /// Rejeita segredo com menos de 32 bytes (RNF08) — a mensagem nunca
    /// contém o valor do segredo.
    pub fn new(
        secret: &str,
        refresh_repository: Arc<dyn RefreshTokenRepository>,
    ) -> Result<Self, PortError> {
        if secret.len() < MIN_JWT_SECRET_BYTES {
            return Err(PortError::new(
                "jwt: JWT_SECRET deve ter no mínimo 32 bytes",
            ));
        }
        let encoding_key = EncodingKey::from_secret(secret.as_bytes())
            .map_err(|e| PortError::new(format!("jwt: segredo inválido ({e})")))?;
        let decoding_key = DecodingKey::from_secret(secret.as_bytes())
            .map_err(|e| PortError::new(format!("jwt: segredo inválido ({e})")))?;
        Ok(Self {
            encoding_key,
            decoding_key,
            refresh_repository,
        })
    }

    /// Cria o serviço com o `JWT_SECRET` do ambiente.
    pub fn from_env(
        refresh_repository: Arc<dyn RefreshTokenRepository>,
    ) -> Result<Self, PortError> {
        let secret = jwt_secret()?;
        Self::new(&secret, refresh_repository)
    }

    fn validation() -> Validation {
        // Somente HS256 — o segredo simétrico é o único algoritmo do
        // contrato (evita alg-confusion).
        Validation {
            algorithms: vec![Algorithm::HS256],
            ..Validation::default()
        }
    }
}

impl JwtTokenService {
    /// Constrói claims + assinatura + registro persistido; `persist` recebe o
    /// registro e decide se grava na conexão comum ou na transação ativa (D1).
    fn sign_refresh_token_with<F>(&self, user_id: &str, persist: F) -> Result<String, PortError>
    where
        F: FnOnce(&RefreshToken) -> Result<(), PortError>,
    {
        let now = Utc::now();
        let expires_at = now + Duration::seconds(REFRESH_TOKEN_TTL_SECONDS);
        let jti = Uuid::new_v4().to_string();
        let record = RefreshToken::create(user_id, jti.clone(), expires_at, now)
            .map_err(|e| PortError::new(format!("jwt: refresh token inválido ({e})")))?;

        let claims = RefreshClaims {
            user_id: user_id.to_string(),
            jti,
            iat: now.timestamp() as u64,
            exp: expires_at.timestamp() as u64,
        };
        let token = encode(&Header::default(), &claims, &self.encoding_key)
            .map_err(|e| PortError::new(format!("jwt: falha ao assinar refresh token ({e})")))?;

        // Persiste ANTES de devolver o token: nunca entregar um token que não
        // pode ser revogado (RN16/RNF08).
        persist(&record)?;
        Ok(token)
    }
}

impl TransactionalTokenService for JwtTokenService {
    fn sign_access_token(&self, user_id: &str, role: UserRole) -> Result<String, PortError> {
        TokenService::sign_access_token(self, user_id, role)
    }

    fn sign_refresh_token_in(
        &self,
        user_id: &str,
        refresh_tokens: &dyn RefreshTokenRepositoryTx,
    ) -> Result<String, PortError> {
        self.sign_refresh_token_with(user_id, |record| {
            refresh_tokens
                .save(record)
                .map_err(|e| PortError::new(format!("jwt: falha ao persistir refresh token ({e})")))
        })
    }

    fn revoke_refresh_cas_in(
        &self,
        user_id: &str,
        jti: &str,
        now_iso: &str,
        refresh_tokens: &dyn RefreshTokenRepositoryTx,
    ) -> Result<bool, PortError> {
        refresh_tokens
            .revoke_cas(user_id, jti, now_iso)
            .map_err(|e| PortError::new(format!("jwt: falha ao revogar refresh token ({e})")))
    }
}

impl TokenService for JwtTokenService {
    fn sign_access_token(&self, user_id: &str, role: UserRole) -> Result<String, PortError> {
        let now = now_seconds();
        let claims = AccessClaims {
            user_id: user_id.to_string(),
            role: role.as_str().to_string(),
            iat: now as u64,
            exp: (now + ACCESS_TOKEN_TTL_SECONDS) as u64,
        };
        encode(&Header::default(), &claims, &self.encoding_key)
            .map_err(|e| PortError::new(format!("jwt: falha ao assinar access token ({e})")))
    }

    fn sign_refresh_token(&self, user_id: &str) -> Result<String, PortError> {
        self.sign_refresh_token_with(user_id, |record| {
            self.refresh_repository
                .save(record)
                .map_err(|e| PortError::new(format!("jwt: falha ao persistir refresh token ({e})")))
        })
    }

    fn verify_access_token(&self, token: &str) -> Result<AccessTokenClaims, TokenVerifyError> {
        let data = decode::<AccessClaims>(token, &self.decoding_key, &Self::validation())
            .map_err(map_verify_error)?;
        let role = match data.claims.role.as_str() {
            "user" => UserRole::User,
            "admin" => UserRole::Admin,
            _ => return Err(TokenVerifyError::Invalid),
        };
        Ok(AccessTokenClaims {
            user_id: data.claims.user_id,
            role,
        })
    }

    fn verify_refresh_token(&self, token: &str) -> Result<RefreshTokenClaims, TokenVerifyError> {
        let data = decode::<RefreshClaims>(token, &self.decoding_key, &Self::validation())
            .map_err(map_verify_error)?;

        // Fonte da verdade: o registro persistido. Falha de leitura fecha o
        // acesso (fail-closed) — nunca aceita um token cuja revogação não
        // pôde ser confirmada no banco (RN16).
        let stored = match self.refresh_repository.find_by_jti(&data.claims.jti) {
            Ok(Some(stored)) => stored,
            Ok(None) => return Err(TokenVerifyError::Invalid),
            Err(_) => {
                tracing::error!("jwt: falha ao consultar refresh token no repositório");
                return Err(TokenVerifyError::Invalid);
            }
        };
        if stored.is_revoked()
            || stored.is_expired(Utc::now())
            || stored.user_id() != data.claims.user_id
        {
            return Err(TokenVerifyError::Invalid);
        }

        Ok(RefreshTokenClaims {
            user_id: data.claims.user_id,
            jti: data.claims.jti,
        })
    }

    fn revoke_refresh_token(&self, jti: &str) -> Result<(), PortError> {
        self.refresh_repository
            .revoke(jti)
            .map_err(|e| PortError::new(format!("jwt: falha ao revogar refresh token ({e})")))
    }

    fn revoke_all_refresh_tokens_for_user(&self, user_id: &str) -> Result<usize, PortError> {
        self.refresh_repository
            .revoke_all_for_user(user_id)
            .map_err(|e| PortError::new(format!("jwt: falha ao revogar sessões ({e})")))
    }
}

/// `jwt.TokenExpiredError` ⇒ `Expired`; todo o resto ⇒ `Invalid` (paridade
/// do mapeamento da referência: expirado tem código próprio, o resto é
/// inválido).
fn map_verify_error(error: jsonwebtoken::errors::Error) -> TokenVerifyError {
    use jsonwebtoken::errors::ErrorKind;
    match error.kind() {
        ErrorKind::ExpiredSignature => TokenVerifyError::Expired,
        _ => TokenVerifyError::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::new_shared_connection;
    use crate::repositories::refresh_token::SqliteRefreshTokenRepository;

    const SECRET: &str = "test-secret-opentype-tutor-32bytes!!";

    fn service() -> JwtTokenService {
        let conn = rusqlite::Connection::open_in_memory().expect("banco em memória");
        crate::database::migrate(&conn).expect("migrações");
        let repo = Arc::new(SqliteRefreshTokenRepository::new(new_shared_connection(
            conn,
        )));
        JwtTokenService::new(SECRET, repo).unwrap()
    }

    #[test]
    fn access_token_round_trip_com_claims() {
        let service = service();
        let token = application::ports::TokenService::sign_access_token(
            &service,
            "user-123",
            UserRole::Admin,
        )
        .unwrap();

        let claims = service.verify_access_token(&token).unwrap();
        assert_eq!(claims.user_id, "user-123");
        assert_eq!(claims.role, UserRole::Admin);
    }

    #[test]
    fn refresh_token_round_trip_com_jti_persistido() {
        let service = service();
        let token = service.sign_refresh_token("user-123").unwrap();

        let claims = service.verify_refresh_token(&token).unwrap();
        assert_eq!(claims.user_id, "user-123");
        // jti é UUID v4 (paridade do crypto.randomUUID da referência).
        assert!(Uuid::parse_str(&claims.jti).is_ok());
    }

    #[test]
    fn access_token_expirado_e_expired() {
        // Token assinado com o mesmo segredo mas `exp` no passado.
        let claims = AccessClaims {
            user_id: "user-123".to_string(),
            role: "user".to_string(),
            iat: 1_700_000_000,
            exp: 1_700_000_900, // 15 min depois de iat, ambos no passado
        };
        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
        )
        .unwrap();

        assert_eq!(
            service().verify_access_token(&token),
            Err(TokenVerifyError::Expired)
        );
    }

    #[test]
    fn token_adulterado_e_invalid() {
        let service = service();
        let token = application::ports::TokenService::sign_access_token(
            &service,
            "user-123",
            UserRole::User,
        )
        .unwrap();
        let mut chars: Vec<char> = token.chars().collect();
        // Adultera a assinatura (último caractere).
        let last = chars.len() - 1;
        chars[last] = if chars[last] == 'a' { 'b' } else { 'a' };
        let tampered: String = chars.into_iter().collect();

        assert_eq!(
            service.verify_access_token(&tampered),
            Err(TokenVerifyError::Invalid)
        );
    }

    #[test]
    fn token_com_outro_segredo_e_invalid() {
        let token = application::ports::TokenService::sign_access_token(
            &service(),
            "user-123",
            UserRole::User,
        )
        .unwrap();
        let outra = JwtTokenService::new(
            "outro-segredo-com-32-bytes-ou-mais!!",
            Arc::new(
                crate::repositories::refresh_token::SqliteRefreshTokenRepository::new(
                    new_shared_connection(rusqlite::Connection::open_in_memory().unwrap()),
                ),
            ),
        )
        .unwrap();
        assert_eq!(
            outra.verify_access_token(&token),
            Err(TokenVerifyError::Invalid)
        );
    }

    #[test]
    fn token_invalido_qualquer_e_invalid() {
        assert_eq!(
            service().verify_access_token("tokeninvalido"),
            Err(TokenVerifyError::Invalid)
        );
    }

    #[test]
    fn rn16_refresh_revogado_nao_verifica_mais() {
        // Paridade da rotação: verify → revoke(jti) → verify falha.
        let service = service();
        let token = service.sign_refresh_token("user-123").unwrap();
        let claims = service.verify_refresh_token(&token).unwrap();

        service.revoke_refresh_token(&claims.jti).unwrap();
        assert_eq!(
            service.verify_refresh_token(&token),
            Err(TokenVerifyError::Invalid)
        );
    }

    #[test]
    fn rn16_revogacao_persiste_apos_restart_do_token_service() {
        // A correção do risco crítico R-01: o mesmo banco, novo serviço —
        // tokens revogados não podem renascer.
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::database::migrate(&conn).unwrap();
        let shared = new_shared_connection(conn);
        let service1 = JwtTokenService::new(
            SECRET,
            Arc::new(SqliteRefreshTokenRepository::new(shared.clone())),
        )
        .unwrap();
        let token = service1.sign_refresh_token("user-123").unwrap();
        let claims = service1.verify_refresh_token(&token).unwrap();
        service1.revoke_refresh_token(&claims.jti).unwrap();
        drop(service1);

        let service2 =
            JwtTokenService::new(SECRET, Arc::new(SqliteRefreshTokenRepository::new(shared)))
                .unwrap();
        assert_eq!(
            service2.verify_refresh_token(&token),
            Err(TokenVerifyError::Invalid)
        );
        // E um novo login continua funcionando.
        let fresh = service2.sign_refresh_token("user-123").unwrap();
        assert!(service2.verify_refresh_token(&fresh).is_ok());
    }

    #[test]
    fn rn16_refresh_sem_registro_no_banco_e_invalido() {
        // Fail-closed: token assinado com o segredo mas nunca emitido/persistido
        // (inclui tokens antigos de antes da migração 0002 — ADR-034).
        let claims = RefreshClaims {
            user_id: "user-123".to_string(),
            jti: Uuid::new_v4().to_string(),
            iat: now_seconds() as u64,
            exp: (now_seconds() + REFRESH_TOKEN_TTL_SECONDS) as u64,
        };
        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
        )
        .unwrap();
        assert_eq!(
            service().verify_refresh_token(&token),
            Err(TokenVerifyError::Invalid)
        );
    }

    #[test]
    fn refresh_revogado_expirado_devolve_expired() {
        let claims = RefreshClaims {
            user_id: "user-123".to_string(),
            jti: "jti-passado".to_string(),
            iat: 1_700_000_000,
            exp: 1_700_000_900,
        };
        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
        )
        .unwrap();
        assert_eq!(
            service().verify_refresh_token(&token),
            Err(TokenVerifyError::Expired)
        );
    }

    #[test]
    fn rn16_revoke_all_for_user_revoga_todas_as_sessoes() {
        let service = service();
        let t1 = service.sign_refresh_token("user-123").unwrap();
        let t2 = service.sign_refresh_token("user-123").unwrap();
        let outro = service.sign_refresh_token("user-456").unwrap();

        let revoked = service
            .revoke_all_refresh_tokens_for_user("user-123")
            .unwrap();
        assert_eq!(revoked, 2);

        assert_eq!(
            service.verify_refresh_token(&t1),
            Err(TokenVerifyError::Invalid)
        );
        assert_eq!(
            service.verify_refresh_token(&t2),
            Err(TokenVerifyError::Invalid)
        );
        // Outro usuário não é afetado.
        assert!(service.verify_refresh_token(&outro).is_ok());

        // Idempotência: revogar de novo devolve 0.
        assert_eq!(
            service
                .revoke_all_refresh_tokens_for_user("user-123")
                .unwrap(),
            0
        );
    }

    #[test]
    fn novo_refresh_apos_revogacao_funciona() {
        // O reset não pode revogar para sempre: novo login precisa funcionar.
        let service = service();
        let old = service.sign_refresh_token("user-123").unwrap();
        service
            .revoke_all_refresh_tokens_for_user("user-123")
            .unwrap();

        let fresh = service.sign_refresh_token("user-123").unwrap();
        assert_ne!(fresh, old);
        assert!(service.verify_refresh_token(&fresh).is_ok());
    }

    #[test]
    fn access_token_nao_valida_como_refresh_e_versa_versa() {
        let service = service();
        let access = application::ports::TokenService::sign_access_token(
            &service,
            "user-123",
            UserRole::User,
        )
        .unwrap();
        let refresh = service.sign_refresh_token("user-123").unwrap();

        assert!(service.verify_refresh_token(&access).is_err());
        assert!(service.verify_access_token(&refresh).is_err());
    }

    #[test]
    fn rnf08_jwt_secret_curto_e_rejeitado_sem_ecoar_o_valor() {
        let err = JwtTokenService::new(
            "curto",
            Arc::new(SqliteRefreshTokenRepository::new(new_shared_connection(
                rusqlite::Connection::open_in_memory().unwrap(),
            ))),
        )
        .err()
        .expect("segredo curto deve falhar");
        assert!(err.to_string().contains("32 bytes"));
        assert!(!err.to_string().contains("curto"));
    }

    #[test]
    fn rnf08_jwt_secret_obrigatorio_fora_de_development() {
        assert!(resolve_jwt_secret(None, false).is_err());
        assert!(resolve_jwt_secret(None, true).unwrap() == FALLBACK_DEV_SECRET);
        assert!(resolve_jwt_secret(Some("a".repeat(31)), false).is_err());
        assert!(resolve_jwt_secret(Some("a".repeat(32)), false).is_ok());
        assert!(resolve_jwt_secret(Some(FALLBACK_DEV_SECRET.to_string()), false).is_err());
        // O fallback ainda é aceito em development (fixture local).
        assert!(resolve_jwt_secret(Some(FALLBACK_DEV_SECRET.to_string()), true).is_ok());
        // Mensagens de erro nunca ecoam o segredo.
        let err = resolve_jwt_secret(Some("segredo-curto".to_string()), false).unwrap_err();
        assert!(!err.to_string().contains("segredo-curto"));
    }
}
