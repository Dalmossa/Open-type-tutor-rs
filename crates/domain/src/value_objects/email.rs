//! Value Object Email — port de `src/domain/value-objects/Email.ts`.
//!
//! Normaliza (trim + lowercase) e valida contra a mesma expressão regular da
//! referência (`/^[^\s@]+@[^\s@]+\.[^\s@]+$/`), preservando a semântica exata
//! (ADR-029: `regex` crate em vez de reimplementação manual).

use regex::Regex;

use crate::errors::ValidationError;

/// Mesma expressão da referência. Construída uma vez (lazy) — o custo de
/// compilação do regex não pode entrar no caminho quente (RNF06).
fn email_regex() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[^\s@]+@[^\s@]+\.[^\s@]+$").expect("regex de email é válida por construção")
    })
}

/// Email normalizado (trim + lowercase), validado na criação.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Email {
    value: String,
}

impl Email {
    /// Cria um Email validado. Equivalente a `Email.create(value)` da referência.
    pub fn create(value: &str) -> Result<Self, ValidationError> {
        let normalized = value.trim().to_lowercase();
        if !email_regex().is_match(&normalized) {
            return Err(ValidationError::new("Email inválido"));
        }
        Ok(Self { value: normalized })
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn equals(&self, other: &Email) -> bool {
        self.value == other.value
    }
}

impl std::fmt::Display for Email {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.value)
    }
}

/// `JSON.stringify(email)` da referência serializa como a string crua.
impl serde::Serialize for Email {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deve_criar_email_valido() {
        // PRD §6 - Value Object Email
        let email = Email::create("user@example.com").unwrap();
        assert_eq!(email.value(), "user@example.com");
    }

    #[test]
    fn deve_normalizar_para_lowercase() {
        let email = Email::create("USER@EXAMPLE.COM").unwrap();
        assert_eq!(email.value(), "user@example.com");
    }

    #[test]
    fn deve_remover_espacos_em_branco() {
        let email = Email::create("  user@example.com  ").unwrap();
        assert_eq!(email.value(), "user@example.com");
    }

    #[test]
    fn emails_iguais_case_insensitive_devem_ser_iguais() {
        let email1 = Email::create("user@example.com").unwrap();
        let email2 = Email::create("USER@EXAMPLE.COM").unwrap();
        assert!(email1.equals(&email2));
    }

    #[test]
    fn emails_diferentes_nao_devem_ser_iguais() {
        let email1 = Email::create("user1@example.com").unwrap();
        let email2 = Email::create("user2@example.com").unwrap();
        assert!(!email1.equals(&email2));
    }

    #[test]
    fn deve_rejeitar_email_sem_arroba() {
        assert_eq!(
            Email::create("userexample.com").unwrap_err().to_string(),
            "Email inválido"
        );
    }

    #[test]
    fn deve_rejeitar_email_sem_dominio() {
        assert!(Email::create("user@").is_err());
    }

    #[test]
    fn deve_rejeitar_email_sem_parte_local() {
        assert!(Email::create("@example.com").is_err());
    }

    #[test]
    fn deve_rejeitar_string_vazia() {
        assert!(Email::create("").is_err());
    }

    #[test]
    fn display_e_serializacao_usam_o_valor_normalizado() {
        // toString/JSON.stringify da referência: string crua normalizada.
        let email = Email::create("USER@EXAMPLE.COM").unwrap();
        assert_eq!(email.to_string(), "user@example.com");
        let json = serde_json::to_string(&email).unwrap();
        assert_eq!(json, "\"user@example.com\"");
    }
}
