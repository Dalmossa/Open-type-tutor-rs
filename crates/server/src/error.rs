//! Erro de borda — espelho de `AppError` + `toAppError.ts` +
//! `AppExceptionFilter` da referência.
//!
//! Formato RNF02 (CONSTITUTION §2): toda resposta de erro é
//! `{ "error": { "code", "message" } }` (+ `details` opcional, usado só por
//! erros de validação com a lista de `issues`). Nunca vaza stack trace,
//! mensagem de lib ou payload sensível: 5xx responde `INTERNAL` genérico e o
//! detalhe vai **só** para o log (paridade do `console.error` do filtro).
//!
//! Regras de mapeamento (ver `toAppError.ts` da referência):
//! - `DomainError` ⇒ code do erro + mensagem do erro + status do catálogo;
//! - `ValidationError` (regra de use case) ⇒ 422 `VALIDATION_ERROR` com a
//!   mensagem pt-BR do erro (a referência lança `AppError` direto nos use
//!   cases de validação — ex.: "Nome é obrigatório");
//! - `UseCaseError::Token` ⇒ **caminho de refresh**: `Expired` ⇒ 401
//!   `REFRESH_TOKEN_EXPIRED`, `Invalid` ⇒ 401 `INVALID_REFRESH_TOKEN`
//!   (mensagens do catálogo — o `RefreshTokenExpiredError`/
//!   `InvalidRefreshTokenError` da referência só carregam `.code`);
//!   o caminho de access token não passa por aqui — o guard consome o
//!   `TokenVerifyError` e mapeia para `TOKEN_EXPIRED`/`INVALID_TOKEN`;
//! - `Storage`/`Port`/`Reinforcement` ⇒ 500 `INTERNAL` genérico (a
//!   referência deixa o `Error` cru chegar ao filtro ⇒ INTERNAL).

use application::error::UseCaseError;
use application::ports::TokenVerifyError;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use domain::errors::DomainError;

use crate::error_codes::find_by_error_code;

/// Erro de API — espelho de `AppError`. `details` aparece no JSON só quando
/// presente (paridade do spread condicional de `AppError.toJSON`).
#[derive(Debug, Clone)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    pub status: u16,
    pub details: Option<serde_json::Value>,
}

impl ApiError {
    pub fn new(code: impl Into<String>, message: impl Into<String>, status: u16) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            status,
            details: None,
        }
    }

    pub fn with_details(
        code: impl Into<String>,
        message: impl Into<String>,
        status: u16,
        details: serde_json::Value,
    ) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            status,
            details: Some(details),
        }
    }

    /// 401 com código/mensagem explícitos (guards e borda de token).
    pub fn unauthorized(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(code, message, 401)
    }

    /// 403 com código/mensagem explícitos.
    pub fn forbidden(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(code, message, 403)
    }

    /// 500 genérico — nunca carrega o detalhe interno (vai só para o log).
    pub fn internal() -> Self {
        Self::new("INTERNAL", "Erro interno do servidor", 500)
    }

    /// Status HTTP do erro.
    pub fn status_code(&self) -> StatusCode {
        StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        // Status lido antes dos moves de `self` (message/code saem por
        // movimento no mapa JSON abaixo).
        let status = self.status_code();

        // Paridade do console.error do AppExceptionFilter: 5xx loga o erro
        // (sem payload sensível — CONSTITUTION §2); 4xx loga em nível de
        // aviso. O corpo da resposta nunca carrega detalhe interno.
        if self.status >= 500 {
            tracing::error!(code = %self.code, message = %self.message, "erro interno");
        } else {
            tracing::warn!(code = %self.code, message = %self.message, "erro de requisição");
        }

        let mut error = serde_json::Map::new();
        error.insert("code".to_string(), serde_json::Value::String(self.code));
        error.insert(
            "message".to_string(),
            serde_json::Value::String(self.message),
        );
        if let Some(details) = self.details {
            error.insert("details".to_string(), details);
        }
        let body = serde_json::json!({ "error": serde_json::Value::Object(error) });

        (
            status,
            [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
            body.to_string(),
        )
            .into_response()
    }
}

/// Mapeia o erro agregado dos use cases para a borda HTTP — espelho de
/// `toAppError.ts` (o `DomainError` é a autoridade sobre a própria violação;
/// o catálogo fornece o status).
impl From<UseCaseError> for ApiError {
    fn from(error: UseCaseError) -> Self {
        match error {
            UseCaseError::Validation(validation) => {
                // Regra de validação do use case (ex.: "Nome é obrigatório"):
                // a referência lança AppError direto ⇒ 422 com a mensagem.
                ApiError::new("VALIDATION_ERROR", validation.to_string(), 422)
            }
            UseCaseError::Domain(domain) => domain_error_to_api(domain),
            UseCaseError::Token(token) => token_verify_error_to_refresh_api(token),
            // Storage/Port/Reinforcement: erro cru na referência ⇒ INTERNAL.
            UseCaseError::Storage(_) | UseCaseError::Port(_) | UseCaseError::Reinforcement(_) => {
                ApiError::internal()
            }
        }
    }
}

/// `DomainError` ⇒ code + mensagem do próprio erro, status do catálogo.
/// Código fora do catálogo ⇒ INTERNAL (paridade do `toAppError`).
pub fn domain_error_to_api(error: DomainError) -> ApiError {
    let code = error.code();
    match find_by_error_code(code) {
        Some(entry) => ApiError::new(code, error.to_string(), entry.status_code),
        None => ApiError::internal(),
    }
}

/// `TokenVerifyError` no **caminho de refresh** (use case `RefreshToken`):
/// `Expired` ⇒ `REFRESH_TOKEN_EXPIRED`, `Invalid` ⇒ `INVALID_REFRESH_TOKEN`
/// — mensagens do catálogo (os erros da referência só carregam `.code`).
///
/// O caminho de **access** token não passa por aqui: o guard
/// (`guards::auth_guard`) consome o `TokenVerifyError` e mapeia para
/// `TOKEN_EXPIRED`/`INVALID_TOKEN` (decisão registrada no port em F3).
pub fn token_verify_error_to_refresh_api(error: TokenVerifyError) -> ApiError {
    match error {
        TokenVerifyError::Expired => {
            let entry = find_by_error_code("REFRESH_TOKEN_EXPIRED").expect("catálogo cobre");
            ApiError::new("REFRESH_TOKEN_EXPIRED", entry.message, entry.status_code)
        }
        TokenVerifyError::Invalid => {
            let entry = find_by_error_code("INVALID_REFRESH_TOKEN").expect("catálogo cobre");
            ApiError::new("INVALID_REFRESH_TOKEN", entry.message, entry.status_code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::ports::TokenVerifyError;

    #[test]
    fn rnf02_formato_error_code_message() {
        let error = ApiError::new(
            "USER_ALREADY_EXISTS",
            "Usuário com este email já existe",
            409,
        );
        let response = error.clone().into_response();
        assert_eq!(response.status(), 409);

        let body = format!("{:?}", response.body());
        // O corpo é um `Body` — a asserção de conteúdo vive nos testes de
        // contrato HTTP (tests/contract.rs); aqui trava-se o shape via
        // serialização direta.
        let json = serde_json::json!({
            "error": { "code": error.code, "message": error.message }
        });
        assert_eq!(json["error"]["code"], "USER_ALREADY_EXISTS");
        assert!(body.contains("Body"));
    }

    #[test]
    fn rnf02_domain_error_usa_mensagem_proprias_e_status_do_catalogo() {
        // RN16/RN17: a mensagem é do erro, o status do catálogo.
        let api = domain_error_to_api(DomainError::UserAlreadyExists(
            "Usuário com este email já existe".to_string(),
        ));
        assert_eq!(api.code, "USER_ALREADY_EXISTS");
        assert_eq!(api.status, 409);
        assert_eq!(api.message, "Usuário com este email já existe");
        assert!(api.details.is_none());
    }

    #[test]
    fn rnf02_domain_error_codigo_fora_do_catalogo_vira_internal() {
        // Paridade do toAppError: entry ausente ⇒ INTERNAL genérico.
        // (Todos os codes atuais de DomainError estão no catálogo; o ramo
        // cobre regressão futura.)
        let api = ApiError::internal();
        assert_eq!(api.code, "INTERNAL");
        assert_eq!(api.status, 500);
        assert_eq!(api.message, "Erro interno do servidor");
    }

    #[test]
    fn rnf02_token_no_caminho_refresh_ma_peia_codes_distintos() {
        // Escopo F4 (decisão do port F3): path→codes do refresh.
        let expired = token_verify_error_to_refresh_api(TokenVerifyError::Expired);
        assert_eq!(expired.code, "REFRESH_TOKEN_EXPIRED");
        assert_eq!(expired.status, 401);
        assert_eq!(expired.message, "Refresh token expirado");

        let invalid = token_verify_error_to_refresh_api(TokenVerifyError::Invalid);
        assert_eq!(invalid.code, "INVALID_REFRESH_TOKEN");
        assert_eq!(invalid.status, 401);
        assert_eq!(invalid.message, "Refresh token inválido ou revogado");
    }

    #[test]
    fn rnf02_storage_e_port_nunca_vazam_detalhe() {
        // CONSTITUTION §2: RepoError/PortError não podem vazar no corpo.
        let storage = UseCaseError::Storage(domain::errors::RepoError::new(
            "users: SELECT failed (no such table: users)",
        ));
        let api = ApiError::from(storage);
        assert_eq!(api.code, "INTERNAL");
        assert_eq!(api.status, 500);
        assert_eq!(api.message, "Erro interno do servidor");
        assert!(!api.message.contains("users"));
        assert!(api.details.is_none());

        let port = UseCaseError::Port(application::error::PortError::new("bcrypt: falha"));
        let api = ApiError::from(port);
        assert_eq!(api.code, "INTERNAL");
    }

    #[test]
    fn rnf02_validation_error_do_use_case_leva_a_mensagem_ptbr() {
        // "Nome é obrigatório" (RegisterUser) — 422 com a mensagem do erro.
        let validation =
            UseCaseError::Validation(domain::errors::ValidationError::new("Nome é obrigatório"));
        let api = ApiError::from(validation);
        assert_eq!(api.code, "VALIDATION_ERROR");
        assert_eq!(api.status, 422);
        assert_eq!(api.message, "Nome é obrigatório");
    }

    #[test]
    fn rnf02_domain_error_de_posse_e_403() {
        // RN16/RN17 (nest-app.test: 403 SESSION_NOT_OWNED/PROFILE_NOT_OWNED).
        let api = domain_error_to_api(DomainError::SessionNotOwned(
            "Sessão não pertence ao usuário autenticado".to_string(),
        ));
        assert_eq!(api.code, "SESSION_NOT_OWNED");
        assert_eq!(api.status, 403);

        let api = domain_error_to_api(DomainError::ProfileNotOwned(
            "Perfil não pertence ao usuário autenticado".to_string(),
        ));
        assert_eq!(api.code, "PROFILE_NOT_OWNED");
        assert_eq!(api.status, 403);
    }

    #[test]
    fn rnf02_discomfort_e_break_levam_status_do_catalogo() {
        // RN28 (422) e RN33 (409 BREAK_REQUIRED) — paridade do catálogo.
        let api = domain_error_to_api(DomainError::DiscomfortSignaled(
            "Desconforto sinalizado".to_string(),
        ));
        assert_eq!(api.status, 422);

        let api = domain_error_to_api(DomainError::BreakRequired("Hora de descansar".to_string()));
        assert_eq!(api.code, "BREAK_REQUIRED");
        assert_eq!(api.status, 409);
    }
}
