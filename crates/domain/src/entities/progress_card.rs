//! Entidade ProgressCard — port de `src/domain/entities/ProgressCard.ts`.
//!
//! RN26/RN27/RN29: cartão de progresso persistido entre sessões (fase, lição,
//! teclas inseguras, desconforto, contagem de backspaces). Imutável;
//! `create_initial`/`advance_lesson`/`repeat_lesson` injetam o clock (ADR-029).
//!
//! Desvio documentado: `to_progress_card_string` formata a data em **UTC**.
//! A referência usa `toLocaleDateString('pt-BR')`, que depende do fuso do
//! servidor (não determinístico entre deploys); UTC é o canônico estável.
//! Registrado em DECISIONS-PENDENTES.md (D4).

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::errors::ValidationError;
use crate::value_objects::{PedagogicalPhase, SessionId};
use crate::wire::to_iso_string;

/// Parâmetros de criação — espelho de `ProgressCardProps`.
#[derive(Debug, Clone)]
pub struct ProgressCardProps {
    pub id: Option<SessionId>,
    pub user_id: SessionId,
    pub date: DateTime<Utc>,
    pub phase: PedagogicalPhase,
    pub lesson_number: i64,
    pub insecure_keys: Vec<String>,
    pub discomfort_reported: bool,
    pub discomfort_detail: Option<String>,
    pub next_session_note: String,
    pub previous_backspace_count: i64,
    pub current_backspace_count: i64,
}

/// DTO de resposta — espelho de `ProgressCardDTO`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressCardDto {
    pub id: String,
    pub user_id: String,
    pub date: String,
    pub phase: String,
    pub lesson_number: i64,
    pub insecure_keys: Vec<String>,
    pub discomfort_reported: bool,
    pub discomfort_detail: Option<String>,
    pub next_session_note: String,
    pub previous_backspace_count: i64,
    pub current_backspace_count: i64,
}

/// Cartão de progresso. Imutável.
#[derive(Debug, Clone)]
pub struct ProgressCard {
    id: SessionId,
    user_id: SessionId,
    date: DateTime<Utc>,
    phase: PedagogicalPhase,
    lesson_number: i64,
    insecure_keys: Vec<String>,
    discomfort_reported: bool,
    discomfort_detail: Option<String>,
    next_session_note: String,
    previous_backspace_count: i64,
    current_backspace_count: i64,
}

impl ProgressCard {
    /// Cria um cartão validado. Em Rust, userId/fase são tipos válidos por
    /// construção (o `instanceof` da referência é garantido pelo tipo).
    pub fn create(props: ProgressCardProps) -> Result<Self, ValidationError> {
        if props.lesson_number < 1 {
            return Err(ValidationError::new(
                "Número da lição deve ser maior ou igual a 1",
            ));
        }
        if props.previous_backspace_count < 0 {
            return Err(ValidationError::new(
                "Contagem anterior de backspaces não pode ser negativa",
            ));
        }
        if props.current_backspace_count < 0 {
            return Err(ValidationError::new(
                "Contagem atual de backspaces não pode ser negativa",
            ));
        }
        Ok(Self {
            id: props.id.unwrap_or_else(SessionId::generate),
            user_id: props.user_id,
            date: props.date,
            phase: props.phase,
            lesson_number: props.lesson_number,
            insecure_keys: props.insecure_keys,
            discomfort_reported: props.discomfort_reported,
            discomfort_detail: props.discomfort_detail,
            next_session_note: props.next_session_note,
            previous_backspace_count: props.previous_backspace_count,
            current_backspace_count: props.current_backspace_count,
        })
    }

    /// RN27 - cartão inicial de um usuário novo (ERGONOMICS_SETUP, lição 1,
    /// check-in ergonômico). Clock injetado.
    pub fn create_initial(user_id: SessionId, now: DateTime<Utc>) -> Result<Self, ValidationError> {
        Self::create(ProgressCardProps {
            id: None,
            user_id,
            date: now,
            phase: PedagogicalPhase::create("ERGONOMICS_SETUP")
                .expect("fase válida por construção"),
            lesson_number: 1,
            insecure_keys: vec![],
            discomfort_reported: false,
            discomfort_detail: None,
            next_session_note: "Iniciar check-in ergonômico e Lição 1 (asdfg)".to_string(),
            previous_backspace_count: 0,
            current_backspace_count: 0,
        })
    }

    /// RN26 - avanço de lição: novo cartão (novo id), contagem anterior recebe
    /// a atual. Clock injetado.
    pub fn advance_lesson(
        &self,
        next_lesson_number: i64,
        next_phase: PedagogicalPhase,
        backspace_count: i64,
        insecure_keys: Vec<String>,
        next_session_note: String,
        now: DateTime<Utc>,
    ) -> Result<Self, ValidationError> {
        Self::create(ProgressCardProps {
            id: Some(SessionId::generate()),
            user_id: self.user_id.clone(),
            date: now,
            phase: next_phase,
            lesson_number: next_lesson_number,
            insecure_keys,
            discomfort_reported: self.discomfort_reported,
            discomfort_detail: self.discomfort_detail.clone(),
            next_session_note,
            previous_backspace_count: self.current_backspace_count,
            current_backspace_count: backspace_count,
        })
    }

    /// RN29 - repetição da mesma lição: novo cartão (novo id), fase e número
    /// preservados. Clock injetado.
    pub fn repeat_lesson(
        &self,
        backspace_count: i64,
        insecure_keys: Vec<String>,
        discomfort_reported: bool,
        discomfort_detail: Option<String>,
        next_session_note: String,
        now: DateTime<Utc>,
    ) -> Result<Self, ValidationError> {
        Self::create(ProgressCardProps {
            id: Some(SessionId::generate()),
            user_id: self.user_id.clone(),
            date: now,
            phase: self.phase,
            lesson_number: self.lesson_number,
            insecure_keys,
            discomfort_reported,
            discomfort_detail,
            next_session_note,
            previous_backspace_count: self.current_backspace_count,
            current_backspace_count: backspace_count,
        })
    }

    /// RN26 - critério de avanço: (a) backspaces ≤ tentativa anterior,
    /// (b) sem desconforto, (c) não olha teclado.
    pub fn can_advance(&self, confirms_no_looking_at_keyboard: bool) -> bool {
        let condition_a = self.current_backspace_count <= self.previous_backspace_count;
        let condition_b = !self.discomfort_reported;
        let condition_c = confirms_no_looking_at_keyboard;
        condition_a && condition_b && condition_c
    }

    /// RN29 - deve variar exercício antes de repetir idêntico. Desconforto não
    /// entra aqui (a engine trata como `pause_discomfort`).
    pub fn should_vary_exercise(&self, confirms_no_looking_at_keyboard: bool) -> bool {
        let condition_a = self.current_backspace_count <= self.previous_backspace_count;
        let condition_c = confirms_no_looking_at_keyboard;
        !(condition_a && condition_c)
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    pub fn user_id(&self) -> &SessionId {
        &self.user_id
    }

    pub fn date(&self) -> DateTime<Utc> {
        self.date
    }

    pub fn phase(&self) -> PedagogicalPhase {
        self.phase
    }

    pub fn lesson_number(&self) -> i64 {
        self.lesson_number
    }

    pub fn insecure_keys(&self) -> &[String] {
        &self.insecure_keys
    }

    pub fn discomfort_reported(&self) -> bool {
        self.discomfort_reported
    }

    pub fn discomfort_detail(&self) -> Option<&str> {
        self.discomfort_detail.as_deref()
    }

    pub fn next_session_note(&self) -> &str {
        &self.next_session_note
    }

    pub fn previous_backspace_count(&self) -> i64 {
        self.previous_backspace_count
    }

    pub fn current_backspace_count(&self) -> i64 {
        self.current_backspace_count
    }

    pub fn equals(&self, other: &ProgressCard) -> bool {
        self.id.equals(other.id())
    }

    pub fn to_dto(&self) -> ProgressCardDto {
        ProgressCardDto {
            id: self.id.value().to_string(),
            user_id: self.user_id.value().to_string(),
            date: to_iso_string(self.date),
            phase: self.phase.value().to_string(),
            lesson_number: self.lesson_number,
            insecure_keys: self.insecure_keys.clone(),
            discomfort_reported: self.discomfort_reported,
            discomfort_detail: self.discomfort_detail.clone(),
            next_session_note: self.next_session_note.clone(),
            previous_backspace_count: self.previous_backspace_count,
            current_backspace_count: self.current_backspace_count,
        }
    }

    /// RN27 - formato "Cartão de Progresso" para colar na próxima sessão
    /// (Prompt §43-50 da referência). Data em UTC (ver desvio documentado no
    /// topo do módulo).
    pub fn to_progress_card_string(&self) -> String {
        let date = self.date.format("%d/%m/%Y").to_string();
        let keys = if self.insecure_keys.is_empty() {
            "nenhuma".to_string()
        } else {
            self.insecure_keys.join(", ")
        };
        let discomfort = if self.discomfort_reported {
            format!(
                "sim — {}",
                self.discomfort_detail
                    .as_deref()
                    .unwrap_or("não especificado")
            )
        } else {
            "não".to_string()
        };
        [
            format!("CARTÃO DE PROGRESSO — {date}"),
            format!(
                "Fase: {} | Lição: {}",
                self.phase.value(),
                self.lesson_number
            ),
            format!("Teclas ainda inseguras: {keys}"),
            format!("Desconforto relatado nesta sessão: {discomfort}"),
            format!(
                "Observação para a próxima sessão: {}",
                self.next_session_note
            ),
        ]
        .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn date_2024() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2024, 1, 15, 10, 0, 0).unwrap()
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn home_row() -> PedagogicalPhase {
        PedagogicalPhase::create("HOME_ROW").unwrap()
    }

    fn base_props() -> ProgressCardProps {
        ProgressCardProps {
            id: None,
            user_id: user_id(),
            date: date_2024(),
            phase: home_row(),
            lesson_number: 1,
            insecure_keys: vec!["f".to_string()],
            discomfort_reported: false,
            discomfort_detail: None,
            next_session_note: "Repetir tecla f".to_string(),
            previous_backspace_count: 10,
            current_backspace_count: 5,
        }
    }

    #[test]
    fn rn27_deve_criar_progress_card_inicial_com_ergonomics_setup() {
        let card = ProgressCard::create_initial(user_id(), now()).unwrap();
        assert!(card.user_id().equals(&user_id()));
        assert_eq!(card.phase().value(), "ERGONOMICS_SETUP");
        assert_eq!(card.lesson_number(), 1);
        assert!(card.insecure_keys().is_empty());
        assert!(!card.discomfort_reported());
        assert_eq!(card.previous_backspace_count(), 0);
        assert_eq!(card.current_backspace_count(), 0);
        assert!(card.next_session_note().contains("check-in ergonômico"));
    }

    #[test]
    fn rn27_deve_criar_progress_card_com_props_customizadas() {
        let mut props = base_props();
        props.phase = home_row();
        props.lesson_number = 3;
        props.insecure_keys = vec!["f".to_string(), "j".to_string()];
        props.previous_backspace_count = 5;
        props.current_backspace_count = 3;
        let card = ProgressCard::create(props).unwrap();
        assert_eq!(card.phase().value(), "HOME_ROW");
        assert_eq!(card.lesson_number(), 3);
        assert_eq!(card.insecure_keys(), ["f", "j"]);
        assert_eq!(card.previous_backspace_count(), 5);
        assert_eq!(card.current_backspace_count(), 3);
    }

    #[test]
    fn rn27_deve_lancar_erro_para_lesson_number_menor_que_1() {
        let mut props = base_props();
        props.lesson_number = 0;
        assert_eq!(
            ProgressCard::create(props).unwrap_err().to_string(),
            "Número da lição deve ser maior ou igual a 1"
        );
    }

    #[test]
    fn rn27_deve_lancar_erro_para_backspace_count_negativo() {
        let mut props = base_props();
        props.previous_backspace_count = -1;
        assert_eq!(
            ProgressCard::create(props).unwrap_err().to_string(),
            "Contagem anterior de backspaces não pode ser negativa"
        );

        let mut props = base_props();
        props.current_backspace_count = -1;
        assert_eq!(
            ProgressCard::create(props).unwrap_err().to_string(),
            "Contagem atual de backspaces não pode ser negativa"
        );
    }

    #[test]
    fn rn26_advance_lesson_cria_novo_card_com_licao_avancada() {
        let base = ProgressCard::create(base_props()).unwrap();
        let new_card = base
            .advance_lesson(
                2,
                home_row(),
                3,
                vec!["j".to_string()],
                "Praticar tecla j".to_string(),
                now(),
            )
            .unwrap();

        assert_eq!(new_card.lesson_number(), 2);
        assert_eq!(new_card.phase().value(), "HOME_ROW");
        assert_eq!(new_card.previous_backspace_count(), 5);
        assert_eq!(new_card.current_backspace_count(), 3);
        assert_eq!(new_card.insecure_keys(), ["j"]);
        assert_eq!(new_card.next_session_note(), "Praticar tecla j");
        assert!(!new_card.id().equals(base.id())); // novo id
    }

    #[test]
    fn rn29_repeat_lesson_cria_novo_card_repetindo_mesma_licao() {
        let base = ProgressCard::create(base_props()).unwrap();
        let new_card = base
            .repeat_lesson(
                7,
                vec!["f".to_string(), "j".to_string()],
                false,
                None,
                "Variar exercício da tecla f".to_string(),
                now(),
            )
            .unwrap();

        assert_eq!(new_card.lesson_number(), 1);
        assert_eq!(new_card.previous_backspace_count(), 5);
        assert_eq!(new_card.current_backspace_count(), 7);
        assert_eq!(new_card.insecure_keys(), ["f", "j"]);
        assert_eq!(new_card.next_session_note(), "Variar exercício da tecla f");
    }

    #[test]
    fn rn29_repeat_lesson_deve_registrar_desconforto() {
        let base = ProgressCard::create(base_props()).unwrap();
        let new_card = base
            .repeat_lesson(
                5,
                vec!["f".to_string()],
                true,
                Some("Dor no pulso direito".to_string()),
                "Pausar e alongar".to_string(),
                now(),
            )
            .unwrap();
        assert!(new_card.discomfort_reported());
        assert_eq!(new_card.discomfort_detail(), Some("Dor no pulso direito"));
    }

    #[test]
    fn rn26_can_advance_todas_as_tres_condicoes() {
        // (a) backspaces ≤ anteriores, (b) sem desconforto, (c) não olha teclado.
        let ok = ProgressCard::create(base_props()).unwrap();
        assert!(ok.can_advance(true));

        let mut p = base_props();
        p.previous_backspace_count = 5;
        p.current_backspace_count = 10;
        assert!(!ProgressCard::create(p).unwrap().can_advance(true)); // A falha

        let mut p = base_props();
        p.discomfort_reported = true;
        p.discomfort_detail = Some("Dor no punho".to_string());
        assert!(!ProgressCard::create(p).unwrap().can_advance(true)); // B falha

        assert!(!ok.can_advance(false)); // C falha

        let mut p = base_props();
        p.previous_backspace_count = 5;
        p.current_backspace_count = 5;
        assert!(ProgressCard::create(p).unwrap().can_advance(true)); // A: ≤
    }

    #[test]
    fn rn29_should_vary_exercise() {
        // Todas condições ok → não varia.
        let ok = ProgressCard::create(base_props()).unwrap();
        assert!(!ok.should_vary_exercise(true));

        // Backspaces aumentaram → varia.
        let mut p = base_props();
        p.previous_backspace_count = 5;
        p.current_backspace_count = 10;
        assert!(ProgressCard::create(p).unwrap().should_vary_exercise(true));

        // Olha teclado → varia (A passa, C falha).
        assert!(ok.should_vary_exercise(false));

        // Desconforto não afeta shouldVaryExercise (engine trata como pause).
        let mut p = base_props();
        p.discomfort_reported = true;
        p.discomfort_detail = Some("Dor".to_string());
        p.previous_backspace_count = 5;
        p.current_backspace_count = 10;
        assert!(ProgressCard::create(p).unwrap().should_vary_exercise(true));
    }

    #[test]
    fn rn27_progress_card_string_sem_teclas_inseguras() {
        let card = ProgressCard::create(base_props()).unwrap();
        let s = card.to_progress_card_string();
        assert!(s.contains("CARTÃO DE PROGRESSO — 15/01/2024"));
        assert!(s.contains("Fase: HOME_ROW | Lição: 1"));
        assert!(s.contains("Teclas ainda inseguras: f"));
        assert!(s.contains("Desconforto relatado nesta sessão: não"));
        assert!(s.contains("Observação para a próxima sessão: Repetir tecla f"));
    }

    #[test]
    fn rn27_progress_card_string_com_teclas_inseguras_e_desconforto() {
        let mut props = base_props();
        props.phase = PedagogicalPhase::create("ACCENTUATION").unwrap();
        props.lesson_number = 5;
        props.insecure_keys = vec!["á".to_string(), "ç".to_string()];
        props.discomfort_reported = true;
        props.discomfort_detail = Some("Formigamento no dedo mínimo".to_string());
        let card = ProgressCard::create(props).unwrap();
        let s = card.to_progress_card_string();
        assert!(s.contains("Teclas ainda inseguras: á, ç"));
        assert!(s.contains("Desconforto relatado nesta sessão: sim — Formigamento no dedo mínimo"));
    }

    #[test]
    fn rn27_progress_card_string_sem_insecure_keys_e_sem_detalhe() {
        let mut props = base_props();
        props.insecure_keys = vec![];
        props.discomfort_reported = true;
        props.discomfort_detail = None;
        let card = ProgressCard::create(props).unwrap();
        let s = card.to_progress_card_string();
        assert!(s.contains("Teclas ainda inseguras: nenhuma"));
        assert!(s.contains("Desconforto relatado nesta sessão: sim — não especificado"));
    }

    #[test]
    fn rn27_to_dto_retorna_dados_corretos() {
        let card = ProgressCard::create(base_props()).unwrap();
        let json = serde_json::to_value(card.to_dto()).unwrap();
        assert_eq!(json["userId"], user_id().value());
        assert_eq!(json["phase"], "HOME_ROW");
        assert_eq!(json["lessonNumber"], 1);
        assert_eq!(json["insecureKeys"], serde_json::json!(["f"]));
        assert_eq!(json["discomfortReported"], false);
        assert!(json["discomfortDetail"].is_null());
        assert_eq!(json["previousBackspaceCount"], 10);
        assert_eq!(json["currentBackspaceCount"], 5);
        assert_eq!(json["date"], "2024-01-15T10:00:00.000Z");
    }
}
