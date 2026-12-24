//! Catálogo de códigos de erro — espelho literal de
//! `src/shared/errors/ERROR_CODES.ts` da referência (fonte única do
//! mapeamento HTTP; RNF02).
//!
//! O catálogo é a autoridade sobre `statusCode` e `message` padrão de cada
//! código. Duas regras da referência vivem aqui (ver `toAppError.ts`):
//!
//! 1. **`DomainError`** carrega o próprio `code` + mensagem pt-BR específica;
//!    o `statusCode` vem do catálogo — a mensagem **não** (é a do erro).
//! 2. **Erros com `.code` string** (ex.: `RefreshTokenExpiredError`) usam a
//!    mensagem **do catálogo** — o erro não traz mensagem própria.
//!
//! Código fora do catálogo ⇒ `INTERNAL` 500 "Erro interno do servidor".

/// Entrada do catálogo: status HTTP + mensagem padrão pt-BR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntry {
    pub status_code: u16,
    pub message: &'static str,
}

/// Catálogo completo (26 códigos — paridade byte a byte com a referência).
pub fn find_by_error_code(code: &str) -> Option<CatalogEntry> {
    let entry = match code {
        "NOT_FOUND" => CatalogEntry {
            status_code: 404,
            message: "Rota não encontrada",
        },
        "INTERNAL" => CatalogEntry {
            status_code: 500,
            message: "Erro interno do servidor",
        },
        "VALIDATION_ERROR" => CatalogEntry {
            status_code: 422,
            message: "Dados inválidos",
        },
        "UNAUTHORIZED" => CatalogEntry {
            status_code: 401,
            message: "Token de acesso não fornecido ou inválido",
        },
        "INVALID_TOKEN" => CatalogEntry {
            status_code: 401,
            message: "Token de acesso inválido",
        },
        "TOKEN_EXPIRED" => CatalogEntry {
            status_code: 401,
            message: "Token de acesso expirado",
        },
        "INVALID_REFRESH_TOKEN" => CatalogEntry {
            status_code: 401,
            message: "Refresh token inválido ou revogado",
        },
        "REFRESH_TOKEN_EXPIRED" => CatalogEntry {
            status_code: 401,
            message: "Refresh token expirado",
        },
        "INVALID_SESSION_TRANSITION" => CatalogEntry {
            status_code: 400,
            message: "Transição de estado inválida para a sessão",
        },
        "SESSION_NOT_OWNED" => CatalogEntry {
            status_code: 403,
            message: "Sessão não pertence ao usuário autenticado",
        },
        "PROFILE_NOT_OWNED" => CatalogEntry {
            status_code: 403,
            message: "Perfil não pertence ao usuário autenticado",
        },
        "USER_ALREADY_EXISTS" => CatalogEntry {
            status_code: 409,
            message: "Usuário com este email já existe",
        },
        "INVALID_CREDENTIALS" => CatalogEntry {
            status_code: 401,
            message: "Credenciais inválidas",
        },
        "LESSON_NOT_FOUND" => CatalogEntry {
            status_code: 404,
            message: "Lição não encontrada",
        },
        "USER_NOT_FOUND" => CatalogEntry {
            status_code: 404,
            message: "Usuário não encontrado",
        },
        "SESSION_NOT_FOUND" => CatalogEntry {
            status_code: 404,
            message: "Sessão não encontrada",
        },
        "SESSION_ALREADY_COMPLETED" => CatalogEntry {
            status_code: 409,
            message: "Sessão já completada",
        },
        "DISCOMFORT_SIGNALED" => CatalogEntry {
            status_code: 422,
            message: "Desconforto sinalizado: interrompa o treino imediatamente, faça uma pausa, alongue e hidrate-se antes de retomar",
        },
        "TOO_MANY_REQUESTS" => CatalogEntry {
            status_code: 429,
            message: "Muitas tentativas de login. Tente novamente mais tarde",
        },
        "BREAK_REQUIRED" => CatalogEntry {
            status_code: 409,
            message: "Hora de descansar: faça uma pausa de pelo menos 3 minutos (alongue os braços, beba água e mexa as pernas) antes de iniciar a próxima lição",
        },
        "MACRO_BREAK_REQUIRED" => CatalogEntry {
            status_code: 409,
            message: "Hora de uma pausa mais longa: você concluiu muitas lições seguidas. Faça uma pausa de 3 horas antes de continuar",
        },
        // Recuperação de senha — distintos de INVALID_TOKEN/TOKEN_EXPIRED
        // (par de access/refresh); aqui o token é de uso único.
        "TOKEN_INVALID" => CatalogEntry {
            status_code: 401,
            message: "Token de recuperação inválido",
        },
        "TOKEN_ALREADY_USED" => CatalogEntry {
            status_code: 409,
            message: "Token de recuperação já utilizado",
        },
        "FORBIDDEN" => CatalogEntry {
            status_code: 403,
            message: "Acesso negado",
        },
        "CONFLICT" => CatalogEntry {
            status_code: 409,
            message: "Conflito de estado",
        },
        "HTTP_ERROR" => CatalogEntry {
            status_code: 500,
            message: "Erro HTTP inesperado",
        },
        "PASSWORD_TOO_SHORT" => CatalogEntry {
            status_code: 422,
            message: "Senha deve ter pelo menos 8 caracteres",
        },
        _ => return None,
    };
    Some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rnf02_catalogo_cobre_todos_os_codigos_da_referencia() {
        // Os 26 códigos de `ERROR_CODES.ts` — se a referência ganhar um,
        // este teste falha e o port ganha o código junto.
        const CODES: &[&str] = &[
            "NOT_FOUND",
            "INTERNAL",
            "VALIDATION_ERROR",
            "UNAUTHORIZED",
            "INVALID_TOKEN",
            "TOKEN_EXPIRED",
            "INVALID_REFRESH_TOKEN",
            "REFRESH_TOKEN_EXPIRED",
            "INVALID_SESSION_TRANSITION",
            "SESSION_NOT_OWNED",
            "PROFILE_NOT_OWNED",
            "USER_ALREADY_EXISTS",
            "INVALID_CREDENTIALS",
            "LESSON_NOT_FOUND",
            "USER_NOT_FOUND",
            "SESSION_NOT_FOUND",
            "SESSION_ALREADY_COMPLETED",
            "DISCOMFORT_SIGNALED",
            "TOO_MANY_REQUESTS",
            "BREAK_REQUIRED",
            "MACRO_BREAK_REQUIRED",
            "TOKEN_INVALID",
            "TOKEN_ALREADY_USED",
            "FORBIDDEN",
            "CONFLICT",
            "HTTP_ERROR",
            "PASSWORD_TOO_SHORT",
        ];
        for code in CODES {
            assert!(
                find_by_error_code(code).is_some(),
                "código ausente do catálogo: {code}"
            );
        }
        assert_eq!(CODES.len(), 27, "contagem paridade com ERROR_CODES.ts");
    }

    #[test]
    fn rnf02_status_codes_paridade() {
        assert_eq!(find_by_error_code("NOT_FOUND").unwrap().status_code, 404);
        assert_eq!(find_by_error_code("INTERNAL").unwrap().status_code, 500);
        assert_eq!(
            find_by_error_code("VALIDATION_ERROR").unwrap().status_code,
            422
        );
        assert_eq!(find_by_error_code("UNAUTHORIZED").unwrap().status_code, 401);
        assert_eq!(
            find_by_error_code("INVALID_TOKEN").unwrap().status_code,
            401
        );
        assert_eq!(
            find_by_error_code("TOKEN_EXPIRED").unwrap().status_code,
            401
        );
        assert_eq!(
            find_by_error_code("INVALID_REFRESH_TOKEN")
                .unwrap()
                .status_code,
            401
        );
        assert_eq!(
            find_by_error_code("REFRESH_TOKEN_EXPIRED")
                .unwrap()
                .status_code,
            401
        );
        assert_eq!(
            find_by_error_code("INVALID_SESSION_TRANSITION")
                .unwrap()
                .status_code,
            400
        );
        assert_eq!(
            find_by_error_code("SESSION_NOT_OWNED").unwrap().status_code,
            403
        );
        assert_eq!(
            find_by_error_code("PROFILE_NOT_OWNED").unwrap().status_code,
            403
        );
        assert_eq!(
            find_by_error_code("USER_ALREADY_EXISTS")
                .unwrap()
                .status_code,
            409
        );
        assert_eq!(
            find_by_error_code("INVALID_CREDENTIALS")
                .unwrap()
                .status_code,
            401
        );
        assert_eq!(
            find_by_error_code("LESSON_NOT_FOUND").unwrap().status_code,
            404
        );
        assert_eq!(
            find_by_error_code("USER_NOT_FOUND").unwrap().status_code,
            404
        );
        assert_eq!(
            find_by_error_code("SESSION_NOT_FOUND").unwrap().status_code,
            404
        );
        assert_eq!(
            find_by_error_code("SESSION_ALREADY_COMPLETED")
                .unwrap()
                .status_code,
            409
        );
        assert_eq!(
            find_by_error_code("DISCOMFORT_SIGNALED")
                .unwrap()
                .status_code,
            422
        );
        assert_eq!(
            find_by_error_code("TOO_MANY_REQUESTS").unwrap().status_code,
            429
        );
        assert_eq!(
            find_by_error_code("BREAK_REQUIRED").unwrap().status_code,
            409
        );
        assert_eq!(
            find_by_error_code("MACRO_BREAK_REQUIRED")
                .unwrap()
                .status_code,
            409
        );
        assert_eq!(
            find_by_error_code("TOKEN_INVALID").unwrap().status_code,
            401
        );
        assert_eq!(
            find_by_error_code("TOKEN_ALREADY_USED")
                .unwrap()
                .status_code,
            409
        );
        assert_eq!(find_by_error_code("FORBIDDEN").unwrap().status_code, 403);
        assert_eq!(find_by_error_code("CONFLICT").unwrap().status_code, 409);
        assert_eq!(find_by_error_code("HTTP_ERROR").unwrap().status_code, 500);
        assert_eq!(
            find_by_error_code("PASSWORD_TOO_SHORT")
                .unwrap()
                .status_code,
            422
        );
    }

    #[test]
    fn rnf02_mensagens_pt_br_paridade() {
        // Mensagens literais do catálogo (ADR-011) — as duas mais longas
        // colam no caractere (testes da referência as comparam exatas).
        assert_eq!(
            find_by_error_code("TOO_MANY_REQUESTS").unwrap().message,
            "Muitas tentativas de login. Tente novamente mais tarde"
        );
        assert_eq!(
            find_by_error_code("DISCOMFORT_SIGNALED").unwrap().message,
            "Desconforto sinalizado: interrompa o treino imediatamente, faça uma pausa, alongue e hidrate-se antes de retomar"
        );
        assert_eq!(
            find_by_error_code("BREAK_REQUIRED").unwrap().message,
            "Hora de descansar: faça uma pausa de pelo menos 3 minutos (alongue os braços, beba água e mexa as pernas) antes de iniciar a próxima lição"
        );
        assert_eq!(
            find_by_error_code("MACRO_BREAK_REQUIRED").unwrap().message,
            "Hora de uma pausa mais longa: você concluiu muitas lições seguidas. Faça uma pausa de 3 horas antes de continuar"
        );
        assert_eq!(
            find_by_error_code("UNAUTHORIZED").unwrap().message,
            "Token de acesso não fornecido ou inválido"
        );
    }

    #[test]
    fn rnf02_codigo_fora_do_catalogo_nao_existe() {
        // toAppError: código desconhecido ⇒ INTERNAL (testado em error.rs).
        assert!(find_by_error_code("CODIGO_INVENTADO").is_none());
    }
}
