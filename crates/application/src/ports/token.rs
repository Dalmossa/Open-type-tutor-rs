//! Ports de token — espelhos de `ITokenService` e `ITokenHasher`.
//!
//! `ITokenHasher` é deliberadamente **não** o `PasswordHasher`: bcrypt é
//! salgado, então `hash(t)` nunca devolveria o mesmo valor para o mesmo `t` e
//! a busca por token no repositório (`find_by_token_hash`) nunca encontraria
//! nada. Aqui a determinística é requisito (SHA-256 sem sal em F3 — token de
//! alta entropia não precisa de sal).

use domain::entities::UserRole;

use crate::error::PortError;

/// Claims do access token — payload `{ userId, role }` da referência.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessTokenClaims {
    pub user_id: String,
    pub role: UserRole,
}

/// Claims do refresh token — payload `{ userId, jti }` da referência.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshTokenClaims {
    pub user_id: String,
    pub jti: String,
}

/// Erro de verificação de token. A borda (F4) mapeia para os códigos do
/// catálogo: `Expired` ⇒ `TOKEN_EXPIRED` (401), `Invalid` ⇒ `INVALID_TOKEN`
/// (401) — paridade com `JwtTokenService.verifyAccessToken` da referência.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenVerifyError {
    #[error("token expirado")]
    Expired,
    #[error("token inválido")]
    Invalid,
}

/// Serviço de tokens JWT — `ITokenService` da referência (JwtTokenService em
/// F3: HS256, access 15m / refresh 30d rotativo com revogação por `jti` e por
/// usuário).
pub trait TokenService: Send + Sync {
    fn sign_access_token(&self, user_id: &str, role: UserRole) -> Result<String, PortError>;
    fn sign_refresh_token(&self, user_id: &str) -> Result<String, PortError>;
    fn verify_access_token(&self, token: &str) -> Result<AccessTokenClaims, TokenVerifyError>;
    fn verify_refresh_token(&self, token: &str) -> Result<RefreshTokenClaims, TokenVerifyError>;
    fn revoke_refresh_token(&self, jti: &str) -> Result<(), PortError>;
    /// Revoga todos os refresh tokens de um usuário e devolve quantos foram.
    /// Usado pelo reset de senha (admin e "esqueci a senha"): trocar a senha
    /// não expulsa ninguém se as sessões antigas continuarem válidas por 30 dias.
    /// Falha de persistência é erro de port — nunca revogação silenciosa.
    fn revoke_all_refresh_tokens_for_user(&self, user_id: &str) -> Result<usize, PortError>;
}

/// Hash determinístico de token opaco (recuperação de senha) —
/// `ITokenHasher` da referência.
pub trait TokenHasher: Send + Sync {
    fn hash(&self, token: &str) -> String;
}
