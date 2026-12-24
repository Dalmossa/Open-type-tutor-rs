//! Entidade User — port de `src/domain/entities/User.ts`.
//!
//! RNF08: `passwordHash` nunca aparece em DTO/JSON. Igualdade por id.

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::errors::ValidationError;
use crate::value_objects::{Email, SessionId};
use crate::wire::to_iso_string;

/// Papel do usuário (migration 1700000000015-AddUserRoleColumn).
/// Serializado em minúsculas no DTO ("user" | "admin"), como na referência.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UserRole {
    #[default]
    User,
    Admin,
}

impl UserRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Admin => "admin",
        }
    }
}

/// Parâmetros de criação — espelho de `UserProps`. `id`/`created_at`/`role`
/// opcionais (defaults: UUID novo, `now` injetado, `User`).
#[derive(Debug, Clone)]
pub struct UserProps {
    pub id: Option<SessionId>,
    pub name: String,
    pub email: Email,
    pub password_hash: String,
    pub created_at: Option<DateTime<Utc>>,
    pub role: Option<UserRole>,
}

/// DTO de resposta — espelho de `UserDTO` (RNF08: sem passwordHash).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDto {
    pub id: String,
    pub name: String,
    pub email: String,
    pub created_at: String,
    pub role: String,
}

/// Usuário autenticável. Imutável (métodos devolvem novas instâncias).
#[derive(Debug, Clone)]
pub struct User {
    id: SessionId,
    name: String,
    email: Email,
    password_hash: String,
    created_at: DateTime<Utc>,
    role: UserRole,
}

impl User {
    /// Cria um User validado. `now` injetado (ADR-029 item 1): na referência,
    /// `createdAt ?? new Date()`; produção passa `Utc::now()`, testes passam
    /// clock fixo.
    pub fn create(props: UserProps, now: DateTime<Utc>) -> Result<Self, ValidationError> {
        if props.name.trim().is_empty() {
            return Err(ValidationError::new("Nome é obrigatório"));
        }
        if props.password_hash.is_empty() {
            return Err(ValidationError::new("Password hash é obrigatório"));
        }
        // `email instanceof Email` na referência: em Rust o tipo `Email` já é
        // validado na criação (VO), então a checagem estrutural é do tipo.
        Ok(Self {
            id: props.id.unwrap_or_else(SessionId::generate),
            name: props.name.trim().to_string(),
            email: props.email,
            password_hash: props.password_hash,
            created_at: props.created_at.unwrap_or(now),
            role: props.role.unwrap_or_default(),
        })
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn email(&self) -> &Email {
        &self.email
    }

    /// RNF08: acesso interno (auth). Nunca vaza para DTO/JSON/log.
    pub fn password_hash(&self) -> &str {
        &self.password_hash
    }

    pub fn created_at(&self) -> DateTime<Utc> {
        self.created_at
    }

    pub fn role(&self) -> UserRole {
        self.role
    }

    pub fn equals(&self, other: &User) -> bool {
        self.id.equals(other.id())
    }

    pub fn to_dto(&self) -> UserDto {
        UserDto {
            id: self.id.value().to_string(),
            name: self.name.clone(),
            email: self.email.value().to_string(),
            created_at: to_iso_string(self.created_at),
            role: self.role.as_str().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn email() -> Email {
        Email::create("user@example.com").unwrap()
    }

    const HASH: &str = "$2b$12$hashedpassword";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    #[test]
    fn deve_criar_user_com_todos_os_campos_obrigatorios() {
        // PRD §6 - User entity
        let user = User::create(
            UserProps {
                id: None,
                name: "João Silva".to_string(),
                email: email(),
                password_hash: HASH.to_string(),
                created_at: None,
                role: None,
            },
            now(),
        )
        .unwrap();

        assert_eq!(user.name(), "João Silva");
        assert_eq!(user.email(), &email());
        assert_eq!(user.password_hash(), HASH);
        assert_eq!(user.created_at(), now());
    }

    #[test]
    fn deve_gerar_id_automaticamente_se_nao_fornecido() {
        let user = User::create(
            UserProps {
                id: None,
                name: "João Silva".to_string(),
                email: email(),
                password_hash: HASH.to_string(),
                created_at: None,
                role: None,
            },
            now(),
        )
        .unwrap();
        // UUID v4 válido (a regex já é testada no VO SessionId).
        assert!(SessionId::parse(user.id().value()).is_ok());
    }

    #[test]
    fn deve_usar_id_fornecido() {
        let custom_id = SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap();
        let user = User::create(
            UserProps {
                id: Some(custom_id.clone()),
                name: "João Silva".to_string(),
                email: email(),
                password_hash: HASH.to_string(),
                created_at: None,
                role: None,
            },
            now(),
        )
        .unwrap();
        assert!(user.id().equals(&custom_id));
    }

    #[test]
    fn rnf08_to_dto_nao_inclui_password_hash() {
        // RNF08 - passwordHash nunca exposto em DTO
        let user = User::create(
            UserProps {
                id: None,
                name: "João Silva".to_string(),
                email: email(),
                password_hash: HASH.to_string(),
                created_at: None,
                role: None,
            },
            now(),
        )
        .unwrap();

        let dto = user.to_dto();
        let json = serde_json::to_value(&dto).unwrap();
        assert!(json.get("passwordHash").is_none());
        assert!(json.get("password_hash").is_none());
        assert_eq!(json["id"], user.id().value());
        assert_eq!(json["name"], "João Silva");
        assert_eq!(json["email"], "user@example.com");
        assert_eq!(json["createdAt"], to_iso_string(now()));
        assert_eq!(json["role"], "user");
    }

    #[test]
    fn deve_lancar_erro_para_nome_vazio() {
        let err = User::create(
            UserProps {
                id: None,
                name: "".to_string(),
                email: email(),
                password_hash: HASH.to_string(),
                created_at: None,
                role: None,
            },
            now(),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "Nome é obrigatório");
    }

    #[test]
    fn deve_lancar_erro_para_nome_apenas_espacos() {
        let err = User::create(
            UserProps {
                id: None,
                name: "   ".to_string(),
                email: email(),
                password_hash: HASH.to_string(),
                created_at: None,
                role: None,
            },
            now(),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "Nome é obrigatório");
    }

    #[test]
    fn deve_lancar_erro_para_password_hash_vazio() {
        let err = User::create(
            UserProps {
                id: None,
                name: "João Silva".to_string(),
                email: email(),
                password_hash: "".to_string(),
                created_at: None,
                role: None,
            },
            now(),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "Password hash é obrigatório");
    }

    #[test]
    fn users_com_mesmo_id_devem_ser_iguais() {
        let id = SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap();
        let mk = |name: &str| {
            User::create(
                UserProps {
                    id: Some(id.clone()),
                    name: name.to_string(),
                    email: email(),
                    password_hash: HASH.to_string(),
                    created_at: None,
                    role: None,
                },
                now(),
            )
            .unwrap()
        };
        assert!(mk("João").equals(&mk("Maria")));
    }

    #[test]
    fn users_com_ids_diferentes_nao_devem_ser_iguais() {
        let mk = || {
            User::create(
                UserProps {
                    id: None,
                    name: "João".to_string(),
                    email: email(),
                    password_hash: HASH.to_string(),
                    created_at: None,
                    role: None,
                },
                now(),
            )
            .unwrap()
        };
        assert!(!mk().equals(&mk()));
    }

    #[test]
    fn role_padrao_e_user_e_admin_serializa_minusculo() {
        let user = User::create(
            UserProps {
                id: None,
                name: "Ana".to_string(),
                email: email(),
                password_hash: HASH.to_string(),
                created_at: None,
                role: Some(UserRole::Admin),
            },
            now(),
        )
        .unwrap();
        assert_eq!(user.to_dto().role, "admin");
        assert_eq!(UserRole::default(), UserRole::User);
    }
}
