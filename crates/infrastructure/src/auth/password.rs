//! Hasher e validator de senha — ports de `BcryptPasswordHasher.ts` +
//! `AuthPasswordValidator.ts`/`passwordValidator.ts` da referência.
//!
//! Custo bcrypt: **12 rounds** (`authParams.BCRYPT_SALT_ROUNDS`). O crate
//! `bcrypt` gera hashes `$2b$` e verifica `$2a$`/`$2b$`/`$2y$` — hashes
//! existentes da referência continuam válidos (ADR-028) e vice-versa.
//! passwords > 72 bytes são truncados pelos dois (paridade do bcrypt
//! tradicional).

use application::error::PortError;
use application::ports::{PasswordHasher, PasswordValidation, PasswordValidator};

/// Rounds do bcrypt — `authParams.BCRYPT_SALT_ROUNDS` da referência.
pub const BCRYPT_SALT_ROUNDS: u32 = 12;

/// Comprimento mínimo de senha — `authParams.MIN_PASSWORD_LENGTH`.
pub const MIN_PASSWORD_LENGTH: usize = 8;

pub struct BcryptPasswordHasher;

impl PasswordHasher for BcryptPasswordHasher {
    fn hash(&self, password: &str) -> Result<String, PortError> {
        bcrypt::hash(password, BCRYPT_SALT_ROUNDS)
            .map_err(|e| PortError::new(format!("bcrypt: falha ao gerar hash ({e})")))
    }

    fn compare(&self, password: &str, hash: &str) -> Result<bool, PortError> {
        bcrypt::verify(password, hash)
            .map_err(|e| PortError::new(format!("bcrypt: falha ao verificar ({e})")))
    }
}

pub struct AuthPasswordValidator;

impl PasswordValidator for AuthPasswordValidator {
    fn validate(&self, password: &str) -> PasswordValidation {
        // Paridade do `password.length` do JS: unidades de código UTF-16
        // (4 emojis = 8 unidades; em code points seriam 4).
        if password.is_empty() || password.encode_utf16().count() < MIN_PASSWORD_LENGTH {
            return PasswordValidation::invalid("Senha deve ter pelo menos 8 caracteres");
        }
        PasswordValidation::ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rn01_hash_e_compare_round_trip() {
        let hasher = BcryptPasswordHasher;
        let hash = hasher.hash("senha1234").unwrap();
        assert!(hasher.compare("senha1234", &hash).unwrap());
        assert!(!hasher.compare("senhaerrada", &hash).unwrap());
    }

    #[test]
    fn rn01_hash_usa_custo_12_e_formato_bcrypt() {
        // Paridade com o formato da referência (`/^\$2[ab]\$/` nos testes do
        // RegisterUser.test.ts) e com o custo de `authParams`.
        let hash = BcryptPasswordHasher.hash("senha1234").unwrap();
        assert!(
            hash.starts_with("$2"),
            "formato bcrypt esperado, veio: {hash:?}"
        );
        let cost_field: &str = hash.split('$').nth(2).expect("campo de custo");
        assert_eq!(cost_field, "12", "custo 12 esperado no hash: {hash:?}");
    }

    #[test]
    fn rn01_verifica_hash_gerado_pelo_bcryptjs_da_referencia() {
        // ADR-028 — compatibilidade de credenciais no cutover: hash de
        // "senha1234" (senha de fixture dos testes da referência, não credencial
        // real) gerado pelo `bcrypt` npm da referência com custo 12. O crate
        // `bcrypt` do Rust deve verificar hashes `$2b$` do bcryptjs.
        let reference_hash = "$2b$12$d/yur.6NaQkc1iMSVEuLNeOLlm77u2DmVP9abNW4Z7nnV8iDA7lmK";
        let hasher = BcryptPasswordHasher;
        assert!(hasher.compare("senha1234", reference_hash).unwrap());
        assert!(!hasher.compare("senhaerrada", reference_hash).unwrap());
    }

    #[test]
    fn rn01_validator_rejeita_senha_curta_com_a_mensagem_do_catalogo() {
        let validator = AuthPasswordValidator;
        let result = validator.validate("1234567"); // 7 chars
        assert!(!result.valid);
        assert_eq!(
            result.error.as_deref(),
            Some("Senha deve ter pelo menos 8 caracteres")
        );
    }

    #[test]
    fn rn01_validator_aceita_oito_chars() {
        let validator = AuthPasswordValidator;
        assert!(validator.validate("senha1234").valid);
        assert!(validator.validate("12345678").valid);
    }

    #[test]
    fn rn01_validator_rejeita_vazia() {
        let validator = AuthPasswordValidator;
        assert!(!validator.validate("").valid);
    }

    #[test]
    fn rn01_validator_conta_utf16_paridade_do_js() {
        // `password.length` do JS conta unidades UTF-16: 4 emojis (2 unidades
        // cada) = 8 → válida; 3 emojis = 6 → inválida. Em code points o
        // critério divergiria — paridade exige UTF-16.
        let validator = AuthPasswordValidator;
        assert!(validator.validate("😀😀😀😀").valid);
        assert!(!validator.validate("😀😀😀").valid);
    }
}
