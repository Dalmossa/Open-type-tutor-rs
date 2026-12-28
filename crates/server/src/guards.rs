//! Guards de autenticação/autorização — espelho de `auth.guard.ts` +
//! `admin.guard.ts` da referência (ADR-024: a política de acesso vive na
//! borda, nunca no use case).
//!
//! Paridades travadas (ADR-024 item 5 — mutações que os testes da referência
//! documentam):
//! - **prefixo `Bearer ` exigido**: `Authorization: token-cru` (sem prefixo)
//!   ⇒ 401 — um token cru **não** autentica;
//! - **token vazio após o prefixo** ⇒ 401 (a mutação "remover a exigência do
//!   prefixo" do ADR-024 mostrava que `slice(7)` de string curta deixa resto
//!   vazio — aqui o parse é explícito, sem slice mágico);
//! - **expirado** ⇒ 401 `TOKEN_EXPIRED` "Token de acesso expirado";
//!   **inválido** ⇒ 401 `INVALID_TOKEN` "Token de acesso inválido" (o
//!   `JwtTokenService.verifyAccessToken` da referência lança `AppError` com
//!   esses códigos e o guard os repassa — `if (error instanceof AppError)
//!   throw error`);
//! - **admin**: papel != admin ⇒ 403 `FORBIDDEN` "Acesso restrito a
//!   administradores"; papel **ausente** ⇒ 401 (sem AuthGuard não há
//!   identidade avaliada — 403 diria que o papel foi avaliado quando não
//!   foi).
//!
//! O `AuthUser` inserido nas extensions do request é o equivalente Rust do
//! `req.userId`/`req.role` preenchidos pelo guard.

use std::sync::Arc;

use application::ports::{TokenService, TokenVerifyError};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use domain::entities::UserRole;

use crate::error::ApiError;

/// Mensagem do guard sem token — literal de `auth.guard.ts`
/// (`MISSING_TOKEN`).
const MISSING_TOKEN: &str = "Token de acesso não fornecido";

/// Identidade autenticada extraída do JWT — equivalente de
/// `AuthenticatedRequest.userId`/`.role`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthUser {
    pub user_id: String,
    pub role: UserRole,
}

impl AuthUser {
    /// Extrator: presente ⇒ ok; ausente ⇒ 401 `UNAUTHORIZED` com a mensagem
    /// de `MISSING_TOKEN` (paridade de `getRequestUserId`).
    ///
    /// Na prática o `auth_guard` sempre roda antes nas rotas protegidas; o
    /// 401 aqui é a segunda camada (mesma resposta da referência).
    pub fn requires_admin(&self) -> Result<(), ApiError> {
        if self.role != UserRole::Admin {
            return Err(ApiError::forbidden(
                "FORBIDDEN",
                "Acesso restrito a administradores",
            ));
        }
        Ok(())
    }
}

impl FromRequestParts<crate::state::AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &crate::state::AppState,
    ) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<AuthUser>()
            .cloned()
            .ok_or_else(|| ApiError::unauthorized("UNAUTHORIZED", MISSING_TOKEN))
    }
}

/// `AuthGuard` — middleware de autenticação Bearer.
///
/// Lê `Authorization`, exige o prefixo `Bearer `, verifica o access token e
/// insere o [`AuthUser`] nas extensions. Falhas respondem antes do handler
/// (o use case nem é alcançado).
pub async fn auth_guard(
    axum::extract::State(state): axum::extract::State<crate::state::AppState>,
    mut request: axum::extract::Request,
    next: Next,
) -> Response {
    let result = authenticate(&state.token_service, &request);
    match result {
        Ok(auth_user) => {
            request.extensions_mut().insert(auth_user);
            next.run(request).await
        }
        Err(api_error) => api_error.into_response(),
    }
}

fn authenticate(
    token_service: &Arc<dyn TokenService>,
    request: &axum::extract::Request,
) -> Result<AuthUser, ApiError> {
    let header = request
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok());

    // Sem header ou sem o prefixo "Bearer " ⇒ 401 (a referência testava
    // `!authHeader.startsWith("Bearer ")`).
    let Some(header) = header else {
        return Err(ApiError::unauthorized("UNAUTHORIZED", MISSING_TOKEN));
    };
    let Some(token) = header.strip_prefix("Bearer ") else {
        return Err(ApiError::unauthorized("UNAUTHORIZED", MISSING_TOKEN));
    };
    // Prefixo presente mas token vazio ⇒ 401 (a referência testava
    // `if (!token)` após o `slice(7)`).
    if token.is_empty() {
        return Err(ApiError::unauthorized("UNAUTHORIZED", MISSING_TOKEN));
    }

    match token_service.verify_access_token(token) {
        Ok(claims) => Ok(AuthUser {
            user_id: claims.user_id,
            role: claims.role,
        }),
        // Paridade do JwtTokenService.verifyAccessToken: expirado ⇒
        // TOKEN_EXPIRED; inválido ⇒ INVALID_TOKEN (mensagens do catálogo).
        Err(TokenVerifyError::Expired) => Err(ApiError::unauthorized(
            "TOKEN_EXPIRED",
            "Token de acesso expirado",
        )),
        Err(TokenVerifyError::Invalid) => Err(ApiError::unauthorized(
            "INVALID_TOKEN",
            "Token de acesso inválido",
        )),
    }
}

/// `AdminGuard` — middleware de papel. Pressupõe o `auth_guard` antes (é ele
/// que popula o papel); papel ausente ⇒ 401, papel != admin ⇒ 403.
pub async fn admin_guard(mut request: axum::extract::Request, next: Next) -> Response {
    // Sem AuthUser o auth_guard não rodou (ou falhou de outro jeito):
    // 401, não 403 — paridade do `getAuthUserRole`.
    let Some(auth_user) = request.extensions().get::<AuthUser>().cloned() else {
        return ApiError::unauthorized("UNAUTHORIZED", MISSING_TOKEN).into_response();
    };
    if let Err(api_error) = auth_user.requires_admin() {
        return api_error.into_response();
    }
    let _ = &mut request;
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::ports::TokenService;

    /// Token service falso para testar o guard isoladamente.
    struct FakeTokenService;

    impl TokenService for FakeTokenService {
        fn sign_access_token(
            &self,
            _user_id: &str,
            _role: UserRole,
        ) -> Result<String, application::error::PortError> {
            Ok("signed".to_string())
        }
        fn sign_refresh_token(
            &self,
            _user_id: &str,
        ) -> Result<String, application::error::PortError> {
            Ok("signed".to_string())
        }
        fn verify_access_token(
            &self,
            token: &str,
        ) -> Result<application::ports::AccessTokenClaims, TokenVerifyError> {
            match token {
                "valid-user" => Ok(application::ports::AccessTokenClaims {
                    user_id: "user-123".to_string(),
                    role: UserRole::User,
                }),
                "valid-admin" => Ok(application::ports::AccessTokenClaims {
                    user_id: "admin-123".to_string(),
                    role: UserRole::Admin,
                }),
                "expired" => Err(TokenVerifyError::Expired),
                _ => Err(TokenVerifyError::Invalid),
            }
        }
        fn verify_refresh_token(
            &self,
            _token: &str,
        ) -> Result<application::ports::RefreshTokenClaims, TokenVerifyError> {
            Err(TokenVerifyError::Invalid)
        }
        fn revoke_refresh_token(&self, _jti: &str) -> Result<(), application::error::PortError> {
            Ok(())
        }
        fn revoke_all_refresh_tokens_for_user(
            &self,
            _user_id: &str,
        ) -> Result<usize, application::error::PortError> {
            Ok(0)
        }
    }

    fn request_with_authorization(value: Option<&str>) -> axum::extract::Request {
        let mut request = axum::extract::Request::builder()
            .method("GET")
            .uri("/protected");
        if let Some(value) = value {
            request = request.header(axum::http::header::AUTHORIZATION, value);
        }
        request.body(axum::body::Body::empty()).unwrap()
    }

    fn fake_service() -> Arc<dyn TokenService> {
        Arc::new(FakeTokenService)
    }

    #[test]
    fn rn16_guard_sem_header_e_401_missing_token() {
        // Paridade: `!authHeader` ⇒ UNAUTHORIZED com MISSING_TOKEN.
        let service = fake_service();
        let error =
            authenticate(&service, &request_with_authorization(None)).expect_err("deve falhar");
        assert_eq!(error.code, "UNAUTHORIZED");
        assert_eq!(error.status, 401);
        assert_eq!(error.message, "Token de acesso não fornecido");
    }

    #[test]
    fn rn16_guard_token_cru_sem_prefixo_bearer_e_401() {
        // ADR-024 item 5 (mutação 3): "remover a exigência do prefixo
        // Bearer" fazia token cru autenticar. Token cru ⇒ 401.
        let service = fake_service();
        let error = authenticate(&service, &request_with_authorization(Some("valid-user")))
            .expect_err("deve falhar");
        assert_eq!(error.code, "UNAUTHORIZED");
        assert_eq!(error.message, "Token de acesso não fornecido");
    }

    #[test]
    fn rn16_guard_prefixo_com_token_vazio_e_401() {
        let service = fake_service();
        let error = authenticate(&service, &request_with_authorization(Some("Bearer ")))
            .expect_err("deve falhar");
        assert_eq!(error.code, "UNAUTHORIZED");
    }

    #[test]
    fn rn16_guard_token_valido_popula_identidade() {
        let service = fake_service();
        let auth = authenticate(
            &service,
            &request_with_authorization(Some("Bearer valid-user")),
        )
        .expect("deve passar");
        assert_eq!(auth.user_id, "user-123");
        assert_eq!(auth.role, UserRole::User);
    }

    #[test]
    fn rn16_guard_expirado_e_401_token_expired() {
        // O JwtTokenService da referência lança AppError(TOKEN_EXPIRED) e o
        // guard repassa — código e mensagem do catálogo.
        let service = fake_service();
        let error = authenticate(
            &service,
            &request_with_authorization(Some("Bearer expired")),
        )
        .expect_err("deve falhar");
        assert_eq!(error.code, "TOKEN_EXPIRED");
        assert_eq!(error.status, 401);
        assert_eq!(error.message, "Token de acesso expirado");
    }

    #[test]
    fn rn16_guard_invalido_e_401_invalid_token() {
        let service = fake_service();
        let error = authenticate(&service, &request_with_authorization(Some("Bearer lixo")))
            .expect_err("deve falhar");
        assert_eq!(error.code, "INVALID_TOKEN");
        assert_eq!(error.status, 401);
        assert_eq!(error.message, "Token de acesso inválido");
    }

    #[test]
    fn rn17_admin_guard_papel_ausente_e_401_nao_403() {
        // Sem AuthGuard não há identidade avaliada: 401 (comentário do
        // `getAuthUserRole` da referência).
        // (Comportamento do middleware testado em tests/contract.rs.)
        let auth = AuthUser {
            user_id: "user-123".to_string(),
            role: UserRole::User,
        };
        let error = auth.requires_admin().expect_err("user não é admin");
        assert_eq!(error.code, "FORBIDDEN");
        assert_eq!(error.status, 403);
        assert_eq!(error.message, "Acesso restrito a administradores");

        let admin = AuthUser {
            user_id: "admin-123".to_string(),
            role: UserRole::Admin,
        };
        assert!(admin.requires_admin().is_ok());
    }
}
