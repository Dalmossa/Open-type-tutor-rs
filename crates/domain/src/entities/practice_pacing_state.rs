//! Entidade PracticePacingState — port de
//! `src/domain/entities/PracticePacingState.ts`.
//!
//! RN33 (bloco de 15 min de prática → pausa mínima de 3 min) e RN34 (macro-pausa
//! após N lições). Imutável. A própria referência já injeta o clock
//! ("Relógio sempre injetado nos métodos — testável sem espera real"); o port
//! mantém `now` + `params` explícitos em cada método (params resolvidos no caso
//! de uso via `AdminSettings::get_effective_params`).

use chrono::{DateTime, Utc};

use crate::config::AdaptiveParams;
use crate::errors::ValidationError;
use crate::value_objects::SessionId;

/// Parâmetros efetivos de pacing (admin settings > adaptiveParams defaults) —
/// espelho de `PacingParams`/`ResolvedAdminSettingsProps` no contexto de pacing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PacingParams {
    pub macro_break_enabled: bool,
    pub macro_lessons_threshold: i64,
    pub macro_break_duration_ms: i64,
    pub practice_block_duration_ms: i64,
    pub min_break_duration_ms: i64,
}

/// Converte `AdaptiveParams` (defaults de produto) para `PacingParams` —
/// `toPacingParams()` da referência (quando não há admin settings persistidas).
pub fn to_pacing_params(params: &AdaptiveParams) -> PacingParams {
    PacingParams {
        macro_break_enabled: params.macro_break_enabled,
        macro_lessons_threshold: params.macro_lessons_threshold,
        macro_break_duration_ms: params.macro_break_duration_ms,
        practice_block_duration_ms: params.practice_block_duration_ms,
        min_break_duration_ms: params.min_break_duration_ms,
    }
}

/// Params de produto (defaults) — o `toPacingParams()` sem argumento da
/// referência.
pub fn default_pacing_params() -> PacingParams {
    to_pacing_params(&AdaptiveParams::defaults())
}

/// Parâmetros de criação — espelho de `PracticePacingStateProps`.
#[derive(Debug, Clone)]
pub struct PracticePacingStateProps {
    pub user_id: SessionId,
    pub accumulated_active_ms: Option<i64>,
    pub last_session_ended_at: Option<DateTime<Utc>>,
    pub completed_lessons_since_macro_break: Option<i64>,
    pub macro_break_ends_at: Option<DateTime<Utc>>,
}

/// Estado de pacing de prática por usuário (RN17: isolado por userId).
/// Imutável.
#[derive(Debug, Clone)]
pub struct PracticePacingState {
    user_id: SessionId,
    accumulated_active_ms: i64,
    last_session_ended_at: Option<DateTime<Utc>>,
    completed_lessons_since_macro_break: i64,
    macro_break_ends_at: Option<DateTime<Utc>>,
}

impl PracticePacingState {
    /// Cria validado (defaults: acumulador 0, contadores 0, datas null).
    pub fn create(props: PracticePacingStateProps) -> Result<Self, ValidationError> {
        let accumulated_active_ms = props.accumulated_active_ms.unwrap_or(0);
        if accumulated_active_ms < 0 {
            return Err(ValidationError::new(
                "Prática ativa acumulada não pode ser negativa",
            ));
        }

        let completed_lessons_since_macro_break =
            props.completed_lessons_since_macro_break.unwrap_or(0);
        if completed_lessons_since_macro_break < 0 {
            return Err(ValidationError::new(
                "Lições completadas desde macro-pausa não pode ser negativa",
            ));
        }

        Ok(Self {
            user_id: props.user_id,
            accumulated_active_ms,
            last_session_ended_at: props.last_session_ended_at,
            completed_lessons_since_macro_break,
            macro_break_ends_at: props.macro_break_ends_at,
        })
    }

    /// RN33 - sessão concluída acumula prática ativa; ABANDONED não passa por
    /// aqui (RN13). O `_params` da referência é descartado (assinatura preservada).
    pub fn record_completed_session(
        &self,
        active_duration_ms: i64,
        now: DateTime<Utc>,
        _params: &PacingParams,
    ) -> Result<Self, ValidationError> {
        if active_duration_ms < 0 {
            return Err(ValidationError::new(
                "Duração de prática não pode ser negativa",
            ));
        }

        Ok(Self {
            user_id: self.user_id.clone(),
            accumulated_active_ms: self.accumulated_active_ms + active_duration_ms,
            last_session_ended_at: Some(now),
            completed_lessons_since_macro_break: self.completed_lessons_since_macro_break,
            macro_break_ends_at: self.macro_break_ends_at,
        })
    }

    /// RN33 - pausa obrigatória quando o bloco estourou e a pausa de 3 min não
    /// completou. A lição em curso nunca é interrompida: a política só avalia a
    /// criação da próxima sessão.
    pub fn is_break_required(&self, now: DateTime<Utc>, params: &PacingParams) -> bool {
        if self.accumulated_active_ms < params.practice_block_duration_ms {
            return false;
        }
        let last = match self.last_session_ended_at {
            // Sem referência de fim de sessão, não há como exigir pausa (defensivo)
            None => return false,
            Some(last) => last,
        };
        (now - last).num_milliseconds() < params.min_break_duration_ms
    }

    /// RN33 - quanto falta da pausa (0 quando não há pausa obrigatória).
    pub fn break_remaining_ms(&self, now: DateTime<Utc>, params: &PacingParams) -> i64 {
        if !self.is_break_required(now, params) {
            return 0;
        }
        let elapsed = match self.last_session_ended_at {
            Some(last) => (now - last).num_milliseconds(),
            None => 0,
        };
        (params.min_break_duration_ms - elapsed).max(0)
    }

    /// RN33 - bloco estourado e pausa cumprida → próxima sessão inicia um novo bloco.
    pub fn is_new_block_eligible(&self, now: DateTime<Utc>, params: &PacingParams) -> bool {
        self.accumulated_active_ms >= params.practice_block_duration_ms
            && !self.is_break_required(now, params)
    }

    /// RN33 - reinicia a sequência 15:3 (acumulador zerado no início do novo bloco).
    pub fn start_new_block(
        &self,
        now: DateTime<Utc>,
        params: &PacingParams,
    ) -> Result<Self, ValidationError> {
        if !self.is_new_block_eligible(now, params) {
            return Err(ValidationError::new(
                "Novo bloco de prática só inicia após a pausa de 3 minutos",
            ));
        }
        Ok(Self {
            user_id: self.user_id.clone(),
            accumulated_active_ms: 0,
            last_session_ended_at: Some(now),
            completed_lessons_since_macro_break: self.completed_lessons_since_macro_break,
            macro_break_ends_at: self.macro_break_ends_at,
        })
    }

    /// RN34 - registra lição completada (incrementa contador para macro-pausa).
    pub fn record_lesson_completed(&self, now: DateTime<Utc>, params: &PacingParams) -> Self {
        if !params.macro_break_enabled {
            return self.clone();
        }

        let new_count = self.completed_lessons_since_macro_break + 1;
        let macro_break_ends_at = if new_count >= params.macro_lessons_threshold {
            Some(now + chrono::Duration::milliseconds(params.macro_break_duration_ms))
        } else {
            None
        };

        Self {
            user_id: self.user_id.clone(),
            accumulated_active_ms: self.accumulated_active_ms,
            last_session_ended_at: self.last_session_ended_at,
            completed_lessons_since_macro_break: new_count,
            macro_break_ends_at,
        }
    }

    /// RN34 - verifica se macro-pausa está ativa.
    pub fn is_macro_break_required(&self, now: DateTime<Utc>, params: &PacingParams) -> bool {
        if !params.macro_break_enabled {
            return false;
        }
        match self.macro_break_ends_at {
            None => false,
            Some(ends_at) => now < ends_at,
        }
    }

    /// RN34 - tempo restante da macro-pausa (0 quando não há pausa obrigatória).
    pub fn macro_break_remaining_ms(&self, now: DateTime<Utc>, params: &PacingParams) -> i64 {
        if !self.is_macro_break_required(now, params) {
            return 0;
        }
        // is_macro_break_required garante que macro_break_ends_at não é None.
        let ends_at = self.macro_break_ends_at.expect("pausa verificada acima");
        (ends_at - now).num_milliseconds().max(0)
    }

    /// RN34 - reinicia ciclo macro (após pausa cumprida).
    pub fn start_new_macro_cycle(
        &self,
        now: DateTime<Utc>,
        params: &PacingParams,
    ) -> Result<Self, ValidationError> {
        if !self.is_macro_break_required(now, params) && self.macro_break_ends_at.is_some() {
            // Já pode iniciar novo ciclo
            return Ok(Self {
                user_id: self.user_id.clone(),
                accumulated_active_ms: self.accumulated_active_ms,
                last_session_ended_at: self.last_session_ended_at,
                completed_lessons_since_macro_break: 0,
                macro_break_ends_at: None,
            });
        }
        Err(ValidationError::new(
            "Novo ciclo macro só inicia após a macro-pausa completar",
        ))
    }

    pub fn user_id(&self) -> &SessionId {
        &self.user_id
    }

    pub fn accumulated_active_ms(&self) -> i64 {
        self.accumulated_active_ms
    }

    pub fn last_session_ended_at(&self) -> Option<DateTime<Utc>> {
        self.last_session_ended_at
    }

    pub fn completed_lessons_since_macro_break(&self) -> i64 {
        self.completed_lessons_since_macro_break
    }

    pub fn macro_break_ends_at(&self) -> Option<DateTime<Utc>> {
        self.macro_break_ends_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 9, 17, 12, 0, 0).unwrap()
    }

    fn minutes(m: i64) -> chrono::Duration {
        chrono::Duration::minutes(m)
    }

    fn hours(h: i64) -> chrono::Duration {
        chrono::Duration::hours(h)
    }

    fn params() -> PacingParams {
        default_pacing_params()
    }

    fn pacing(
        accumulated: i64,
        last_ended: Option<DateTime<Utc>>,
        lessons: i64,
        macro_ends: Option<DateTime<Utc>>,
    ) -> PracticePacingState {
        PracticePacingState::create(PracticePacingStateProps {
            user_id: user_id(),
            accumulated_active_ms: Some(accumulated),
            last_session_ended_at: last_ended,
            completed_lessons_since_macro_break: Some(lessons),
            macro_break_ends_at: macro_ends,
        })
        .unwrap()
    }

    fn fresh() -> PracticePacingState {
        pacing(0, None, 0, None)
    }

    #[test]
    fn rn33_record_completed_session_acumula_e_marca_fim() {
        let p = fresh();
        let after = p
            .record_completed_session(300_000, t0(), &params())
            .unwrap();
        assert_eq!(after.accumulated_active_ms(), 300_000);
        assert_eq!(after.last_session_ended_at(), Some(t0()));
        assert_eq!(p.accumulated_active_ms(), 0); // imutável
    }

    #[test]
    fn rn33_acumula_sessoes_sucessivas_ate_estourar_o_bloco() {
        let p = pacing(600_000, Some(t0() - minutes(10)), 0, None);
        let after = p
            .record_completed_session(300_000, t0(), &params())
            .unwrap();
        assert_eq!(after.accumulated_active_ms(), 900_000);
    }

    #[test]
    fn rn33_rejeita_duracao_de_pratica_negativa() {
        assert!(
            fresh()
                .record_completed_session(-1, t0(), &params())
                .is_err()
        );
    }

    #[test]
    fn rn33_pausa_obrigatoria_apos_bloco_estourado() {
        let block = params().practice_block_duration_ms;
        let break_ms = params().min_break_duration_ms;

        // Prática abaixo do bloco não exige pausa.
        let p = pacing(block - 1, Some(t0()), 0, None);
        assert!(!p.is_break_required(t0(), &params()));

        // Bloco atingido e pausa incompleta → break obrigatório.
        let p = pacing(block, Some(t0()), 0, None);
        assert!(p.is_break_required(
            t0() + chrono::Duration::milliseconds(break_ms - 1),
            &params()
        ));

        // Pausa de 3 minutos completada encerra o break.
        assert!(!p.is_break_required(t0() + chrono::Duration::milliseconds(break_ms), &params()));
    }

    #[test]
    fn rn33_break_remaining_ms() {
        let block = params().practice_block_duration_ms;
        let break_ms = params().min_break_duration_ms;

        let p = pacing(block, Some(t0()), 0, None);
        let remaining = p.break_remaining_ms(t0() + minutes(1), &params());
        assert_eq!(remaining, break_ms - 60_000);

        // Sem pausa obrigatória → 0.
        let p = pacing(120_000, Some(t0()), 0, None);
        assert_eq!(p.break_remaining_ms(t0() + minutes(2), &params()), 0);

        // Nunca negativo após a pausa completada.
        let p = pacing(block, Some(t0()), 0, None);
        assert_eq!(
            p.break_remaining_ms(
                t0() + chrono::Duration::milliseconds(break_ms + 60_000),
                &params()
            ),
            0
        );
    }

    #[test]
    fn rn33_new_block_somente_apos_bloco_estourado_e_pausa_cumprida() {
        assert!(!fresh().is_new_block_eligible(t0(), &params()));

        let block = params().practice_block_duration_ms;
        let break_ms = params().min_break_duration_ms;
        let during = pacing(block, Some(t0()), 0, None);
        assert!(!during.is_new_block_eligible(t0() + seconds(1), &params()));
        assert!(
            during
                .is_new_block_eligible(t0() + chrono::Duration::milliseconds(break_ms), &params())
        );
    }

    fn seconds(s: i64) -> chrono::Duration {
        chrono::Duration::seconds(s)
    }

    #[test]
    fn rn33_start_new_block_zera_o_acumulador() {
        let block = params().practice_block_duration_ms;
        let break_ms = params().min_break_duration_ms;
        let p = pacing(block + minutes(5).num_milliseconds(), Some(t0()), 0, None);

        let fresh_block = p
            .start_new_block(t0() + chrono::Duration::milliseconds(break_ms), &params())
            .unwrap();

        assert_eq!(fresh_block.accumulated_active_ms(), 0);
        assert_eq!(
            fresh_block.last_session_ended_at(),
            Some(t0() + chrono::Duration::milliseconds(break_ms))
        );
    }

    #[test]
    fn rn33_start_new_block_lanca_antes_da_pausa_completar() {
        let block = params().practice_block_duration_ms;
        let p = pacing(block, Some(t0()), 0, None);
        assert!(p.start_new_block(t0() + seconds(1), &params()).is_err());
    }

    #[test]
    fn rn34_record_lesson_completed_incrementa_e_agenda_macro() {
        let macro_ms = params().macro_break_duration_ms;
        let p = fresh();

        let after1 = p.record_lesson_completed(t0(), &params());
        assert_eq!(after1.completed_lessons_since_macro_break(), 1);
        assert!(after1.macro_break_ends_at().is_none());

        let after2 = after1.record_lesson_completed(t0(), &params());
        assert_eq!(after2.completed_lessons_since_macro_break(), 2);
        assert!(after2.macro_break_ends_at().is_none());

        let after3 = after2.record_lesson_completed(t0(), &params());
        assert_eq!(after3.completed_lessons_since_macro_break(), 3);
        assert_eq!(
            after3.macro_break_ends_at(),
            Some(t0() + chrono::Duration::milliseconds(macro_ms))
        );
    }

    #[test]
    fn rn34_is_macro_break_required_durante_e_depois() {
        let macro_ms = params().macro_break_duration_ms;
        let threshold = params().macro_lessons_threshold;
        let p = pacing(
            0,
            None,
            threshold,
            Some(t0() + chrono::Duration::milliseconds(macro_ms)),
        );

        assert!(p.is_macro_break_required(t0() + hours(1), &params()));
        assert!(!p.is_macro_break_required(
            t0() + chrono::Duration::milliseconds(macro_ms + 1000),
            &params()
        ));
    }

    #[test]
    fn rn34_macro_break_remaining_ms() {
        let macro_ms = params().macro_break_duration_ms;
        let threshold = params().macro_lessons_threshold;
        let p = pacing(
            0,
            None,
            threshold,
            Some(t0() + chrono::Duration::milliseconds(macro_ms)),
        );

        let remaining = p.macro_break_remaining_ms(t0() + hours(1), &params());
        assert_eq!(remaining, macro_ms - hours(1).num_milliseconds());

        // Sem pausa → 0.
        assert_eq!(fresh().macro_break_remaining_ms(t0(), &params()), 0);
    }

    #[test]
    fn rn34_start_new_macro_cycle() {
        let macro_ms = params().macro_break_duration_ms;
        let threshold = params().macro_lessons_threshold;
        let p = pacing(
            0,
            None,
            threshold,
            Some(t0() + chrono::Duration::milliseconds(macro_ms)),
        );

        let after = p
            .start_new_macro_cycle(
                t0() + chrono::Duration::milliseconds(macro_ms + 1000),
                &params(),
            )
            .unwrap();
        assert_eq!(after.completed_lessons_since_macro_break(), 0);
        assert!(after.macro_break_ends_at().is_none());

        // Lança se a pausa não completou.
        assert!(p.start_new_macro_cycle(t0() + hours(1), &params()).is_err());
    }

    #[test]
    fn rn34_record_completed_session_preserva_campos_de_macro() {
        let macro_ms = params().macro_break_duration_ms;
        let p = pacing(
            300_000,
            Some(t0()),
            2,
            Some(t0() + chrono::Duration::milliseconds(macro_ms)),
        );

        let after = p
            .record_completed_session(300_000, t0() + minutes(10), &params())
            .unwrap();

        assert_eq!(after.accumulated_active_ms(), 600_000);
        assert_eq!(after.completed_lessons_since_macro_break(), 2);
        assert_eq!(
            after.macro_break_ends_at(),
            Some(t0() + chrono::Duration::milliseconds(macro_ms))
        );
    }

    #[test]
    fn rn34_start_new_block_preserva_campos_de_macro() {
        let block = params().practice_block_duration_ms;
        let break_ms = params().min_break_duration_ms;
        let p = pacing(block + minutes(5).num_milliseconds(), Some(t0()), 1, None);

        let after = p
            .start_new_block(t0() + chrono::Duration::milliseconds(break_ms), &params())
            .unwrap();

        assert_eq!(after.accumulated_active_ms(), 0);
        assert_eq!(after.completed_lessons_since_macro_break(), 1);
        assert!(after.macro_break_ends_at().is_none());
    }

    #[test]
    fn rn34_contador_de_licoes_persiste_apos_micro_pausa() {
        let block = params().practice_block_duration_ms;
        let break_ms = params().min_break_duration_ms;
        let p = pacing(block, Some(t0()), 2, None);

        // Completa micro-pausa.
        let after_break = p
            .start_new_block(t0() + chrono::Duration::milliseconds(break_ms), &params())
            .unwrap();
        assert_eq!(after_break.completed_lessons_since_macro_break(), 2);

        // Completa 3ª lição → macro-pausa.
        let after_lesson = after_break.record_lesson_completed(
            t0() + chrono::Duration::milliseconds(break_ms + minutes(5).num_milliseconds()),
            &params(),
        );
        assert_eq!(after_lesson.completed_lessons_since_macro_break(), 3);
        assert!(after_lesson.macro_break_ends_at().is_some());
    }

    #[test]
    fn create_rejeita_acumulador_ou_contador_negativo() {
        assert!(
            PracticePacingState::create(PracticePacingStateProps {
                user_id: user_id(),
                accumulated_active_ms: Some(-1),
                last_session_ended_at: None,
                completed_lessons_since_macro_break: None,
                macro_break_ends_at: None,
            })
            .is_err()
        );

        assert!(
            PracticePacingState::create(PracticePacingStateProps {
                user_id: user_id(),
                accumulated_active_ms: None,
                last_session_ended_at: None,
                completed_lessons_since_macro_break: Some(-1),
                macro_break_ends_at: None,
            })
            .is_err()
        );
    }
}
