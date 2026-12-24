//! Value Object SessionId — port de `src/domain/value-objects/SessionId.ts`.
//!
//! UUID v4 em minúsculas. Usado como identidade de usuário, sessão, lição e
//! progresso na referência (o mesmo VO). Geração via crate `uuid` (feature v4 —
//! equivalente a `crypto.randomUUID`); validação com a mesma expressão regular
//! da referência (ADR-029).

use regex::Regex;

use crate::errors::ValidationError;

/// Mesma expressão da referência (`/…/i` — case-insensitive; o valor é
/// armazenado em minúsculas).
fn uuid_regex() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")
            .expect("regex de UUID é válida por construção")
    })
}

/// Identificador UUID v4 (minúsculas), imutável.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId {
    value: String,
}

impl SessionId {
    /// Gera um novo SessionId — `SessionId.create()` sem argumento na referência.
    pub fn generate() -> Self {
        Self {
            value: uuid::Uuid::new_v4().to_string(), // minúsculas por padrão
        }
    }

    /// Cria a partir de um UUID válido — `SessionId.create(value)`.
    /// Invalida: regex da referência (versão 4 + variant [89ab]); entrada
    /// maiúscula é aceita e armazenada em minúsculas.
    pub fn parse(value: &str) -> Result<Self, ValidationError> {
        if value.is_empty() || !uuid_regex().is_match(value) {
            return Err(ValidationError::new("SessionId inválido"));
        }
        Ok(Self {
            value: value.to_lowercase(),
        })
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn equals(&self, other: &SessionId) -> bool {
        self.value == other.value
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.value)
    }
}

impl serde::Serialize for SessionId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID_VALIDO: &str = "550e8400-e29b-41d4-a716-446655440000";

    #[test]
    fn deve_criar_session_id_valido_a_partir_de_uuid() {
        // PRD §6–§9 - Value Object SessionId
        let session_id = SessionId::parse(UUID_VALIDO).unwrap();
        assert_eq!(session_id.value(), UUID_VALIDO);
    }

    #[test]
    fn deve_gerar_novo_session_id_quando_nao_fornecido() {
        let session_id = SessionId::generate();
        assert!(uuid_regex().is_match(session_id.value()));
    }

    #[test]
    fn deve_gerar_uuids_unicos() {
        let id1 = SessionId::generate();
        let id2 = SessionId::generate();
        assert!(!id1.equals(&id2));
    }

    #[test]
    fn session_ids_iguais_devem_ser_iguais() {
        let id1 = SessionId::parse(UUID_VALIDO).unwrap();
        let id2 = SessionId::parse(UUID_VALIDO).unwrap();
        assert!(id1.equals(&id2));
    }

    #[test]
    fn session_ids_diferentes_nao_devem_ser_iguais() {
        let id1 = SessionId::parse(UUID_VALIDO).unwrap();
        let id2 = SessionId::parse("550e8400-e29b-41d4-a716-446655440001").unwrap();
        assert!(!id1.equals(&id2));
    }

    #[test]
    fn deve_rejeitar_uuid_invalido() {
        assert_eq!(
            SessionId::parse("invalid-uuid").unwrap_err().to_string(),
            "SessionId inválido"
        );
    }

    #[test]
    fn deve_rejeitar_string_vazia() {
        assert!(SessionId::parse("").is_err());
    }

    #[test]
    fn deve_aceitar_uuid_com_letras_maiusculas() {
        // O valor armazenado é normalizado para minúsculas.
        let uuid = "550E8400-E29B-41D4-A716-446655440000";
        let session_id = SessionId::parse(uuid).unwrap();
        assert_eq!(session_id.value(), uuid.to_lowercase());
    }

    #[test]
    fn deve_rejeitar_uuid_de_outro_version_nao_4() {
        // A regex da referência exige o nibble de versão `4` e variant [89ab].
        assert!(SessionId::parse("550e8400-e29b-11d4-a716-446655440000").is_err());
        assert!(SessionId::parse("550e8400-e29b-41d4-c716-446655440000").is_err());
    }

    #[test]
    fn display_e_serializacao_usam_o_valor() {
        let session_id = SessionId::parse(UUID_VALIDO).unwrap();
        assert_eq!(session_id.to_string(), UUID_VALIDO);
        let json = serde_json::to_string(&session_id).unwrap();
        assert_eq!(json, format!("\"{UUID_VALIDO}\""));
    }
}
