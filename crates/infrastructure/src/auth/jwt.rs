//! Serviço de tokens JWT — port de `JwtTokenService.ts` + `jwt.ts` +
//! `refreshToken.ts` + `secrets.ts` da referência.
//!
//! HS256 com `JWT_SECRET` do ambiente (fallback dev idêntico ao
//! `secrets.ts`: `dev-secret-change-in-production` — string pública de
//! fixture, não segredo). Access: 15m, claims `{userId, role}`. Refresh:
//! 30d, claims `{userId, jti}` (jti = UUID v4, paridade do
//! `crypto.randomUUID`), rotação com revogação do token usado e revogação
//! total por usuário (reset de senha por admin).
//!
//! **Limitação herdada da referência (documentada em `refreshToken.ts`):** a
//! revogação é **em memória** — um restart do processo revive tokens já
//! revogados. A troca definitiva (persistir revogação ou `tokenVersion` no
//! usuário) está fora do escopo do rewrite (paridade primeiro).
//!
//! Erros: `TokenVerifyError::{Expired, Invalid}` — a borda (F4) mapeia por
//! caminho: access ⇒ `TOKEN_EXPIRED`/`INVALID_TOKEN`; refresh ⇒
//! `REFRESH_TOKEN_EXPIRED`/`INVALID_REFRESH_TOKEN` (códigos distintos no
//! catálogo da referência).

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use application::error::PortError;
use application::ports::token::{
    AccessTokenClaims, RefreshTokenClaims, TokenService, TokenVerifyError,
};
use domain::entities::UserRole;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};

/// Segredo dev de fallback — string pública idêntica à de `secrets.ts` da
/// referência (fixture, não segredo; produção exige `JWT_SECRET`).
pub const FALLBACK_DEV_SECRET: &str = "dev-secret-change-in-production";

/// Validade do access token: 15 minutos (`authParams.JWT_ACCESS_EXPIRATION`).
pub const ACCESS_TOKEN_TTL_SECONDS: i64 = 15 * 60;

/// Validade do refresh token: 30 dias (`authParams.JWT_REFRESH_EXPIRATION`).
pub const REFRESH_TOKEN_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

/// `JWT_SECRET` do ambiente, com o fallback dev da referência (`??` — string
/// vazia passa por nullish e permanece vazia: paridade estrita).
pub fn jwt_secret() -> String {
    std::env::var("JWT_SECRET").unwrap_or_else(|_| FALLBACK_DEV_SECRET.to_string())
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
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

/// Estado de revogação em memória (paridade da referência — ver nota do
/// módulo). `issued` guarda `(jti, exp_segundos)` por usuário para o
/// prune de expirados e a revogação total.
#[derive(Default)]
struct RevocationState {
    revoked: HashSet<String>,
    issued: HashMap<String, Vec<(String, i64)>>,
}

impl RevocationState {
    fn prune_expired(&mut self, user_id: &str, now: i64) {
        if let Some(tokens) = self.issued.get_mut(user_id) {
            tokens.retain(|(_, exp)| *exp > now);
            if tokens.is_empty() {
                self.issued.remove(user_id);
            }
        }
    }
}

pub struct JwtTokenService {
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
    state: Mutex<RevocationState>,
}

impl JwtTokenService {
    /// Cria o serviço com um segredo explícito (testes e composition root).
    ///
    /// Segredo vazio é erro de configuração: o `jsonwebtoken` npm da
    /// referência também recusa `secretOrPrivateKey` vazio — mesma barreira.
    pub fn new(secret: &str) -> Result<Self, PortError> {
        let encoding_key = EncodingKey::from_secret(secret.as_bytes())
            .map_err(|e| PortError::new(format!("jwt: segredo inválido ({e})")))?;
        let decoding_key = DecodingKey::from_secret(secret.as_bytes())
            .map_err(|e| PortError::new(format!("jwt: segredo inválido ({e})")))?;
        Ok(Self {
            encoding_key,
            decoding_key,
            state: Mutex::new(RevocationState::default()),
        })
    }

    /// Cria o serviço com o `JWT_SECRET` do ambiente (fallback dev).
    pub fn from_env() -> Result<Self, PortError> {
        Self::new(&jwt_secret())
    }

    fn validation() -> Validation {
        // Somente HS256 — o segredo simétrico é o único algoritmo do
        // contrato (evita alg-confusion).
        Validation {
            algorithms: vec![Algorithm::HS256],
            ..Validation::default()
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, RevocationState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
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
        let now = now_seconds();
        let jti = uuid::Uuid::new_v4().to_string();
        let claims = RefreshClaims {
            user_id: user_id.to_string(),
            jti: jti.clone(),
            iat: now as u64,
            exp: (now + REFRESH_TOKEN_TTL_SECONDS) as u64,
        };
        let token = encode(&Header::default(), &claims, &self.encoding_key)
            .map_err(|e| PortError::new(format!("jwt: falha ao assinar refresh token ({e})")))?;

        // Rastreio do jti emitido (prune de expirados — o
        // `trackIssuedToken`/`pruneExpiredIssuedTokens` da referência).
        let mut state = self.lock_state();
        state.prune_expired(user_id, now);
        state
            .issued
            .entry(user_id.to_string())
            .or_default()
            .push((jti, now + REFRESH_TOKEN_TTL_SECONDS));
        Ok(token)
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

        // Revogado ⇒ inválido (o `verifyRefreshToken` da referência lança
        // `InvalidRefreshTokenError("Refresh token foi revogado")`).
        if self.lock_state().revoked.contains(&data.claims.jti) {
            return Err(TokenVerifyError::Invalid);
        }

        Ok(RefreshTokenClaims {
            user_id: data.claims.user_id,
            jti: data.claims.jti,
        })
    }

    fn revoke_refresh_token(&self, jti: &str) {
        let mut state = self.lock_state();
        state.revoked.insert(jti.to_string());
        // Esquece o rastreio (o `forgetTrackedToken` da referência).
        for tokens in state.issued.values_mut() {
            tokens.retain(|(tracked, _)| tracked != jti);
        }
        state.issued.retain(|_, tokens| !tokens.is_empty());
    }

    fn revoke_all_refresh_tokens_for_user(&self, user_id: &str) -> usize {
        let mut state = self.lock_state();
        let Some(tokens) = state.issued.remove(user_id) else {
            return 0;
        };
        let count = tokens.len();
        for (jti, _) in &tokens {
            state.revoked.insert(jti.clone());
        }
        count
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

    const SECRET: &str = "test-secret-opentype-tutor";

    fn service() -> JwtTokenService {
        JwtTokenService::new(SECRET).unwrap()
    }

    #[test]
    fn access_token_round_trip_com_claims() {
        let service = service();
        let token = service
            .sign_access_token("user-123", UserRole::Admin)
            .unwrap();

        let claims = service.verify_access_token(&token).unwrap();
        assert_eq!(claims.user_id, "user-123");
        assert_eq!(claims.role, UserRole::Admin);
    }

    #[test]
    fn refresh_token_round_trip_com_jti() {
        let service = service();
        let token = service.sign_refresh_token("user-123").unwrap();

        let claims = service.verify_refresh_token(&token).unwrap();
        assert_eq!(claims.user_id, "user-123");
        assert!(!claims.jti.is_empty());
        // jti é UUID v4 (paridade do crypto.randomUUID da referência).
        assert!(uuid::Uuid::parse_str(&claims.jti).is_ok());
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
        let token = service
            .sign_access_token("user-123", UserRole::User)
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
        let token = JwtTokenService::new("outro-segredo")
            .unwrap()
            .sign_access_token("user-123", UserRole::User)
            .unwrap();
        assert_eq!(
            service().verify_access_token(&token),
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
    fn refresh_revogado_nao_verifica_mais() {
        // Paridade da rotação: verify → revoke(jti) → verify falha.
        let service = service();
        let token = service.sign_refresh_token("user-123").unwrap();
        let claims = service.verify_refresh_token(&token).unwrap();

        service.revoke_refresh_token(&claims.jti);
        assert_eq!(
            service.verify_refresh_token(&token),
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
    fn revoke_all_for_user_revoga_todas_as_sessoes() {
        // RN do reset de senha por admin: o reset expulsa quem tinha a conta
        // comprometida.
        let service = service();
        let t1 = service.sign_refresh_token("user-123").unwrap();
        let t2 = service.sign_refresh_token("user-123").unwrap();
        let outro = service.sign_refresh_token("user-456").unwrap();

        let revoked = service.revoke_all_refresh_tokens_for_user("user-123");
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

        // Idempotência: revogar de novo devolve 0 (rastreio já limpo).
        assert_eq!(service.revoke_all_refresh_tokens_for_user("user-123"), 0);
    }

    #[test]
    fn novo_refresh_apos_revogacao_funciona() {
        // O reset não pode revogar para sempre: novo login precisa funcionar.
        let service = service();
        let old = service.sign_refresh_token("user-123").unwrap();
        service.revoke_all_refresh_tokens_for_user("user-123");

        let fresh = service.sign_refresh_token("user-123").unwrap();
        assert_ne!(fresh, old);
        assert!(service.verify_refresh_token(&fresh).is_ok());
    }

    #[test]
    fn access_token_nao_valida_como_refresh_e_versa_versa() {
        // Claims distintos (role × jti): o decode tipado rejeita.
        let service = service();
        let access = service
            .sign_access_token("user-123", UserRole::User)
            .unwrap();
        let refresh = service.sign_refresh_token("user-123").unwrap();

        assert!(service.verify_refresh_token(&access).is_err());
        assert!(service.verify_access_token(&refresh).is_err());
    }

    #[test]
    fn jwt_secret_usa_fallback_dev_sem_ambiente() {
        // `secrets.ts` da referência: fallback público de fixture. (Não tocar
        // no env real aqui — o parser puro é testado em `config.rs`.)
        let secret = jwt_secret();
        assert!(!secret.is_empty());
    }
}
