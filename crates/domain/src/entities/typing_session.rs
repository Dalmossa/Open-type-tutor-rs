//! Entidade TypingSession — port de `src/domain/entities/TypingSession.ts`.
//!
//! PRD §9/§10: máquina de estados da sessão de digitação, imutável.
//! Transições válidas (tabela da referência):
//! `IDLE→RUNNING`, `RUNNING→{PAUSED,COMPLETED,ABANDONED}`,
//! `PAUSED→{RUNNING,COMPLETED,ABANDONED}`, terminais não saem de si.
//!
//! RN14: `complete` em sessão COMPLETED é idempotente (devolve a sessão com as
//! métricas existentes, sem erro).
//!
//! ADR-029 item 1: o clock é injetado (`now`) — na referência, `transitionTo`
//! lê `new Date()` internamente; produção passa `Utc::now()`, testes passam
//! clock fixo (a referência só conseguia testar "não-negativo"; com clock
//! injetado os cálculos de duração ficam travados exatos).

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::errors::ValidationError;
use crate::value_objects::{Layout, SessionId};

use super::{KeystrokeEvent, SessionMetrics};

/// Estado da sessão (valores de wire idênticos aos da referência).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
pub enum SessionState {
    #[default]
    #[serde(rename = "IDLE")]
    Idle,
    #[serde(rename = "RUNNING")]
    Running,
    #[serde(rename = "PAUSED")]
    Paused,
    #[serde(rename = "COMPLETED")]
    Completed,
    #[serde(rename = "ABANDONED")]
    Abandoned,
}

impl SessionState {
    /// Tabela `VALID_TRANSITIONS` da referência: terminais não saem de si.
    fn allows(&self, next: SessionState) -> bool {
        matches!(
            (self, next),
            (Self::Idle, Self::Running)
                | (Self::Running, Self::Paused)
                | (Self::Running, Self::Completed)
                | (Self::Running, Self::Abandoned)
                | (Self::Paused, Self::Running)
                | (Self::Paused, Self::Completed)
                | (Self::Paused, Self::Abandoned)
        )
    }
}

/// Props completas para reconstrução (repositório/banco) — espelho de
/// `TypingSessionProps` da referência (inclui estado interno de pausa).
#[derive(Debug, Clone)]
pub struct TypingSessionProps {
    pub id: SessionId,
    pub user_id: SessionId,
    pub lesson_id: SessionId,
    pub layout: Layout,
    pub state: SessionState,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub active_duration_ms: i64,
    pub metrics: Option<SessionMetrics>,
    pub keystrokes: Vec<KeystrokeEvent>,
    pub paused_at: Option<DateTime<Utc>>,
    pub total_paused_duration_ms: i64,
}

/// Parâmetros de criação — só o essencial; o resto nasce zerado/IDLE
/// (espelho do `create` da referência, que omite id/state/datas/métricas).
#[derive(Debug, Clone)]
pub struct CreateTypingSessionProps {
    pub user_id: SessionId,
    pub lesson_id: SessionId,
    pub layout: Layout,
}

/// Sessão de digitação. Imutável — mutadores devolvem novas instâncias.
#[derive(Debug, Clone)]
pub struct TypingSession {
    id: SessionId,
    user_id: SessionId,
    lesson_id: SessionId,
    layout: Layout,
    state: SessionState,
    started_at: Option<DateTime<Utc>>,
    completed_at: Option<DateTime<Utc>>,
    active_duration_ms: i64,
    metrics: Option<SessionMetrics>,
    keystrokes: Vec<KeystrokeEvent>,
    paused_at: Option<DateTime<Utc>>,
    total_paused_duration_ms: i64,
}

impl TypingSession {
    /// Cria sessão IDLE. Em Rust os VOs já chegam validados (o `instanceof`
    /// da referência é garantido pelo tipo), então não há caminho de falha.
    pub fn create(props: CreateTypingSessionProps) -> Self {
        Self {
            id: SessionId::generate(),
            user_id: props.user_id,
            lesson_id: props.lesson_id,
            layout: props.layout,
            state: SessionState::Idle,
            started_at: None,
            completed_at: None,
            active_duration_ms: 0,
            metrics: None,
            keystrokes: Vec::new(),
            paused_at: None,
            total_paused_duration_ms: 0,
        }
    }

    /// Reidrata uma sessão vinda do storage (F3). Valida a duração (o estado
    /// inválido é impossível: `SessionState` é enum fechado).
    pub fn reconstruct(props: TypingSessionProps) -> Result<Self, ValidationError> {
        if props.active_duration_ms < 0 {
            return Err(ValidationError::new(
                "Active duration não pode ser negativo",
            ));
        }
        Ok(Self {
            id: props.id,
            user_id: props.user_id,
            lesson_id: props.lesson_id,
            layout: props.layout,
            state: props.state,
            started_at: props.started_at,
            completed_at: props.completed_at,
            active_duration_ms: props.active_duration_ms,
            metrics: props.metrics,
            keystrokes: props.keystrokes,
            paused_at: props.paused_at,
            total_paused_duration_ms: props.total_paused_duration_ms,
        })
    }

    /// PRD §9.2 - IDLE → RUNNING (marcando o início).
    pub fn start(&self, now: DateTime<Utc>) -> Result<Self, ValidationError> {
        if self.state != SessionState::Idle {
            return Err(ValidationError::new("Transição inválida"));
        }
        self.transition_to(SessionState::Running, now)
    }

    /// PRD §9.2 - RUNNING → PAUSED (marcando o instante da pausa).
    pub fn pause(&self, now: DateTime<Utc>) -> Result<Self, ValidationError> {
        if self.state != SessionState::Running {
            return Err(ValidationError::new("Transição inválida"));
        }
        self.transition_to(SessionState::Paused, now)
    }

    /// PRD §9.2 - PAUSED → RUNNING (acumulando a duração da pausa).
    pub fn resume(&self, now: DateTime<Utc>) -> Result<Self, ValidationError> {
        if self.state != SessionState::Paused {
            return Err(ValidationError::new("Transição inválida"));
        }
        self.transition_to(SessionState::Running, now)
    }

    /// PRD §9.2 - RUNNING/PAUSED → COMPLETED, gravando as métricas.
    /// RN14 - idempotência: sessão já COMPLETED devolve a si mesma (mesmas
    /// métricas), sem erro e sem reprocessar.
    pub fn complete(
        &self,
        metrics: SessionMetrics,
        now: DateTime<Utc>,
    ) -> Result<Self, ValidationError> {
        if self.state == SessionState::Completed {
            // RN14 - Idempotent: return same session with existing metrics
            return Ok(self.clone());
        }
        if self.state != SessionState::Running && self.state != SessionState::Paused {
            return Err(ValidationError::new("Transição inválida"));
        }
        let new_session = self.transition_to(SessionState::Completed, now)?;
        Ok(Self {
            metrics: Some(metrics),
            ..new_session
        })
    }

    /// PRD §9.2 - RUNNING/PAUSED → ABANDONED.
    pub fn abandon(&self, now: DateTime<Utc>) -> Result<Self, ValidationError> {
        if self.state != SessionState::Running && self.state != SessionState::Paused {
            return Err(ValidationError::new("Transição inválida"));
        }
        self.transition_to(SessionState::Abandoned, now)
    }

    /// PRD §12 - substitui as métricas (só em sessão COMPLETED).
    pub fn set_metrics(&self, metrics: SessionMetrics) -> Result<Self, ValidationError> {
        if self.state != SessionState::Completed {
            return Err(ValidationError::new(
                "Métricas só podem ser definidas em sessão COMPLETED",
            ));
        }
        Ok(Self {
            metrics: Some(metrics),
            ..self.clone()
        })
    }

    /// Anexa um evento de tecla (só em RUNNING).
    pub fn add_keystroke(&self, keystroke: KeystrokeEvent) -> Result<Self, ValidationError> {
        if self.state != SessionState::Running {
            return Err(ValidationError::new("Sessão não está em andamento"));
        }
        let mut keystrokes = self.keystrokes.clone();
        keystrokes.push(keystroke);
        Ok(Self {
            keystrokes,
            ..self.clone()
        })
    }

    /// Anexa eventos em lote (RUNNING ou PAUSED — a UI pode enviar o lote da
    /// pausa junto com a retomada).
    pub fn record_keystrokes(
        &self,
        keystrokes: Vec<KeystrokeEvent>,
    ) -> Result<Self, ValidationError> {
        if self.state != SessionState::Running && self.state != SessionState::Paused {
            return Err(ValidationError::new("Sessão não está em andamento"));
        }
        let mut all = self.keystrokes.clone();
        all.extend(keystrokes);
        Ok(Self {
            keystrokes: all,
            ..self.clone()
        })
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    pub fn user_id(&self) -> &SessionId {
        &self.user_id
    }

    pub fn lesson_id(&self) -> &SessionId {
        &self.lesson_id
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    pub fn started_at(&self) -> Option<DateTime<Utc>> {
        self.started_at
    }

    pub fn completed_at(&self) -> Option<DateTime<Utc>> {
        self.completed_at
    }

    pub fn active_duration_ms(&self) -> i64 {
        self.active_duration_ms
    }

    pub fn metrics(&self) -> Option<&SessionMetrics> {
        self.metrics.as_ref()
    }

    pub fn keystrokes(&self) -> &[KeystrokeEvent] {
        &self.keystrokes
    }

    pub fn paused_at(&self) -> Option<DateTime<Utc>> {
        self.paused_at
    }

    pub fn total_paused_duration_ms(&self) -> i64 {
        self.total_paused_duration_ms
    }

    pub fn equals(&self, other: &TypingSession) -> bool {
        self.id.equals(other.id())
    }

    /// Espelho de `toJSON()` da referência (props completas, com os VOs —
    /// uso interno/repositório; o wire é dos DTOs da camada application).
    pub fn to_props(&self) -> TypingSessionProps {
        TypingSessionProps {
            id: self.id.clone(),
            user_id: self.user_id.clone(),
            lesson_id: self.lesson_id.clone(),
            layout: self.layout,
            state: self.state,
            started_at: self.started_at,
            completed_at: self.completed_at,
            active_duration_ms: self.active_duration_ms,
            metrics: self.metrics.clone(),
            keystrokes: self.keystrokes.clone(),
            paused_at: self.paused_at,
            total_paused_duration_ms: self.total_paused_duration_ms,
        }
    }

    /// Núcleo da máquina de estados — porta o `transitionTo` da referência,
    /// inclusive a fórmula peculiar de PAUSED→{COMPLETED,ABANDONED}: a pausa
    /// atual entra em `total_paused_duration_ms`, mas `active_duration` é
    /// calculada sem ela (a sessão "terminou" no instante `paused_at`).
    fn transition_to(
        &self,
        new_state: SessionState,
        now: DateTime<Utc>,
    ) -> Result<Self, ValidationError> {
        if !self.state.allows(new_state) {
            return Err(ValidationError::new("Transição inválida"));
        }

        let mut started_at = self.started_at;
        let mut completed_at = self.completed_at;
        let mut active_duration_ms = self.active_duration_ms;
        let mut paused_at = self.paused_at;
        let mut total_paused_duration_ms = self.total_paused_duration_ms;

        match new_state {
            SessionState::Running => {
                if self.state == SessionState::Idle {
                    started_at = Some(now);
                } else if let Some(paused) =
                    paused_at.filter(|_| self.state == SessionState::Paused)
                {
                    // Add paused duration to total
                    total_paused_duration_ms += (now - paused).num_milliseconds();
                    paused_at = None;
                }
            }
            SessionState::Paused => {
                if self.state == SessionState::Running {
                    paused_at = Some(now);
                }
            }
            SessionState::Completed | SessionState::Abandoned => {
                let started = started_at.unwrap_or(now);
                if self.state == SessionState::Running {
                    active_duration_ms =
                        (now - started).num_milliseconds() - total_paused_duration_ms;
                } else if let Some(paused) =
                    paused_at.filter(|_| self.state == SessionState::Paused)
                {
                    let current_pause_ms = (now - paused).num_milliseconds();
                    total_paused_duration_ms += current_pause_ms;
                    active_duration_ms = (paused - started).num_milliseconds()
                        - (total_paused_duration_ms - current_pause_ms);
                    paused_at = None;
                }
                completed_at = Some(now);
            }
            SessionState::Idle => {
                // Tabela da referência não permite transição para IDLE.
                return Err(ValidationError::new("Transição inválida"));
            }
        }

        Ok(Self {
            id: self.id.clone(),
            user_id: self.user_id.clone(),
            lesson_id: self.lesson_id.clone(),
            layout: self.layout,
            state: new_state,
            started_at,
            completed_at,
            active_duration_ms: active_duration_ms.max(0),
            metrics: self.metrics.clone(),
            keystrokes: self.keystrokes.clone(),
            paused_at,
            total_paused_duration_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::KeystrokeEventProps;
    use chrono::TimeZone;

    fn t(seconds: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, seconds).unwrap()
    }

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn lesson_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440001").unwrap()
    }

    fn new_session() -> TypingSession {
        TypingSession::create(CreateTypingSessionProps {
            user_id: user_id(),
            lesson_id: lesson_id(),
            layout: Layout::create("ABNT2").unwrap(),
        })
    }

    fn mock_metrics() -> SessionMetrics {
        SessionMetrics::create(crate::entities::SessionMetricsProps {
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
        })
        .unwrap()
    }

    fn correct_keystroke(timestamp_ms: i64) -> KeystrokeEvent {
        KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: "a".to_string(),
            typed_key: Some("a".to_string()),
            physical_key: "KeyA".to_string(),
            logical_key: "a".to_string(),
            event_type: crate::entities::EventType::Correct,
            timestamp_ms,
            latency_ms: Some(150),
            composed_character: None,
        })
        .unwrap()
    }

    #[test]
    fn deve_criar_sessao_no_estado_idle() {
        // PRD §9 - Estados da sessão
        let session = new_session();
        assert_eq!(session.state(), SessionState::Idle);
        assert!(session.started_at().is_none());
        assert!(session.completed_at().is_none());
        assert_eq!(session.active_duration_ms(), 0);
        assert!(session.keystrokes().is_empty());
        assert!(session.metrics().is_none());
    }

    #[test]
    fn prd92_transicoes_validas() {
        // IDLE -> RUNNING (start)
        let session = new_session().start(t(0)).unwrap();
        assert_eq!(session.state(), SessionState::Running);
        assert_eq!(session.started_at(), Some(t(0)));

        // RUNNING -> PAUSED (pause)
        let paused = session.pause(t(10)).unwrap();
        assert_eq!(paused.state(), SessionState::Paused);

        // PAUSED -> RUNNING (resume)
        let resumed = paused.resume(t(15)).unwrap();
        assert_eq!(resumed.state(), SessionState::Running);
        assert_eq!(resumed.total_paused_duration_ms(), 5_000);
        assert!(resumed.paused_at().is_none());

        // RUNNING -> COMPLETED (complete)
        let completed = resumed.complete(mock_metrics(), t(20)).unwrap();
        assert_eq!(completed.state(), SessionState::Completed);
        assert_eq!(completed.completed_at(), Some(t(20)));
        assert!(completed.metrics().is_some());

        // PRD §10 - duração ativa com pausas: 20s de relógio - 5s de pausa = 15s.
        // (A referência não consegue testar isto — clock de parede; aqui fica
        // travado exato, conforme ADR-029 item 1.)
        assert_eq!(completed.active_duration_ms(), 15_000);

        // RUNNING -> ABANDONED (abandon)
        let abandoned = new_session().start(t(0)).unwrap().abandon(t(5)).unwrap();
        assert_eq!(abandoned.state(), SessionState::Abandoned);
        assert_eq!(abandoned.completed_at(), Some(t(5)));

        // PAUSED -> ABANDONED (abandon)
        let abandoned_paused = new_session()
            .start(t(0))
            .unwrap()
            .pause(t(10))
            .unwrap()
            .abandon(t(20))
            .unwrap();
        assert_eq!(abandoned_paused.state(), SessionState::Abandoned);

        // PAUSED -> COMPLETED (complete)
        let completed_paused = new_session()
            .start(t(0))
            .unwrap()
            .pause(t(10))
            .unwrap()
            .complete(mock_metrics(), t(30))
            .unwrap();
        assert_eq!(completed_paused.state(), SessionState::Completed);
        // Fórmula peculiar da referência (ramo PAUSED→COMPLETED): a pausa
        // atual (30-10=20s) entra em total_paused (0+20=20s), mas
        // active_duration exclui a pausa atual:
        // (paused - started) - total_paused_anterior = 10s - 0 = 10s.
        assert_eq!(completed_paused.active_duration_ms(), 10_000);
        assert_eq!(completed_paused.total_paused_duration_ms(), 20_000);
    }

    #[test]
    fn prd92_transicoes_invalidas() {
        let running = new_session().start(t(0)).unwrap();

        // start em RUNNING
        assert_eq!(
            running.start(t(1)).unwrap_err().to_string(),
            "Transição inválida"
        );
        // pause em IDLE
        assert_eq!(
            new_session().pause(t(0)).unwrap_err().to_string(),
            "Transição inválida"
        );
        // resume em RUNNING
        assert_eq!(
            running.resume(t(1)).unwrap_err().to_string(),
            "Transição inválida"
        );
        // complete em IDLE
        assert_eq!(
            new_session()
                .complete(mock_metrics(), t(0))
                .unwrap_err()
                .to_string(),
            "Transição inválida"
        );

        // abandon em COMPLETED
        let completed = running.clone().complete(mock_metrics(), t(5)).unwrap();
        assert_eq!(
            completed.abandon(t(6)).unwrap_err().to_string(),
            "Transição inválida"
        );

        // Nenhuma transição sai de ABANDONED
        let abandoned = running.clone().abandon(t(2)).unwrap();
        assert!(abandoned.pause(t(3)).is_err());
        assert!(abandoned.resume(t(3)).is_err());
        assert!(abandoned.complete(mock_metrics(), t(3)).is_err());
    }

    #[test]
    fn rn14_complete_em_sessao_completed_e_idempotente() {
        // RN14 - complete em sessão COMPLETED devolve as métricas existentes
        // (as novas métricas passadas são descartadas), sem erro.
        let session = new_session().start(t(0)).unwrap();
        let first = mock_metrics();
        let completed = session.complete(first.clone(), t(5)).unwrap();

        let second_complete = completed.complete(mock_metrics(), t(50)).unwrap();
        assert_eq!(second_complete.metrics(), Some(&first));
        assert_eq!(second_complete.completed_at(), Some(t(5))); // não reprocessa
        assert_eq!(
            second_complete.active_duration_ms(),
            completed.active_duration_ms()
        );
    }

    #[test]
    fn prd12_set_metrics_somente_em_completed() {
        let session = new_session().start(t(0)).unwrap();
        let completed = session.complete(mock_metrics(), t(5)).unwrap();

        let real = mock_metrics();
        let with_metrics = completed.set_metrics(real.clone()).unwrap();
        assert_eq!(with_metrics.state(), SessionState::Completed);
        assert_eq!(with_metrics.metrics(), Some(&real));

        // Em sessão não COMPLETED falha.
        let err = session.set_metrics(mock_metrics()).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Métricas só podem ser definidas em sessão COMPLETED"
        );
    }

    #[test]
    fn keystrokes_somente_em_running_ou_paused() {
        // Adicionar durante RUNNING.
        let running = new_session().start(t(0)).unwrap();
        let with_one = running.add_keystroke(correct_keystroke(1000)).unwrap();
        assert_eq!(with_one.keystrokes().len(), 1);

        // IDLE recusa.
        let err = new_session()
            .add_keystroke(correct_keystroke(1000))
            .unwrap_err();
        assert_eq!(err.to_string(), "Sessão não está em andamento");

        // recordKeystrokes anexa em lote (RUNNING), preservando a ordem.
        let first = correct_keystroke(1000);
        let second = correct_keystroke(1100);
        let with_two = running.record_keystrokes(vec![first, second]).unwrap();
        assert_eq!(with_two.keystrokes().len(), 2);
        assert_eq!(with_two.keystrokes()[0].timestamp_ms(), 1000);
        assert_eq!(with_two.keystrokes()[1].timestamp_ms(), 1100);

        // PAUSED também aceita lote.
        let paused = running.pause(t(1)).unwrap();
        let paused_with = paused
            .record_keystrokes(vec![correct_keystroke(1200)])
            .unwrap();
        assert_eq!(paused_with.state(), SessionState::Paused);
        assert_eq!(paused_with.keystrokes().len(), 1);

        // Fora de RUNNING/PAUSED falha.
        assert!(
            new_session()
                .record_keystrokes(vec![correct_keystroke(1000)])
                .is_err()
        );
    }

    #[test]
    fn prd10_active_duration_nunca_negativo() {
        // A referência só conseguia testar "não-negativo" (clock de parede);
        // com clock injetado o cálculo exato fica travado no teste de
        // transições. Aqui, o piso do Math.max(0, …): sessão reconstruída com
        // started_at ausente não pode gerar duração negativa.
        let session = new_session().start(t(0)).unwrap().pause(t(5)).unwrap();
        let completed = session.complete(mock_metrics(), t(3)).unwrap(); // now < paused_at
        assert!(completed.active_duration_ms() >= 0);
    }

    #[test]
    fn equals_compara_pelo_id() {
        let a = new_session();
        let b = new_session();
        assert!(!a.equals(&b));
    }

    #[test]
    fn reconstruct_restaura_sessao_completa() {
        let session = new_session().start(t(0)).unwrap();
        let session = session
            .record_keystrokes(vec![correct_keystroke(1000), correct_keystroke(1100)])
            .unwrap();
        let session = session.complete(mock_metrics(), t(5)).unwrap();
        let session = session.set_metrics(mock_metrics()).unwrap();

        let restored = TypingSession::reconstruct(session.to_props()).unwrap();

        assert_eq!(restored.state(), SessionState::Completed);
        assert!(restored.id().equals(session.id()));
        assert!(restored.user_id().equals(session.user_id()));
        assert!(restored.lesson_id().equals(session.lesson_id()));
        assert!(restored.layout().equals(&session.layout()));
        assert_eq!(restored.keystrokes().len(), 2);
        assert_eq!(
            restored.metrics().map(|m| m.net_wpm()),
            session.metrics().map(|m| m.net_wpm())
        );
        assert!(restored.completed_at().is_some());
        assert_eq!(restored.to_props().state, session.to_props().state);
        assert_eq!(
            restored.total_paused_duration_ms(),
            session.total_paused_duration_ms()
        );
    }

    #[test]
    fn reconstruct_rejeita_duracao_negativa() {
        // O "estado inválido" da referência é impossível em Rust (enum fechado);
        // a duração negativa continua sendo validada.
        let mut props = new_session().to_props();
        props.active_duration_ms = -1;
        assert_eq!(
            TypingSession::reconstruct(props).unwrap_err().to_string(),
            "Active duration não pode ser negativo"
        );
    }
}
