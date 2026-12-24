//! CheckErgonomicSafety — port de
//! `src/application/use-cases/CheckErgonomicSafety.ts`.
//!
//! RN28: desconforto relatado tem prioridade máxima — interrompe o treino
//! imediatamente (erro codificado `DISCOMFORT_SIGNALED`, 422 no catálogo).
//! RN24: sem desconforto, orienta sobre os 4 pontos de postura.

use domain::errors::DomainError;

use crate::dtos::progress_card::{CheckErgonomicSafetyResponse, ErgonomicCheckInput};
use crate::error::UseCaseError;

pub struct CheckErgonomicSafety;

impl CheckErgonomicSafety {
    pub fn execute(
        &self,
        input: &ErgonomicCheckInput,
    ) -> Result<CheckErgonomicSafetyResponse, UseCaseError> {
        // RN28 - Desconforto tem prioridade máxima e interrompe o treino
        // imediatamente.
        if input.discomfort_reported {
            return Err(UseCaseError::Domain(DomainError::DiscomfortSignaled(
                "Desconforto sinalizado: interrompa o treino imediatamente, faça uma pausa, alongue e hidrate-se antes de retomar"
                    .to_string(),
            )));
        }

        let mut issues: Vec<&str> = Vec::new();
        if !input.seat_height_ok {
            issues.push("Ajuste a altura da cadeira para que os pés fiquem apoiados no chão");
        }
        if !input.lumbar_support_ok {
            issues.push("Ajuste o apoio lombar para manter as costas eretas");
        }
        if !input.monitor_at_eye_level {
            issues.push("Posicione o monitor na altura dos olhos, a uma distância de um braço");
        }
        if !input.wrist_support_ok {
            issues.push("Apoie os pulsos sem flexioná-los sobre o teclado");
        }

        if !issues.is_empty() {
            return Ok(CheckErgonomicSafetyResponse {
                safe: false,
                guidance: issues.join(" "),
            });
        }

        Ok(CheckErgonomicSafetyResponse {
            safe: true,
            guidance: "Postura adequada. Pode iniciar o treino.".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(
        seat: bool,
        lumbar: bool,
        monitor: bool,
        wrist: bool,
        discomfort: bool,
    ) -> ErgonomicCheckInput {
        ErgonomicCheckInput {
            seat_height_ok: seat,
            lumbar_support_ok: lumbar,
            monitor_at_eye_level: monitor,
            wrist_support_ok: wrist,
            discomfort_reported: discomfort,
            discomfort_detail: None,
        }
    }

    #[test]
    fn rn28_desconforto_relatado_lança_discomfort_signaled() {
        let use_case = CheckErgonomicSafety;
        let err = use_case
            .execute(&input(true, true, true, true, true))
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::DiscomfortSignaled(message)) => {
                assert!(message.contains("interrompa o treino imediatamente"));
            }
            other => panic!("esperava DiscomfortSignaled, veio: {other:?}"),
        }
    }

    #[test]
    fn rn28_desconforto_tem_prioridade_mesmo_com_postura_inadequada() {
        // O statusCode 422 vem do catálogo na borda; aqui trava-se o código.
        let use_case = CheckErgonomicSafety;
        let err = use_case
            .execute(&input(false, true, true, true, true))
            .unwrap_err();
        assert!(
            err.to_string().contains("interrompa"),
            "desconforto vence postura: {err:?}"
        );
    }

    #[test]
    fn rn24_altura_da_cadeira_inadequada_safe_false_com_orientacao() {
        let result = CheckErgonomicSafety
            .execute(&input(false, true, true, true, false))
            .unwrap();
        assert!(!result.safe);
        assert!(!result.guidance.is_empty());
        assert!(result.guidance.contains("altura da cadeira"));
    }

    #[test]
    fn rn24_monitor_fora_da_altura_dos_olhos_safe_false() {
        let result = CheckErgonomicSafety
            .execute(&input(true, true, false, true, false))
            .unwrap();
        assert!(!result.safe);
    }

    #[test]
    fn rn24_postura_completa_adequada_safe_true() {
        let result = CheckErgonomicSafety
            .execute(&input(true, true, true, true, false))
            .unwrap();
        assert!(result.safe);
        assert_eq!(result.guidance, "Postura adequada. Pode iniciar o treino.");
    }

    #[test]
    fn rn24_multiplos_problemas_acumulam_orientacoes() {
        let result = CheckErgonomicSafety
            .execute(&input(false, false, false, false, false))
            .unwrap();
        assert!(!result.safe);
        // As 4 orientações, unidas por espaço (join(' ') da referência).
        assert!(result.guidance.split(' ').count() > 20);
    }
}
