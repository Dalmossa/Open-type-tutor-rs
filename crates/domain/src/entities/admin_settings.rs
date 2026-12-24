//! Entidade AdminSettings — port de `src/domain/entities/AdminSettings.ts`.
//!
//! Configurações administrativas que sobrescrevem os defaults de
//! `AdaptiveParams` (pacing RN33/RN34). Persistidas no BD (F3), carregadas no
//! startup e cacheadas. Imutável.
//!
//! Em Rust, os campos opcionais do props (`Option`) espelham o
//! `exactOptionalPropertyTypes` da referência: `create` resolve cada campo
//! contra `AdaptiveParams::defaults()`; `update` mescla contra os valores
//! atuais antes de resolver.

use serde::Serialize;

use crate::config::AdaptiveParams;
use crate::entities::practice_pacing_state::PacingParams;

/// Parâmetros de criação/atualização — espelho de `AdminSettingsProps`
/// (todos opcionais; None ⇒ default atual/de produto).
#[derive(Debug, Clone, Default)]
pub struct AdminSettingsProps {
    pub macro_break_enabled: Option<bool>,
    pub macro_lessons_threshold: Option<i64>,
    pub macro_break_duration_ms: Option<i64>,
    pub micro_block_duration_ms: Option<i64>,
    pub micro_break_duration_ms: Option<i64>,
}

/// Estado resolvido (nunca `None`) — espelho de `ResolvedAdminSettingsProps`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedAdminSettings {
    pub macro_break_enabled: bool,
    pub macro_lessons_threshold: i64,
    pub macro_break_duration_ms: i64,
    pub micro_block_duration_ms: i64,
    pub micro_break_duration_ms: i64,
}

/// DTO de wire — espelho de `AdminSettingsDTO` (camelCase no JSON).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminSettingsDto {
    pub macro_break_enabled: bool,
    pub macro_lessons_threshold: i64,
    pub macro_break_duration_ms: i64,
    pub micro_block_duration_ms: i64,
    pub micro_break_duration_ms: i64,
}

/// Configurações administrativas de pacing. Imutável.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdminSettings {
    macro_break_enabled: bool,
    macro_lessons_threshold: i64,
    macro_break_duration_ms: i64,
    micro_block_duration_ms: i64,
    micro_break_duration_ms: i64,
}

impl AdminSettings {
    /// Cria resolvendo cada campo contra `AdaptiveParams::defaults()`.
    pub fn create(props: AdminSettingsProps) -> Self {
        let defaults = AdaptiveParams::defaults();
        Self {
            macro_break_enabled: props
                .macro_break_enabled
                .unwrap_or(defaults.macro_break_enabled),
            macro_lessons_threshold: props
                .macro_lessons_threshold
                .unwrap_or(defaults.macro_lessons_threshold),
            macro_break_duration_ms: props
                .macro_break_duration_ms
                .unwrap_or(defaults.macro_break_duration_ms),
            micro_block_duration_ms: props
                .micro_block_duration_ms
                .unwrap_or(defaults.practice_block_duration_ms),
            micro_break_duration_ms: props
                .micro_break_duration_ms
                .unwrap_or(defaults.min_break_duration_ms),
        }
    }

    /// Reidrata do DTO persistido (todos os campos presentes).
    pub fn from_dto(dto: &AdminSettingsDto) -> Self {
        Self {
            macro_break_enabled: dto.macro_break_enabled,
            macro_lessons_threshold: dto.macro_lessons_threshold,
            macro_break_duration_ms: dto.macro_break_duration_ms,
            micro_block_duration_ms: dto.micro_block_duration_ms,
            micro_break_duration_ms: dto.micro_break_duration_ms,
        }
    }

    pub fn to_dto(&self) -> AdminSettingsDto {
        AdminSettingsDto {
            macro_break_enabled: self.macro_break_enabled,
            macro_lessons_threshold: self.macro_lessons_threshold,
            macro_break_duration_ms: self.macro_break_duration_ms,
            micro_block_duration_ms: self.micro_block_duration_ms,
            micro_break_duration_ms: self.micro_break_duration_ms,
        }
    }

    /// Parâmetros efetivos (admin settings > adaptiveParams defaults) —
    /// `getEffectiveParams()` da referência, no formato `PacingParams` que o
    /// caso de uso de pacing consome.
    pub fn get_effective_params(&self) -> PacingParams {
        PacingParams {
            macro_break_enabled: self.macro_break_enabled,
            macro_lessons_threshold: self.macro_lessons_threshold,
            macro_break_duration_ms: self.macro_break_duration_ms,
            practice_block_duration_ms: self.micro_block_duration_ms,
            min_break_duration_ms: self.micro_break_duration_ms,
        }
    }

    /// Atualização parcial: cada campo None preserva o valor atual.
    pub fn update(&self, props: AdminSettingsProps) -> Self {
        Self::create(AdminSettingsProps {
            macro_break_enabled: Some(
                props
                    .macro_break_enabled
                    .unwrap_or(self.macro_break_enabled),
            ),
            macro_lessons_threshold: Some(
                props
                    .macro_lessons_threshold
                    .unwrap_or(self.macro_lessons_threshold),
            ),
            macro_break_duration_ms: Some(
                props
                    .macro_break_duration_ms
                    .unwrap_or(self.macro_break_duration_ms),
            ),
            micro_block_duration_ms: Some(
                props
                    .micro_block_duration_ms
                    .unwrap_or(self.micro_block_duration_ms),
            ),
            micro_break_duration_ms: Some(
                props
                    .micro_break_duration_ms
                    .unwrap_or(self.micro_break_duration_ms),
            ),
        })
    }

    pub fn macro_break_enabled(&self) -> bool {
        self.macro_break_enabled
    }

    pub fn macro_lessons_threshold(&self) -> i64 {
        self.macro_lessons_threshold
    }

    pub fn macro_break_duration_ms(&self) -> i64 {
        self.macro_break_duration_ms
    }

    pub fn micro_block_duration_ms(&self) -> i64 {
        self.micro_block_duration_ms
    }

    pub fn micro_break_duration_ms(&self) -> i64 {
        self.micro_break_duration_ms
    }

    /// Estado resolvido (formato de `ResolvedAdminSettingsProps`).
    pub fn resolved(&self) -> ResolvedAdminSettings {
        ResolvedAdminSettings {
            macro_break_enabled: self.macro_break_enabled,
            macro_lessons_threshold: self.macro_lessons_threshold,
            macro_break_duration_ms: self.macro_break_duration_ms,
            micro_block_duration_ms: self.micro_block_duration_ms,
            micro_break_duration_ms: self.micro_break_duration_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_resolve_defaults_de_product() {
        let defaults = AdaptiveParams::defaults();
        let settings = AdminSettings::create(AdminSettingsProps::default());
        assert_eq!(settings.macro_break_enabled(), defaults.macro_break_enabled);
        assert_eq!(
            settings.macro_lessons_threshold(),
            defaults.macro_lessons_threshold
        );
        assert_eq!(
            settings.macro_break_duration_ms(),
            defaults.macro_break_duration_ms
        );
        assert_eq!(
            settings.micro_block_duration_ms(),
            defaults.practice_block_duration_ms
        );
        assert_eq!(
            settings.micro_break_duration_ms(),
            defaults.min_break_duration_ms
        );
    }

    #[test]
    fn create_aceita_sobrescritas_parciais() {
        let settings = AdminSettings::create(AdminSettingsProps {
            macro_break_enabled: Some(false),
            macro_lessons_threshold: Some(5),
            ..AdminSettingsProps::default()
        });
        assert!(!settings.macro_break_enabled());
        assert_eq!(settings.macro_lessons_threshold(), 5);
        // Demais campos seguem os defaults.
        let defaults = AdaptiveParams::defaults();
        assert_eq!(
            settings.macro_break_duration_ms(),
            defaults.macro_break_duration_ms
        );
    }

    #[test]
    fn update_preserva_campos_ausentes() {
        let base = AdminSettings::create(AdminSettingsProps {
            macro_lessons_threshold: Some(4),
            micro_block_duration_ms: Some(600_000),
            ..AdminSettingsProps::default()
        });
        let updated = base.update(AdminSettingsProps {
            macro_break_enabled: Some(false),
            ..AdminSettingsProps::default()
        });
        assert!(!updated.macro_break_enabled());
        assert_eq!(updated.macro_lessons_threshold(), 4);
        assert_eq!(updated.micro_block_duration_ms(), 600_000);
    }

    #[test]
    fn get_effective_params_alimenta_o_pacing() {
        let settings = AdminSettings::create(AdminSettingsProps {
            micro_block_duration_ms: Some(120_000),
            micro_break_duration_ms: Some(60_000),
            ..AdminSettingsProps::default()
        });
        let params = settings.get_effective_params();
        assert_eq!(params.practice_block_duration_ms, 120_000);
        assert_eq!(params.min_break_duration_ms, 60_000);
        assert!(params.macro_break_enabled);
    }

    #[test]
    fn dto_round_trip() {
        // O parsing de wire (Deserialize) mora no crate `server` (ADR-029);
        // aqui o round-trip é to_dto → from_dto.
        let settings = AdminSettings::create(AdminSettingsProps {
            macro_lessons_threshold: Some(7),
            ..AdminSettingsProps::default()
        });
        let dto = settings.to_dto();
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["macroBreakEnabled"], true);
        assert_eq!(json["macroLessonsThreshold"], 7);
        assert_eq!(json["microBlockDurationMs"], 900_000);
        assert_eq!(json["microBreakDurationMs"], 180_000);

        let restored = AdminSettings::from_dto(&dto);
        assert_eq!(restored, settings);
    }
}
