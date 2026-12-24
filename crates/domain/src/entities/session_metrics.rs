//! Entidade SessionMetrics — port de `src/domain/entities/SessionMetrics.ts`.
//!
//! PRD §12/RN21/RN22. A flag `isInsufficientData` é **derivada, nunca informada
//! pelo chamador** (RN22): nasce da mesma chamada estática que o `MetricsEngine`
//! usa antes de construir a entidade — uma única regra, um único cálculo.
//! O `toJSON` da referência NÃO expõe a flag; por isso o DTO é um tipo à parte
//! (entidade com campo privado ≠ shape de wire).

use serde::Serialize;

use crate::config::AdaptiveParams;
use crate::errors::ValidationError;
use crate::wire::parity_f64;

/// Parâmetros de criação — espelho de `SessionMetricsProps` (sem a flag: RN22).
#[derive(Debug, Clone)]
pub struct SessionMetricsProps {
    pub characters_typed: i64,
    pub correct_characters: i64,
    pub incorrect_characters: i64,
    pub corrected_errors: i64,
    pub final_uncorrected_errors: i64,
    pub accuracy: f64,
    pub gross_wpm: f64,
    pub net_wpm: f64,
    pub active_duration_ms: i64,
    pub average_latency_ms: f64,
}

/// DTO de resposta — espelho do `toJSON` da referência (10 campos, sem flag).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMetricsDto {
    pub characters_typed: i64,
    pub correct_characters: i64,
    pub incorrect_characters: i64,
    pub corrected_errors: i64,
    pub final_uncorrected_errors: i64,
    #[serde(with = "parity_f64")]
    pub accuracy: f64,
    #[serde(with = "parity_f64")]
    pub gross_wpm: f64,
    #[serde(with = "parity_f64")]
    pub net_wpm: f64,
    pub active_duration_ms: i64,
    #[serde(with = "parity_f64")]
    pub average_latency_ms: f64,
}

/// Métricas agregadas de uma sessão de digitação. Imutável.
/// `PartialEq` (não `Eq`: campos `f64`) para comparações de teste/paridade.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionMetrics {
    characters_typed: i64,
    correct_characters: i64,
    incorrect_characters: i64,
    corrected_errors: i64,
    final_uncorrected_errors: i64,
    accuracy: f64,
    gross_wpm: f64,
    net_wpm: f64,
    active_duration_ms: i64,
    average_latency_ms: f64,
    /// RN22 - derivado, nunca informado pelo chamador.
    is_insufficient: bool,
}

impl SessionMetrics {
    /// Cria métricas validadas (mensagens idênticas às da referência).
    pub fn create(props: SessionMetricsProps) -> Result<Self, ValidationError> {
        if props.characters_typed < 0 {
            return Err(ValidationError::new(
                "Characters typed não pode ser negativo",
            ));
        }
        if props.correct_characters < 0 {
            return Err(ValidationError::new(
                "Correct characters não pode ser negativo",
            ));
        }
        if props.incorrect_characters < 0 {
            return Err(ValidationError::new(
                "Incorrect characters não pode ser negativo",
            ));
        }
        if props.corrected_errors < 0 {
            return Err(ValidationError::new(
                "Corrected errors não pode ser negativo",
            ));
        }
        if props.final_uncorrected_errors < 0 {
            return Err(ValidationError::new(
                "Final uncorrected errors não pode ser negativo",
            ));
        }
        if !(0.0..=1.0).contains(&props.accuracy) {
            return Err(ValidationError::new("Accuracy deve estar entre 0 e 1"));
        }
        if props.gross_wpm < 0.0 {
            return Err(ValidationError::new("Gross WPM não pode ser negativo"));
        }
        if props.net_wpm < 0.0 {
            return Err(ValidationError::new("Net WPM não pode ser negativo"));
        }
        if props.active_duration_ms < 0 {
            return Err(ValidationError::new(
                "Active duration não pode ser negativo",
            ));
        }
        if props.average_latency_ms < 0.0 {
            return Err(ValidationError::new(
                "Average latency não pode ser negativo",
            ));
        }

        let is_insufficient =
            Self::is_insufficient_data_for(props.active_duration_ms, props.characters_typed);

        Ok(Self {
            characters_typed: props.characters_typed,
            correct_characters: props.correct_characters,
            incorrect_characters: props.incorrect_characters,
            corrected_errors: props.corrected_errors,
            final_uncorrected_errors: props.final_uncorrected_errors,
            accuracy: props.accuracy,
            gross_wpm: props.gross_wpm,
            net_wpm: props.net_wpm,
            active_duration_ms: props.active_duration_ms,
            average_latency_ms: props.average_latency_ms,
            is_insufficient,
        })
    }

    /// Métricas de sessão sem dados (zeros) — `SessionMetrics.insufficientData()`.
    pub fn insufficient_data() -> Self {
        Self {
            characters_typed: 0,
            correct_characters: 0,
            incorrect_characters: 0,
            corrected_errors: 0,
            final_uncorrected_errors: 0,
            accuracy: 0.0,
            gross_wpm: 0.0,
            net_wpm: 0.0,
            active_duration_ms: 0,
            average_latency_ms: 0.0,
            is_insufficient: true,
        }
    }

    /// RN22 - a regra de "dados insuficientes" em um único lugar:
    /// `activeDurationMs < 3000` **ou** `charactersTyped < 5` (limiares de
    /// `adaptiveParams`, PRD §26 — nunca literais aqui). Estática e pública de
    /// propósito: o `MetricsEngine` precisa da resposta *antes* de construir a
    /// entidade, e a entidade precisa dela *depois*.
    pub fn is_insufficient_data_for(active_duration_ms: i64, characters_typed: i64) -> bool {
        let params = AdaptiveParams::defaults();
        active_duration_ms < params.insufficient_data_min_duration_ms
            || characters_typed < params.insufficient_data_min_chars
    }

    /// RN22 - a sessão tem dados insuficientes para WPM.
    pub fn is_insufficient_data(&self) -> bool {
        self.is_insufficient
    }

    pub fn characters_typed(&self) -> i64 {
        self.characters_typed
    }

    pub fn correct_characters(&self) -> i64 {
        self.correct_characters
    }

    pub fn incorrect_characters(&self) -> i64 {
        self.incorrect_characters
    }

    pub fn corrected_errors(&self) -> i64 {
        self.corrected_errors
    }

    pub fn final_uncorrected_errors(&self) -> i64 {
        self.final_uncorrected_errors
    }

    pub fn accuracy(&self) -> f64 {
        self.accuracy
    }

    pub fn gross_wpm(&self) -> f64 {
        self.gross_wpm
    }

    pub fn net_wpm(&self) -> f64 {
        self.net_wpm
    }

    pub fn active_duration_ms(&self) -> i64 {
        self.active_duration_ms
    }

    pub fn average_latency_ms(&self) -> f64 {
        self.average_latency_ms
    }

    pub fn to_dto(&self) -> SessionMetricsDto {
        SessionMetricsDto {
            characters_typed: self.characters_typed,
            correct_characters: self.correct_characters,
            incorrect_characters: self.incorrect_characters,
            corrected_errors: self.corrected_errors,
            final_uncorrected_errors: self.final_uncorrected_errors,
            accuracy: self.accuracy,
            gross_wpm: self.gross_wpm,
            net_wpm: self.net_wpm,
            active_duration_ms: self.active_duration_ms,
            average_latency_ms: self.average_latency_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_props() -> SessionMetricsProps {
        SessionMetricsProps {
            characters_typed: 100,
            correct_characters: 95,
            incorrect_characters: 5,
            corrected_errors: 3,
            final_uncorrected_errors: 2,
            accuracy: 0.95,
            gross_wpm: 60.0,
            net_wpm: 58.0,
            active_duration_ms: 30_000,
            average_latency_ms: 200.0,
        }
    }

    #[test]
    fn deve_criar_session_metrics_valida() {
        // PRD §12 - SessionMetrics entity
        let metrics = SessionMetrics::create(base_props()).unwrap();
        assert_eq!(metrics.characters_typed(), 100);
        assert_eq!(metrics.correct_characters(), 95);
        assert_eq!(metrics.incorrect_characters(), 5);
        assert_eq!(metrics.corrected_errors(), 3);
        assert_eq!(metrics.final_uncorrected_errors(), 2);
        assert_eq!(metrics.accuracy(), 0.95);
        assert_eq!(metrics.gross_wpm(), 60.0);
        assert_eq!(metrics.net_wpm(), 58.0);
        assert_eq!(metrics.active_duration_ms(), 30_000);
        assert_eq!(metrics.average_latency_ms(), 200.0);
    }

    #[test]
    fn deve_criar_insufficient_data_metrics() {
        let metrics = SessionMetrics::insufficient_data();
        assert_eq!(metrics.characters_typed(), 0);
        assert_eq!(metrics.active_duration_ms(), 0);
        assert!(metrics.is_insufficient_data());
    }

    #[test]
    fn deve_identificar_insufficient_data() {
        let metrics = SessionMetrics::insufficient_data();
        assert!(metrics.is_insufficient_data());
    }

    #[test]
    fn nao_deve_marcar_insuficiente_quando_ha_dados() {
        let mut p = base_props();
        p.characters_typed = 10;
        p.correct_characters = 8;
        p.incorrect_characters = 2;
        p.corrected_errors = 1;
        p.final_uncorrected_errors = 1;
        p.accuracy = 0.8;
        p.gross_wpm = 30.0;
        p.net_wpm = 28.0;
        p.active_duration_ms = 5_000;
        p.average_latency_ms = 250.0;
        assert!(!SessionMetrics::create(p).unwrap().is_insufficient_data());
    }

    #[test]
    fn rn21_final_uncorrected_errors_satura_em_zero() {
        // RN21 - max(0, errors - corrections): mais correções que erros ⇒ 0.
        let mut p = base_props();
        p.incorrect_characters = 5;
        p.corrected_errors = 10;
        p.final_uncorrected_errors = 0;
        let metrics = SessionMetrics::create(p).unwrap();
        assert_eq!(metrics.final_uncorrected_errors(), 0);
    }

    #[test]
    fn rn22_insuficiente_quando_duracao_menor_que_3000_mesmo_com_muitos_caracteres() {
        let mut p = base_props();
        p.active_duration_ms = 2_000; // < 3000
        assert!(SessionMetrics::create(p).unwrap().is_insufficient_data());
    }

    #[test]
    fn rn22_insuficiente_quando_chars_menores_que_5_mesmo_com_duracao_longa() {
        let mut p = base_props();
        p.characters_typed = 3; // < 5
        p.correct_characters = 3;
        p.incorrect_characters = 0;
        p.corrected_errors = 0;
        p.final_uncorrected_errors = 0;
        p.accuracy = 1.0;
        p.gross_wpm = 0.0;
        p.net_wpm = 0.0;
        p.active_duration_ms = 5_000;
        assert!(SessionMetrics::create(p).unwrap().is_insufficient_data());
    }

    #[test]
    fn rn22_nao_insuficiente_exatamente_nos_limiares() {
        // A RN22 usa `<`, não `<=`: nos limiares exatos (3000ms e 5 chars) a
        // sessão tem dado suficiente.
        let mut p = base_props();
        p.characters_typed = 5;
        p.correct_characters = 5;
        p.incorrect_characters = 0;
        p.corrected_errors = 0;
        p.final_uncorrected_errors = 0;
        p.accuracy = 1.0;
        p.gross_wpm = 1.0;
        p.net_wpm = 1.0;
        p.active_duration_ms = 3_000;
        assert!(!SessionMetrics::create(p).unwrap().is_insufficient_data());
    }

    #[test]
    fn rn22_basta_um_dos_dois_limiares_ser_violado() {
        let mut curta = base_props();
        curta.characters_typed = 500;
        curta.correct_characters = 500;
        curta.incorrect_characters = 0;
        curta.corrected_errors = 0;
        curta.final_uncorrected_errors = 0;
        curta.accuracy = 1.0;
        curta.active_duration_ms = 2_999;
        assert!(
            SessionMetrics::create(curta)
                .unwrap()
                .is_insufficient_data()
        );

        let mut poucos = base_props();
        poucos.characters_typed = 4;
        poucos.correct_characters = 4;
        poucos.incorrect_characters = 0;
        poucos.corrected_errors = 0;
        poucos.final_uncorrected_errors = 0;
        poucos.accuracy = 1.0;
        poucos.gross_wpm = 0.0;
        poucos.net_wpm = 0.0;
        poucos.active_duration_ms = 60_000;
        assert!(
            SessionMetrics::create(poucos)
                .unwrap()
                .is_insufficient_data()
        );
    }

    #[test]
    fn rn22_flag_e_derivada_nao_informada() {
        // O props não tem campo de flag: não existe caminho para construir uma
        // sessão "válida" com WPM zerado por insuficiência. E o JSON não expõe
        // a flag (toJSON da referência não a inclui).
        let mut p = base_props();
        p.active_duration_ms = 2_000;
        let metrics = SessionMetrics::create(p).unwrap();
        let json = serde_json::to_value(metrics.to_dto()).unwrap();
        assert!(json.get("isInsufficientData").is_none());
        assert!(json.get("is_insufficient").is_none());
        assert!(metrics.is_insufficient_data());
    }

    #[test]
    fn deve_rejeitar_campos_negativos_com_mensagens_da_referencia() {
        // PRD §12 - Validação complementar (it.each da referência).
        type Case = (fn(&mut SessionMetricsProps), &'static str);
        let cases: Vec<Case> = vec![
            (
                |p| p.characters_typed = -1,
                "Characters typed não pode ser negativo",
            ),
            (
                |p| p.correct_characters = -1,
                "Correct characters não pode ser negativo",
            ),
            (
                |p| p.incorrect_characters = -1,
                "Incorrect characters não pode ser negativo",
            ),
            (
                |p| p.corrected_errors = -1,
                "Corrected errors não pode ser negativo",
            ),
            (
                |p| p.final_uncorrected_errors = -1,
                "Final uncorrected errors não pode ser negativo",
            ),
            (|p| p.net_wpm = -1.0, "Net WPM não pode ser negativo"),
            (
                |p| p.active_duration_ms = -1,
                "Active duration não pode ser negativo",
            ),
            (
                |p| p.average_latency_ms = -1.0,
                "Average latency não pode ser negativo",
            ),
        ];
        for (mutate, expected) in cases {
            let mut p = base_props();
            mutate(&mut p);
            assert_eq!(SessionMetrics::create(p).unwrap_err().to_string(), expected);
        }
    }

    #[test]
    fn deve_rejeitar_accuracy_fora_do_intervalo_e_gross_wpm_negativo() {
        let mut p = base_props();
        p.accuracy = 1.5;
        assert_eq!(
            SessionMetrics::create(p).unwrap_err().to_string(),
            "Accuracy deve estar entre 0 e 1"
        );

        let mut p = base_props();
        p.gross_wpm = -10.0;
        assert_eq!(
            SessionMetrics::create(p).unwrap_err().to_string(),
            "Gross WPM não pode ser negativo"
        );
    }

    #[test]
    fn to_dto_retorna_dados_corretos_com_formato_js() {
        let metrics = SessionMetrics::create(base_props()).unwrap();
        let json = serde_json::to_value(metrics.to_dto()).unwrap();
        assert_eq!(json["charactersTyped"], 100);
        assert_eq!(json["accuracy"], 0.95);
        assert_eq!(json["averageLatencyMs"], 200); // JS: 200, não 200.0
        assert_eq!(json["grossWpm"], 60);
        assert_eq!(json["netWpm"], 58);
    }
}
