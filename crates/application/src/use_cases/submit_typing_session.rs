//! SubmitTypingSession — port de
//! `src/application/use-cases/SubmitTypingSession.ts`.
//!
//! O coração do sistema: submissão da sessão com eventos de tecla.
//! - RN14: idempotente — sessão COMPLETED devolve o resultado cacheado, sem
//!   reprocessar;
//! - RN13: ABANDONED jamais produz atualização de desempenho/progresso;
//! - RN35/RN37: agregado diário no dia calendário local do usuário (fuso do
//!   perfil, default America/Sao_Paulo), pulando dados insuficientes (RN22);
//! - RN09/RN10 + ADR-020: desempenho por tecla com baseline de mastery antes
//!   da sessão e timeline de transições somente quando o estado muda;
//! - RN33/RN34: pacing (acumula prática ativa; registra lição para macro-pausa
//!   após o progresso avançar).
//!
//!quirk de paridade preservado: a referência calcula as métricas **duas vezes**
//! (uma em `sessionWithEvents`, com duração 0, só para satisfazer `complete`;
//! outra em `completedSession`, com a duração real, que é a resposta). O port
//! reproduz as duas chamadas na mesma ordem.
//!
//! 9 dependências ⇒ objeto de deps (mesma razão do `ConfirmPasswordResetDeps`
//! da referência: assinatura posicional estouraria o limite de parâmetros e o
//! objeto nomeia as dependências).

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::entities::{
    DailyMetricsAggregate, DailyMetricsAggregateProps, KeyAttempt, KeyMasteryTransition,
    KeyMasteryTransitionProps, KeyPerformance, KeyPerformanceProps, MasteryState,
    PracticePacingState, PracticePacingStateProps, Progress, ProgressProps, SessionMetrics,
    SessionState, TypingSession,
};
use domain::errors::DomainError;
use domain::repositories::{
    AdminSettingsRepository, DailyMetricsAggregateRepository, KeyMasteryTransitionRepository,
    KeyPerformanceRepository, LessonRepository, PracticePacingRepository, ProgressRepository,
    TypingSessionRepository, UserProfileRepository,
};
use domain::services::{MetricsEngine, ProgressionEngine};
use domain::value_objects::{SessionId, Timezone};

use crate::dtos::session::{
    KeystrokeEventInput, SessionMetricsWire, SubmitTypingSessionDto, SubmitTypingSessionResponse,
};
use crate::error::UseCaseError;
use crate::services::assert_session_owner;

/// Dependências do caso de uso (9 repositórios — ver nota do módulo).
pub struct SubmitTypingSessionDeps {
    pub session_repository: Arc<dyn TypingSessionRepository>,
    pub key_performance_repository: Arc<dyn KeyPerformanceRepository>,
    pub progress_repository: Arc<dyn ProgressRepository>,
    pub lesson_repository: Arc<dyn LessonRepository>,
    pub pacing_repository: Arc<dyn PracticePacingRepository>,
    pub aggregate_repository: Arc<dyn DailyMetricsAggregateRepository>,
    pub user_profile_repository: Arc<dyn UserProfileRepository>,
    pub mastery_transition_repository: Arc<dyn KeyMasteryTransitionRepository>,
    pub admin_settings_repository: Arc<dyn AdminSettingsRepository>,
}

pub struct SubmitTypingSession {
    session_repository: Arc<dyn TypingSessionRepository>,
    key_performance_repository: Arc<dyn KeyPerformanceRepository>,
    progress_repository: Arc<dyn ProgressRepository>,
    lesson_repository: Arc<dyn LessonRepository>,
    pacing_repository: Arc<dyn PracticePacingRepository>,
    aggregate_repository: Arc<dyn DailyMetricsAggregateRepository>,
    user_profile_repository: Arc<dyn UserProfileRepository>,
    mastery_transition_repository: Arc<dyn KeyMasteryTransitionRepository>,
    admin_settings_repository: Arc<dyn AdminSettingsRepository>,
}

impl SubmitTypingSession {
    pub fn new(deps: SubmitTypingSessionDeps) -> Self {
        Self {
            session_repository: deps.session_repository,
            key_performance_repository: deps.key_performance_repository,
            progress_repository: deps.progress_repository,
            lesson_repository: deps.lesson_repository,
            pacing_repository: deps.pacing_repository,
            aggregate_repository: deps.aggregate_repository,
            user_profile_repository: deps.user_profile_repository,
            mastery_transition_repository: deps.mastery_transition_repository,
            admin_settings_repository: deps.admin_settings_repository,
        }
    }

    pub fn execute(
        &self,
        dto: &SubmitTypingSessionDto,
        now: DateTime<Utc>,
    ) -> Result<SubmitTypingSessionResponse, UseCaseError> {
        let session_id = SessionId::parse(&dto.session_id).map_err(UseCaseError::Validation)?;
        let session = self
            .session_repository
            .find_by_id(&session_id)
            .map_err(UseCaseError::Storage)?
            .ok_or_else(|| {
                UseCaseError::Domain(DomainError::SessionNotFound(
                    "Sessão não encontrada".to_string(),
                ))
            })?;

        let auth_user_id = SessionId::parse(&dto.user_id).map_err(UseCaseError::Validation)?;
        assert_session_owner(&session, &auth_user_id)?;

        // RN14 - Submit idempotente: sessão COMPLETED retorna resultado
        // cacheado, sem reprocessar.
        if session.state() == SessionState::Completed {
            return self.to_response(&session);
        }

        // RN13 - Sessões ABANDONED jamais produzem atualização de
        // desempenho/progresso.
        if session.state() == SessionState::Abandoned {
            return Err(UseCaseError::Domain(DomainError::InvalidSessionTransition(
                "Sessão abandonada não pode ser submetida".to_string(),
            )));
        }

        let events = dto
            .keystrokes
            .iter()
            .map(parse_keystroke)
            .collect::<Result<Vec<_>, _>>()?;
        let session_with_events = session
            .record_keystrokes(events)
            .map_err(UseCaseError::Validation)?;

        // quirk de paridade (ver nota do módulo): métricas com duração 0 para
        // completar, depois as métricas reais para a resposta.
        let completed_session = session_with_events
            .complete(
                MetricsEngine::calculate(&session_with_events).map_err(UseCaseError::Validation)?,
                now,
            )
            .map_err(UseCaseError::Validation)?;
        let metrics =
            MetricsEngine::calculate(&completed_session).map_err(UseCaseError::Validation)?;
        let finalized_session = completed_session
            .set_metrics(metrics.clone())
            .map_err(UseCaseError::Validation)?;

        let local_date = self.resolve_local_date(session.user_id(), now)?;
        self.apply_keystroke_performance(&session_with_events, &local_date, now)?;
        self.advance_progress(&session_with_events, now)?;

        self.session_repository
            .save(&finalized_session)
            .map_err(UseCaseError::Storage)?;

        // Admin settings efetivos para o pacing (undefined ⇒ defaults).
        let pacing_params = self
            .admin_settings_repository
            .find()
            .map_err(UseCaseError::Storage)?
            .map(|settings| settings.get_effective_params())
            .unwrap_or_else(domain::entities::default_pacing_params);

        // RN33 - acumula a prática ativa da sessão concluída apenas na primeira
        // conclusão (RN14). ABANDONED jamais chega aqui (RN13).
        let pacing = self
            .pacing_repository
            .find_by_user_id(session.user_id())
            .map_err(UseCaseError::Storage)?
            .unwrap_or_else(|| default_pacing_for(session.user_id()));
        let pacing_updated = pacing
            .record_completed_session(metrics.active_duration_ms(), now, &pacing_params)
            .map_err(UseCaseError::Validation)?;
        self.pacing_repository
            .save(&pacing_updated)
            .map_err(UseCaseError::Storage)?;

        // RN34 - registra lição completada para macro-pacing (após o progresso
        // avançar). A referência re-busca o pacing após o save anterior.
        let lesson_exists = self
            .lesson_repository
            .find_by_id(session.lesson_id())
            .map_err(UseCaseError::Storage)?
            .is_some();
        if lesson_exists {
            let updated_pacing = self
                .pacing_repository
                .find_by_user_id(session.user_id())
                .map_err(UseCaseError::Storage)?
                .unwrap_or_else(|| default_pacing_for(session.user_id()));
            self.pacing_repository
                .save(&updated_pacing.record_lesson_completed(now, &pacing_params))
                .map_err(UseCaseError::Storage)?;
        }

        self.apply_daily_aggregate(&session_with_events, &metrics, &local_date)?;

        self.to_response(&finalized_session)
    }

    /// RN37 - chave do dia calendário local do usuário (default
    /// America/Sao_Paulo).
    fn resolve_local_date(
        &self,
        user_id: &SessionId,
        now: DateTime<Utc>,
    ) -> Result<String, UseCaseError> {
        let profile = self
            .user_profile_repository
            .find_by_user_id(user_id)
            .map_err(UseCaseError::Storage)?;
        let timezone = match &profile {
            Some(profile) => {
                Timezone::create(profile.timezone()).map_err(UseCaseError::Validation)?
            }
            None => Timezone::create_default(),
        };
        Ok(timezone.to_local_date_key(now))
    }

    /// RN35 - mantém o agregado diário pré-computado por
    /// `(userId, layout, date local RN37)`. RN14: idempotente (COMPLETED sai
    /// cacheado lá em cima); RN13/RN22: ABANDONED e dados insuficientes não
    /// entram no agregado.
    fn apply_daily_aggregate(
        &self,
        session: &TypingSession,
        metrics: &SessionMetrics,
        local_date: &str,
    ) -> Result<(), UseCaseError> {
        // A checagem inline da referência (`duration < 3000 || chars < 5`) é a
        // mesma regra derivada da flag RN22 — mesmo valor, mesma fonte.
        if metrics.is_insufficient_data() {
            return Ok(());
        }

        let keys: Vec<String> = session
            .keystrokes()
            .iter()
            .filter(|keystroke| !keystroke.is_control_key())
            .map(|keystroke| keystroke.logical_key().to_string())
            .collect();

        let existing = self
            .aggregate_repository
            .find_by_key(session.user_id(), session.layout(), local_date)
            .map_err(UseCaseError::Storage)?
            .unwrap_or_else(|| {
                DailyMetricsAggregate::create(DailyMetricsAggregateProps {
                    user_id: session.user_id().clone(),
                    layout: session.layout(),
                    date: local_date.to_string(),
                    sessions_completed: None,
                    total_active_ms: None,
                    total_gross_chars: None,
                    total_correct_chars: None,
                    total_errors: None,
                    total_latency_ms: None,
                    total_latency_samples: None,
                    keys_practiced: None,
                    key_counts: None,
                })
                .expect("props default com data válida são válidas")
            });

        let merged = existing.merge(metrics, &keys);
        self.aggregate_repository
            .save(&merged)
            .map_err(UseCaseError::Storage)?;
        Ok(())
    }

    /// RN09/RN10 - desempenho por tecla: tentativas acumuladas na ordem de
    /// primeira ocorrência das teclas (a ordem de inserção do `Map` da
    /// referência), baseline do estado **antes** da sessão para detectar
    /// transição, e timeline (ADR-020) salva somente quando o estado muda.
    fn apply_keystroke_performance(
        &self,
        session: &TypingSession,
        local_date: &str,
        now: DateTime<Utc>,
    ) -> Result<(), UseCaseError> {
        // Ordem de inserção explícita (Vec + índice) — a iteração de
        // `pendingByKey.values()` na referência segue a primeira ocorrência.
        let mut order: Vec<String> = Vec::new();
        let mut pending: std::collections::HashMap<String, KeyPerformance> =
            std::collections::HashMap::new();
        let mut baseline_states: std::collections::HashMap<String, MasteryState> =
            std::collections::HashMap::new();

        for keystroke in session.keystrokes() {
            if keystroke.is_control_key() {
                continue;
            }
            if !matches!(
                keystroke.event_type(),
                domain::entities::EventType::Correct | domain::entities::EventType::Incorrect
            ) {
                continue;
            }

            let key_id = format!("{}:{}", keystroke.logical_key(), session.layout().value());
            let existing = match pending.get(&key_id) {
                Some(queued) => queued.clone(),
                None => match self
                    .key_performance_repository
                    .find_by_user_id_and_logical_key(
                        session.user_id(),
                        keystroke.logical_key(),
                        session.layout(),
                    )
                    .map_err(UseCaseError::Storage)?
                {
                    Some(found) => found,
                    None => KeyPerformance::create(KeyPerformanceProps {
                        id: None,
                        user_id: session.user_id().clone(),
                        logical_key: keystroke.logical_key().to_string(),
                        layout: session.layout(),
                        attempts: None,
                        errors: None,
                        average_latency_ms: None,
                        last_practiced_at: None,
                        consecutive_mastery_sessions: None,
                        regression_sessions: None,
                        mastery_state: None,
                    })
                    .map_err(UseCaseError::Validation)?,
                },
            };

            // RN09/RN10 - estado persistido antes da sessão (baseline para
            // detectar transição).
            baseline_states
                .entry(key_id.clone())
                .or_insert_with(|| existing.mastery_state());

            let updated = existing.record_attempt(
                KeyAttempt {
                    is_error: keystroke.event_type() == domain::entities::EventType::Incorrect,
                    latency_ms: keystroke.latency_ms().unwrap_or(0),
                },
                now,
            );

            if !pending.contains_key(&key_id) {
                order.push(key_id.clone());
            }
            pending.insert(key_id, updated);
        }

        for key_id in &order {
            let performance = pending
                .remove(key_id)
                .expect("key_id saiu da ordem de inserção");
            let params = domain::config::AdaptiveParams::defaults();

            let is_mastery_approved = performance.key_accuracy() >= params.mastery_accuracy
                && performance.average_latency_ms() <= params.mastery_latency_ms as f64;

            let with_session_end = performance.record_session_end(is_mastery_approved, now);
            self.key_performance_repository
                .save(&with_session_end)
                .map_err(UseCaseError::Storage)?;

            // RN09/RN10 - timeline: persiste a transição somente quando o
            // masteryState persistido muda no fim da sessão (ADR-020). `from`
            // = estado carregado antes da sessão.
            if let Some(from) = baseline_states
                .get(key_id)
                .filter(|from| **from != with_session_end.mastery_state())
            {
                let transition = KeyMasteryTransition::create(KeyMasteryTransitionProps {
                    user_id: session.user_id().clone(),
                    logical_key: performance.logical_key().to_string(),
                    layout: session.layout(),
                    date: local_date.to_string(),
                    from: *from,
                    to: with_session_end.mastery_state(),
                })
                .map_err(UseCaseError::Validation)?;
                self.mastery_transition_repository
                    .save(&transition)
                    .map_err(UseCaseError::Storage)?;
            }
        }

        Ok(())
    }

    fn advance_progress(
        &self,
        session: &TypingSession,
        now: DateTime<Utc>,
    ) -> Result<(), UseCaseError> {
        let Some(lesson) = self
            .lesson_repository
            .find_by_id(session.lesson_id())
            .map_err(UseCaseError::Storage)?
        else {
            return Ok(());
        };

        let progress = match self
            .progress_repository
            .find_by_user_id(session.user_id())
            .map_err(UseCaseError::Storage)?
        {
            Some(existing) => existing,
            None => Progress::create(ProgressProps {
                id: None,
                user_id: session.user_id().clone(),
                // UUID aleatório — paridade com `SessionId.create()` da
                // referência (o progresso nasce sem lição atual válida até a
                // primeira conclusão).
                current_lesson_id: SessionId::generate(),
                current_level: lesson.level(),
                completed_lessons: 0,
                last_completed_at: None,
            })
            .map_err(UseCaseError::Validation)?,
        };

        let updated_progress = ProgressionEngine::complete_lesson(&progress, &lesson, now, None);
        self.progress_repository
            .save(&updated_progress)
            .map_err(UseCaseError::Storage)?;
        Ok(())
    }

    fn to_response(
        &self,
        session: &TypingSession,
    ) -> Result<SubmitTypingSessionResponse, UseCaseError> {
        // `session.metrics ?? MetricsEngine.calculate(session)` da referência:
        // em COMPLETED as métricas sempre existem; o recálculo é a defesa e
        // propaga erro como na referência.
        let metrics = match session.metrics() {
            Some(metrics) => metrics.clone(),
            None => MetricsEngine::calculate(session).map_err(UseCaseError::Validation)?,
        };

        Ok(SubmitTypingSessionResponse {
            session_id: session.id().value().to_string(),
            state: SessionState::Completed,
            // RN22 - a flag vai explícita porque o cliente precisa da decisão.
            metrics: SessionMetricsWire::from_metrics(&metrics),
        })
    }
}

/// Converte o evento de tecla do fio para a entidade de domínio (validação de
/// timestamp/latência; erros viram `ValidationError` ⇒ 500 na borda, como o
/// `Error` cru da referência).
fn parse_keystroke(
    input: &KeystrokeEventInput,
) -> Result<domain::entities::KeystrokeEvent, UseCaseError> {
    domain::entities::KeystrokeEvent::create(domain::entities::KeystrokeEventProps {
        expected_key: input.expected_key.clone(),
        typed_key: input.typed_key.clone(),
        physical_key: input.physical_key.clone(),
        logical_key: input.logical_key.clone(),
        event_type: input.event_type.to_domain(),
        timestamp_ms: input.timestamp_ms,
        latency_ms: input.latency_ms,
        composed_character: input.composed_character.clone(),
    })
    .map_err(UseCaseError::Validation)
}

fn default_pacing_for(user_id: &SessionId) -> PracticePacingState {
    PracticePacingState::create(PracticePacingStateProps {
        user_id: user_id.clone(),
        accumulated_active_ms: None,
        last_session_ended_at: None,
        completed_lessons_since_macro_break: None,
        macro_break_ends_at: None,
    })
    .expect("props default são válidas")
}
