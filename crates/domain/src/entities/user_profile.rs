//! Entidade UserProfile — port de `src/domain/entities/UserProfile.ts`.
//!
//! PRD §7: layout ativo, nível atual e fuso horário (RN37, default
//! America/Sao_Paulo). Imutável — mutadores devolvem novas instâncias.

use serde::Serialize;

use crate::errors::ValidationError;
use crate::value_objects::{DEFAULT_TIMEZONE, Layout, SessionId, Timezone};

/// Parâmetros de criação — espelho de `UserProfileProps`.
#[derive(Debug, Clone)]
pub struct UserProfileProps {
    pub user_id: SessionId,
    pub active_layout: Option<Layout>,
    pub current_level: Option<i64>,
    /// Nome IANA (RN37); default `America/Sao_Paulo`.
    pub timezone: Option<String>,
}

/// DTO de resposta — espelho de `UserProfileDTO`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserProfileDto {
    pub user_id: String,
    pub active_layout: String,
    pub current_level: i64,
    pub timezone: String,
}

/// Perfil do usuário. Imutável.
#[derive(Debug, Clone)]
pub struct UserProfile {
    user_id: SessionId,
    active_layout: Layout,
    current_level: i64,
    timezone: String,
}

impl UserProfile {
    /// Cria um UserProfile validado (defaults: layout ABNT2, nível 1, fuso
    /// America/Sao_Paulo — RN37).
    pub fn create(props: UserProfileProps) -> Result<Self, ValidationError> {
        // `userId instanceof SessionId` / `activeLayout instanceof Layout`:
        // em Rust, os tipos já são validados na criação (VOs).
        if let Some(tz) = &props.timezone {
            // Valida o nome IANA (a referência chama Timezone.create e descarta
            // o objeto — o campo persiste como string).
            Timezone::create(tz)?;
        }

        let current_level = props.current_level.unwrap_or(1);
        if current_level < 1 {
            return Err(ValidationError::new("Nível deve ser maior ou igual a 1"));
        }

        Ok(Self {
            user_id: props.user_id,
            active_layout: props.active_layout.unwrap_or(Layout::Abnt2),
            current_level,
            timezone: props
                .timezone
                .unwrap_or_else(|| DEFAULT_TIMEZONE.to_string()),
        })
    }

    pub fn user_id(&self) -> &SessionId {
        &self.user_id
    }

    pub fn active_layout(&self) -> Layout {
        self.active_layout
    }

    pub fn current_level(&self) -> i64 {
        self.current_level
    }

    pub fn timezone(&self) -> &str {
        &self.timezone
    }

    /// RN37 - altera o layout ativo (revalida e devolve nova instância).
    pub fn change_layout(&self, new_layout: Layout) -> Result<Self, ValidationError> {
        Self::create(UserProfileProps {
            user_id: self.user_id.clone(),
            active_layout: Some(new_layout),
            current_level: Some(self.current_level),
            timezone: Some(self.timezone.clone()),
        })
    }

    /// Avança um nível (imutável: o original permanece).
    pub fn advance_level(&self) -> Self {
        // Invariante: nível atual ≥ 1 ⇒ nível+1 sempre válido.
        Self::create(UserProfileProps {
            user_id: self.user_id.clone(),
            active_layout: Some(self.active_layout),
            current_level: Some(self.current_level + 1),
            timezone: Some(self.timezone.clone()),
        })
        .expect("advance_level partindo de nível válido")
    }

    pub fn set_level(&self, level: i64) -> Result<Self, ValidationError> {
        if level < 1 {
            return Err(ValidationError::new("Nível deve ser maior ou igual a 1"));
        }
        Self::create(UserProfileProps {
            user_id: self.user_id.clone(),
            active_layout: Some(self.active_layout),
            current_level: Some(level),
            timezone: Some(self.timezone.clone()),
        })
    }

    /// RN37 - atualiza o fuso horário do usuário (nome IANA validado).
    pub fn with_timezone(&self, timezone: &str) -> Result<Self, ValidationError> {
        Timezone::create(timezone)?;
        Self::create(UserProfileProps {
            user_id: self.user_id.clone(),
            active_layout: Some(self.active_layout),
            current_level: Some(self.current_level),
            timezone: Some(timezone.to_string()),
        })
    }

    pub fn equals(&self, other: &UserProfile) -> bool {
        self.user_id.equals(other.user_id())
    }

    pub fn to_dto(&self) -> UserProfileDto {
        UserProfileDto {
            user_id: self.user_id.value().to_string(),
            active_layout: self.active_layout.value().to_string(),
            current_level: self.current_level,
            timezone: self.timezone.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    #[test]
    fn deve_criar_user_profile_com_campos_obrigatorios() {
        // PRD §7 - UserProfile entity
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("ABNT2").unwrap()),
            current_level: Some(1),
            timezone: None,
        })
        .unwrap();

        assert!(profile.user_id().equals(&user_id()));
        assert_eq!(profile.active_layout().value(), "ABNT2");
        assert_eq!(profile.current_level(), 1);
    }

    #[test]
    fn deve_usar_layout_abnt2_como_padrao() {
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: None,
            current_level: Some(1),
            timezone: None,
        })
        .unwrap();
        assert_eq!(profile.active_layout().value(), "ABNT2");
    }

    #[test]
    fn deve_usar_level_1_como_padrao() {
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("ABNT2").unwrap()),
            current_level: None,
            timezone: None,
        })
        .unwrap();
        assert_eq!(profile.current_level(), 1);
    }

    #[test]
    fn deve_aceitar_layout_us_international() {
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("US-INTERNATIONAL").unwrap()),
            current_level: Some(2),
            timezone: None,
        })
        .unwrap();
        assert_eq!(profile.active_layout().value(), "US-INTERNATIONAL");
        assert_eq!(profile.current_level(), 2);
    }

    #[test]
    fn rn37_fuso_padrao_e_amazonia_sao_paulo() {
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: None,
            current_level: None,
            timezone: None,
        })
        .unwrap();
        assert_eq!(profile.timezone(), "America/Sao_Paulo");
    }

    #[test]
    fn deve_permitir_alterar_active_layout() {
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("ABNT2").unwrap()),
            current_level: Some(1),
            timezone: None,
        })
        .unwrap();

        let new_layout = Layout::create("US-INTERNATIONAL").unwrap();
        let updated = profile.change_layout(new_layout).unwrap();

        assert_eq!(updated.active_layout().value(), "US-INTERNATIONAL");
        assert!(updated.user_id().equals(profile.user_id()));
    }

    #[test]
    fn deve_permitir_avancar_de_nivel() {
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("ABNT2").unwrap()),
            current_level: Some(1),
            timezone: None,
        })
        .unwrap();

        let updated = profile.advance_level();

        assert_eq!(updated.current_level(), 2);
        assert_eq!(profile.current_level(), 1); // imutável
    }

    #[test]
    fn nao_deve_permitir_nivel_menor_que_1() {
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("ABNT2").unwrap()),
            current_level: Some(1),
            timezone: None,
        })
        .unwrap();

        assert_eq!(
            profile.set_level(0).unwrap_err().to_string(),
            "Nível deve ser maior ou igual a 1"
        );
        assert!(profile.set_level(-1).is_err());
    }

    #[test]
    fn deve_lancar_erro_para_nivel_menor_que_1_na_criacao() {
        let err = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("ABNT2").unwrap()),
            current_level: Some(0),
            timezone: None,
        })
        .unwrap_err();
        assert_eq!(err.to_string(), "Nível deve ser maior ou igual a 1");
    }

    #[test]
    fn deve_rejeitar_fuso_invalido_na_criacao_e_no_with_timezone() {
        assert!(
            UserProfile::create(UserProfileProps {
                user_id: user_id(),
                active_layout: None,
                current_level: None,
                timezone: Some("Not/AZone".to_string()),
            })
            .is_err()
        );

        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: None,
            current_level: None,
            timezone: None,
        })
        .unwrap();
        assert!(profile.with_timezone("Not/AZone").is_err());
        assert!(profile.with_timezone("").is_err());
    }

    #[test]
    fn rn37_with_timezone_atualiza_o_fuso() {
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: None,
            current_level: None,
            timezone: None,
        })
        .unwrap();
        let updated = profile.with_timezone("UTC").unwrap();
        assert_eq!(updated.timezone(), "UTC");
        assert_eq!(profile.timezone(), "America/Sao_Paulo"); // imutável
    }

    #[test]
    fn profiles_com_mesmo_user_id_devem_ser_iguais() {
        let profile1 = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("ABNT2").unwrap()),
            current_level: Some(1),
            timezone: None,
        })
        .unwrap();
        let profile2 = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("US-INTERNATIONAL").unwrap()),
            current_level: Some(5),
            timezone: None,
        })
        .unwrap();
        assert!(profile1.equals(&profile2));
    }

    #[test]
    fn profiles_com_user_ids_diferentes_nao_devem_ser_iguais() {
        let profile1 = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: None,
            current_level: None,
            timezone: None,
        })
        .unwrap();
        let profile2 = UserProfile::create(UserProfileProps {
            user_id: SessionId::generate(),
            active_layout: None,
            current_level: None,
            timezone: None,
        })
        .unwrap();
        assert!(!profile1.equals(&profile2));
    }

    #[test]
    fn to_dto_retorna_dados_corretos() {
        let profile = UserProfile::create(UserProfileProps {
            user_id: user_id(),
            active_layout: Some(Layout::create("ABNT2").unwrap()),
            current_level: Some(3),
            timezone: None,
        })
        .unwrap();

        let dto = profile.to_dto();
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["userId"], user_id().value());
        assert_eq!(json["activeLayout"], "ABNT2");
        assert_eq!(json["currentLevel"], 3);
        assert_eq!(json["timezone"], "America/Sao_Paulo");
    }
}
