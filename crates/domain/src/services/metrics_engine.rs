//! MetricsEngine — port de `src/domain/services/MetricsEngine.ts`.
//!
//! RN01–RN03/RN12/RN21/RN22 (PRD §10/§14/§15): calcula as métricas agregadas
//! de uma sessão a partir dos eventos de tecla. Puro (sem clock, sem I/O):
//! lê apenas `keystrokes` e `activeDurationMs` da sessão.
//!
//! Regras de contagem (processKeystrokes da referência):
//! - `CORRECTION` conta em `correctedErrors` e não conta caractere;
//! - `DEAD_KEY_COMPOSE` só contribui latência (se não-nula), nunca caractere;
//! - teclas de controle são ignoradas;
//! - `CORRECT`/`INCORRECT` contam caractere (+ acerto/erro) e latência (se não-nula).

use crate::config::AdaptiveParams;
use crate::config::time_units::{CHARS_PER_WORD, MS_PER_MINUTE};
use crate::entities::{
    EventType, KeystrokeEvent, SessionMetrics, SessionMetricsProps, TypingSession,
};
use crate::errors::ValidationError;
use crate::math::js_round;

/// Motor de métricas (estático na referência; em Rust, funções associadas).
pub struct MetricsEngine;

/// Contadores intermediários de `processKeystrokes`.
#[derive(Debug, Default, Clone, PartialEq)]
struct ProcessedKeystrokes {
    characters_typed: i64,
    correct_characters: i64,
    incorrect_characters: i64,
    corrected_errors: i64,
    valid_latencies: Vec<f64>,
}

impl MetricsEngine {
    /// PRD §10/§15 - calcula as métricas da sessão. Sessão sem keystrokes ⇒
    /// `SessionMetrics::insufficient_data()` (RN22).
    pub fn calculate(session: &TypingSession) -> Result<SessionMetrics, ValidationError> {
        let keystrokes = session.keystrokes();

        if keystrokes.is_empty() {
            return Ok(SessionMetrics::insufficient_data());
        }

        let active_duration_ms = session.active_duration_ms();

        let processed = MetricsEngine::process_keystrokes(keystrokes);

        // RN21 - erros finais não corrigidos: max(0, errors - corrections)
        let final_uncorrected_errors =
            (processed.incorrect_characters - processed.corrected_errors).max(0);

        let accuracy = if processed.characters_typed > 0 {
            processed.correct_characters as f64 / processed.characters_typed as f64
        } else {
            0.0
        };

        let active_duration_minutes =
            MetricsEngine::get_active_duration_minutes(active_duration_ms);

        // RN22 - a regra mora em `SessionMetrics::is_insufficient_data_for`, e
        // a entidade deriva a flag da mesma chamada. Se as duas divergirem, o
        // WPM é zerado mas a sessão ainda conta como válida em quem lê a flag.
        let is_insufficient = SessionMetrics::is_insufficient_data_for(
            active_duration_ms,
            processed.characters_typed,
        );

        let mut gross_wpm = 0.0;
        let mut net_wpm = 0.0;

        if !is_insufficient {
            gross_wpm = MetricsEngine::calculate_gross_wpm(
                processed.characters_typed,
                active_duration_minutes,
            );
            net_wpm = MetricsEngine::calculate_net_wpm(
                gross_wpm,
                final_uncorrected_errors,
                active_duration_minutes,
            );
        }

        let average_latency_ms = if processed.valid_latencies.is_empty() {
            0.0
        } else {
            processed.valid_latencies.iter().sum::<f64>() / processed.valid_latencies.len() as f64
        };

        SessionMetrics::create(SessionMetricsProps {
            characters_typed: processed.characters_typed,
            correct_characters: processed.correct_characters,
            incorrect_characters: processed.incorrect_characters,
            corrected_errors: processed.corrected_errors,
            final_uncorrected_errors,
            accuracy,
            gross_wpm,
            net_wpm,
            active_duration_ms,
            average_latency_ms,
        })
    }

    fn process_keystrokes(keystrokes: &[KeystrokeEvent]) -> ProcessedKeystrokes {
        let mut out = ProcessedKeystrokes {
            valid_latencies: Vec::with_capacity(keystrokes.len()),
            ..Default::default()
        };

        for ks in keystrokes {
            if ks.is_correction() {
                out.corrected_errors += 1;
                continue;
            }
            if ks.is_dead_key_compose() {
                if let Some(latency) = ks.latency_ms() {
                    out.valid_latencies.push(latency as f64);
                }
                continue;
            }
            if ks.is_control_key() {
                continue;
            }

            match ks.event_type() {
                EventType::Correct => {
                    out.characters_typed += 1;
                    out.correct_characters += 1;
                    if let Some(latency) = ks.latency_ms() {
                        out.valid_latencies.push(latency as f64);
                    }
                }
                EventType::Incorrect => {
                    out.characters_typed += 1;
                    out.incorrect_characters += 1;
                    if let Some(latency) = ks.latency_ms() {
                        out.valid_latencies.push(latency as f64);
                    }
                }
                // CORRECTION/DEAD_KEY_COMPOSE já tratadas acima; CORRECT/
                // INCORRECT acima. Enum fechado: nada por aqui.
                EventType::Correction | EventType::DeadKeyCompose => {}
            }
        }

        out
    }

    /// PRD §10 - duração ativa em minutos, com proteção epsilon
    /// (`ACTIVE_DURATION_EPSILON_MS`) contra divisão por zero.
    fn get_active_duration_minutes(active_duration_ms: i64) -> f64 {
        let params = AdaptiveParams::defaults();
        let effective_duration_ms = active_duration_ms.max(params.active_duration_epsilon_ms);
        effective_duration_ms as f64 / MS_PER_MINUTE as f64
    }

    /// RN01 - Gross WPM = (charactersTyped / 5) / activeDurationMinutes,
    /// arredondado como o `Math.round` do JS.
    fn calculate_gross_wpm(characters_typed: i64, active_duration_minutes: f64) -> f64 {
        if active_duration_minutes <= 0.0 {
            return 0.0;
        }
        js_round(characters_typed as f64 / CHARS_PER_WORD / active_duration_minutes) as f64
    }

    /// RN02 - Net WPM = Gross WPM - (finalUncorrectedErrors /
    /// activeDurationMinutes), saturado em 0.
    fn calculate_net_wpm(
        gross_wpm: f64,
        final_uncorrected_errors: i64,
        active_duration_minutes: f64,
    ) -> f64 {
        if active_duration_minutes <= 0.0 {
            return 0.0;
        }
        let error_penalty = final_uncorrected_errors as f64 / active_duration_minutes;
        // Math.max(0, Math.round(gross - penalty)) da referência: arredonda
        // como o JS (js_round) e satura em 0.
        js_round(gross_wpm - error_penalty).max(0) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{CreateTypingSessionProps, KeystrokeEventProps, SessionState};
    use crate::value_objects::{Layout, SessionId};
    use chrono::{DateTime, TimeZone, Utc};

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn lesson_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440001").unwrap()
    }

    /// T0 dos fake timers da referência: `2024-01-01T00:00:00.000Z`.
    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap()
    }

    fn ms(millis: i64) -> DateTime<Utc> {
        t0() + chrono::Duration::milliseconds(millis)
    }

    /// Espelho do helper `createKeystroke` da referência (defaults: a/KeyA/
    /// CORRECT/timestamp 1000/latency 150). NOTA de paridade: o helper JS usa
    /// `latencyMs ?? 150`, então `null` nos testes da referência vira **150** —
    /// nenhum teste real exercita latência null em evento que a conta. Aqui os
    /// valores são explícitos.
    fn ks(event_type: EventType, latency_ms: Option<i64>) -> KeystrokeEvent {
        KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: "a".to_string(),
            typed_key: Some("a".to_string()),
            physical_key: "KeyA".to_string(),
            logical_key: "a".to_string(),
            event_type,
            timestamp_ms: 1000,
            latency_ms,
            composed_character: None,
        })
        .unwrap()
    }

    fn ks_with(
        event_type: EventType,
        latency_ms: Option<i64>,
        physical_key: &str,
        logical_key: &str,
    ) -> KeystrokeEvent {
        KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: "a".to_string(),
            typed_key: Some("a".to_string()),
            physical_key: physical_key.to_string(),
            logical_key: logical_key.to_string(),
            event_type,
            timestamp_ms: 1000,
            latency_ms,
            composed_character: None,
        })
        .unwrap()
    }

    /// Espelho de `createCompletedSession`: start → keystrokes → complete
    /// `activeDurationMs` depois (clock injetado no lugar dos fake timers).
    fn create_completed_session(
        keystrokes: Vec<KeystrokeEvent>,
        active_duration_ms: i64,
    ) -> TypingSession {
        let mut session = TypingSession::create(CreateTypingSessionProps {
            user_id: user_id(),
            lesson_id: lesson_id(),
            layout: Layout::create("ABNT2").unwrap(),
        });
        session = session.start(t0()).unwrap();
        for k in keystrokes {
            session = session.add_keystroke(k).unwrap();
        }
        let dummy = SessionMetrics::create(SessionMetricsProps {
            characters_typed: 0,
            correct_characters: 0,
            incorrect_characters: 0,
            corrected_errors: 0,
            final_uncorrected_errors: 0,
            accuracy: 0.0,
            gross_wpm: 0.0,
            net_wpm: 0.0,
            active_duration_ms,
            average_latency_ms: 0.0,
        })
        .unwrap();
        session = session.complete(dummy, ms(active_duration_ms)).unwrap();
        session
    }

    fn correct(n: usize, latency: i64) -> Vec<KeystrokeEvent> {
        (0..n)
            .map(|_| ks(EventType::Correct, Some(latency)))
            .collect()
    }

    #[test]
    fn prd10_active_duration_sem_pausas() {
        let session = create_completed_session(correct(5, 150), 3_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.active_duration_ms(), 3_000);
    }

    #[test]
    fn prd10_active_duration_com_pausa_e_resume() {
        // start T0; 2 keystrokes; pause T0+2s; resume T0+5s (pausa de 3s
        // excluída); 5 keystrokes; complete T0+7s → ativo exato = 4s.
        // (A referência só consegue asserting range 3500–4500; clock injetado
        // permite cravar o valor.)
        let mut session = TypingSession::create(CreateTypingSessionProps {
            user_id: user_id(),
            lesson_id: lesson_id(),
            layout: Layout::create("ABNT2").unwrap(),
        });
        session = session.start(t0()).unwrap();
        session = session
            .add_keystroke(ks(EventType::Correct, Some(150)))
            .unwrap();
        session = session
            .add_keystroke(ks(EventType::Correct, Some(160)))
            .unwrap();
        session = session.pause(ms(2_000)).unwrap();
        session = session.resume(ms(5_000)).unwrap();
        for latency in [170, 180, 170, 180, 170] {
            session = session
                .add_keystroke(ks(EventType::Correct, Some(latency)))
                .unwrap();
        }
        let dummy = SessionMetrics::create(SessionMetricsProps {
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
        })
        .unwrap();
        session = session.complete(dummy, ms(7_000)).unwrap();

        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.active_duration_ms(), 4_000);
    }

    #[test]
    fn prd10_active_duration_nao_negativo() {
        let session = create_completed_session(correct(5, 100), 100);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert!(metrics.active_duration_ms() >= 0);
    }

    #[test]
    fn prd10_um_minuto_de_pratica() {
        let session = create_completed_session(correct(10, 100), 60_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.active_duration_ms(), 60_000);
    }

    #[test]
    fn prd10_epsilon_protege_divisao_por_zero() {
        // active < epsilon (1000ms): WPM finito (e aqui 0 por RN22 — active < 3000).
        let session = create_completed_session(correct(5, 100), 100);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert!(metrics.gross_wpm().is_finite());
        assert!(metrics.net_wpm().is_finite());
        assert!(metrics.gross_wpm() >= 0.0);
        assert!(metrics.net_wpm() >= 0.0);
    }

    #[test]
    fn prd141_conta_caracteres_correct_e_incorrect() {
        let keystrokes = vec![
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Incorrect, Some(150)),
            ks(EventType::Correction, None),
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        // CORRECT e INCORRECT contam como caracteres digitados.
        assert_eq!(metrics.characters_typed(), 4);
        assert_eq!(metrics.correct_characters(), 3);
        assert_eq!(metrics.incorrect_characters(), 1);
    }

    #[test]
    fn prd141_nao_conta_teclas_de_controle() {
        let keystrokes = vec![
            ks(EventType::Correct, Some(150)),
            ks_with(EventType::Correct, Some(150), "Shift", "Shift"),
            ks_with(EventType::Correct, Some(150), "Control", "Control"),
            ks_with(EventType::Correct, Some(150), "Alt", "Alt"),
            ks_with(EventType::Correct, Some(150), "KeyB", "b"),
            ks_with(EventType::Correct, Some(150), "KeyC", "c"),
            ks_with(EventType::Correct, Some(150), "KeyD", "d"),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.characters_typed(), 4);
    }

    #[test]
    fn prd141_nao_conta_backspace_como_caractere() {
        let keystrokes = vec![
            ks(EventType::Correct, Some(150)),
            ks_with(EventType::Correction, None, "Backspace", "Backspace"),
            ks_with(EventType::Correct, Some(150), "KeyB", "b"),
            ks_with(EventType::Correct, Some(150), "KeyC", "c"),
            ks_with(EventType::Correct, Some(150), "KeyD", "d"),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.characters_typed(), 4);
    }

    #[test]
    fn rn12_rn21_conta_incorrect_e_correction() {
        let keystrokes = vec![
            ks(EventType::Incorrect, Some(150)),
            ks(EventType::Correction, None),
            ks(EventType::Incorrect, Some(150)),
            ks(EventType::Correction, None),
            ks(EventType::Correction, None),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.corrected_errors(), 3);
    }

    #[test]
    fn rn21_final_uncorrected_errors() {
        let keystrokes = vec![
            ks(EventType::Incorrect, Some(150)),
            ks(EventType::Incorrect, Some(150)),
            ks(EventType::Incorrect, Some(150)),
            ks(EventType::Correction, None),
            ks(EventType::Correction, None),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        // 3 incorrect, 2 corrected → max(0, 3-2) = 1
        assert_eq!(metrics.incorrect_characters(), 3);
        assert_eq!(metrics.corrected_errors(), 2);
        assert_eq!(metrics.final_uncorrected_errors(), 1);
    }

    #[test]
    fn rn21_satura_em_zero_quando_corrections_excedem_errors() {
        let keystrokes = vec![
            ks(EventType::Incorrect, Some(150)),
            ks(EventType::Correction, None),
            ks(EventType::Correction, None),
            ks(EventType::Correction, None),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        // 1 incorrect, 3 corrected → max(0, 1-3) = 0
        assert_eq!(metrics.incorrect_characters(), 1);
        assert_eq!(metrics.corrected_errors(), 3);
        assert_eq!(metrics.final_uncorrected_errors(), 0);
    }

    #[test]
    fn rn12_correction_nunca_cria_novo_erro() {
        let keystrokes = vec![
            ks(EventType::Correction, None),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.corrected_errors(), 1);
        assert_eq!(metrics.incorrect_characters(), 0);
        assert_eq!(metrics.final_uncorrected_errors(), 0);
    }

    #[test]
    fn rn12_correction_com_payload_real_dos_clientes() {
        let keystrokes = vec![
            ks(EventType::Correct, Some(150)),
            ks_with(EventType::Incorrect, Some(150), "KeyX", "x"),
            ks_with(EventType::Correction, None, "Backspace", "Backspace"),
            ks_with(EventType::Correct, Some(150), "KeyB", "b"),
            ks_with(EventType::Correct, Some(150), "KeyC", "c"),
            ks_with(EventType::Correct, Some(150), "KeyD", "d"),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.characters_typed(), 5);
        assert_eq!(metrics.corrected_errors(), 1);
        assert_eq!(metrics.final_uncorrected_errors(), 0);
    }

    #[test]
    fn prd113_dead_key_latencia_entra_na_media() {
        // Paridade com a referência: o helper do teste JS (`latencyMs ?? 150`)
        // faz o evento DEAD_KEY_COMPOSEcarregar latência 150 — então a média é
        // (150+200+150+150+150)/5 = 160, e não 162,5. O comentário do teste
        // original admite exatamente esse artefato do setup.
        let compose = KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: "'".to_string(),
            ..ks_props_with_latency(EventType::DeadKeyCompose, Some(150))
        })
        .unwrap();
        let mut composed = ks_props_with_latency(EventType::Correct, Some(200));
        composed.expected_key = "á".to_string();
        composed.composed_character = Some("á".to_string());
        let keystrokes = vec![
            compose,
            KeystrokeEvent::create(composed).unwrap(),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.average_latency_ms(), 160.0);
    }

    fn ks_props_with_latency(
        event_type: EventType,
        latency_ms: Option<i64>,
    ) -> KeystrokeEventProps {
        KeystrokeEventProps {
            expected_key: "a".to_string(),
            typed_key: Some("a".to_string()),
            physical_key: "KeyA".to_string(),
            logical_key: "a".to_string(),
            event_type,
            timestamp_ms: 1000,
            latency_ms,
            composed_character: None,
        }
    }

    #[test]
    fn prd113_dead_key_compose_nao_gera_erro_artificial() {
        let compose = KeystrokeEvent::create(KeystrokeEventProps {
            expected_key: "'".to_string(),
            physical_key: "Quote".to_string(),
            logical_key: '\''.to_string(),
            ..ks_props_with_latency(EventType::DeadKeyCompose, Some(150))
        })
        .unwrap();
        let mut composed = ks_props_with_latency(EventType::Correct, Some(200));
        composed.expected_key = "á".to_string();
        composed.composed_character = Some("á".to_string());
        let keystrokes = vec![
            compose,
            KeystrokeEvent::create(composed).unwrap(),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.incorrect_characters(), 0);
        assert_eq!(metrics.characters_typed(), 4);
    }

    #[test]
    fn prd113_um_unico_erro_por_caractere_composto() {
        let keystrokes = vec![
            ks_with(EventType::DeadKeyCompose, Some(150), "Quote", "'"),
            {
                let mut p = ks_props_with_latency(EventType::Incorrect, Some(200));
                p.expected_key = "á".to_string();
                p.typed_key = Some("e".to_string());
                p.physical_key = "KeyE".to_string();
                p.logical_key = "e".to_string();
                p.composed_character = Some("é".to_string());
                KeystrokeEvent::create(p).unwrap()
            },
            ks(EventType::Correction, None),
            {
                let mut p = ks_props_with_latency(EventType::Correct, Some(100));
                p.expected_key = "á".to_string();
                p.composed_character = Some("á".to_string());
                KeystrokeEvent::create(p).unwrap()
            },
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.incorrect_characters(), 1);
        assert_eq!(metrics.corrected_errors(), 1);
        assert_eq!(metrics.final_uncorrected_errors(), 0);
        assert_eq!(metrics.characters_typed(), 3);
    }

    #[test]
    fn rn01_gross_wpm() {
        // 300 chars em 60s = 300/5 / 1 = 60 WPM.
        let session = create_completed_session(correct(300, 150), 60_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.gross_wpm(), 60.0);
        assert_eq!(metrics.characters_typed(), 300);
    }

    #[test]
    fn rn02_net_wpm() {
        let mut keystrokes = correct(100, 150);
        keystrokes.push(ks(EventType::Incorrect, Some(150)));
        keystrokes.push(ks(EventType::Incorrect, Some(150)));
        let session = create_completed_session(keystrokes, 60_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        // Gross = 102/5 ≈ 20.4 → round 20; Net = 20 - 2/1 = 18.
        assert_eq!(metrics.gross_wpm(), 20.0);
        assert_eq!(metrics.net_wpm(), 18.0);
        assert!(metrics.net_wpm() <= metrics.gross_wpm());
        assert!(metrics.net_wpm() >= 0.0);
    }

    #[test]
    fn rn03_accuracy() {
        let keystrokes = vec![
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Incorrect, Some(150)),
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.correct_characters(), 4);
        assert_eq!(metrics.characters_typed(), 5);
        assert!((metrics.accuracy() - 0.8).abs() < 1e-2);
    }

    #[test]
    fn rn03_average_latency_e_media_das_validas() {
        let keystrokes = vec![
            ks(EventType::Correct, Some(100)),
            ks(EventType::Correct, Some(200)),
            ks(EventType::Correct, Some(300)),
            ks(EventType::Correction, None),
            ks(EventType::Correct, Some(200)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        // (100+200+300+200)/4 = 200 (CORRECTION não entra).
        assert_eq!(metrics.average_latency_ms(), 200.0);
    }

    #[test]
    fn rn22_wpm_zero_quando_duracao_curta() {
        let session = create_completed_session(correct(10, 150), 2_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.gross_wpm(), 0.0);
        assert_eq!(metrics.net_wpm(), 0.0);
        assert_eq!(metrics.characters_typed(), 10);
    }

    #[test]
    fn rn22_wpm_zero_quando_chars_menos_que_5() {
        let session = create_completed_session(correct(4, 150), 10_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.characters_typed(), 4);
        assert_eq!(metrics.gross_wpm(), 0.0);
        assert_eq!(metrics.net_wpm(), 0.0);
    }

    #[test]
    fn rn22_wpm_normal_acima_dos_limiares() {
        let session = create_completed_session(correct(5, 150), 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert!(metrics.gross_wpm() >= 0.0);
        assert!(metrics.net_wpm() >= 0.0);
    }

    #[test]
    fn rn12_correction_nao_excede_errors_existentes() {
        let keystrokes = vec![
            ks(EventType::Incorrect, Some(150)),
            ks(EventType::Correction, None),
            ks(EventType::Correction, None),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
            ks(EventType::Correct, Some(150)),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.incorrect_characters(), 1);
        assert_eq!(metrics.corrected_errors(), 2);
        assert_eq!(metrics.final_uncorrected_errors(), 0);
    }

    #[test]
    fn prd142_sessao_sem_keystrokes_e_insufficient_data() {
        let session = create_completed_session(vec![], 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert!(metrics.is_insufficient_data());
        assert_eq!(metrics.characters_typed(), 0);
        assert_eq!(metrics.gross_wpm(), 0.0);
    }

    #[test]
    fn prd142_apenas_teclas_de_controle_da_accuracy_zero() {
        let keystrokes = vec![
            ks_with(EventType::Correct, Some(150), "Backspace", "Backspace"),
            ks_with(EventType::Correct, Some(150), "Shift", "Shift"),
            ks_with(EventType::Correct, Some(150), "CapsLock", "CapsLock"),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.characters_typed(), 0);
        assert_eq!(metrics.accuracy(), 0.0);
        assert_eq!(metrics.gross_wpm(), 0.0);
    }

    #[test]
    fn prd142_average_latency_zero_sem_latencias() {
        let keystrokes = vec![
            ks(EventType::Correction, None),
            ks(EventType::Correction, None),
        ];
        let session = create_completed_session(keystrokes, 5_000);
        let metrics = MetricsEngine::calculate(&session).unwrap();
        assert_eq!(metrics.corrected_errors(), 2);
        assert_eq!(metrics.average_latency_ms(), 0.0);
    }

    #[test]
    fn estado_final_da_sessao_de_teste_e_completed() {
        // trava do harness: as sessões dos testes acima terminam COMPLETED.
        let session = create_completed_session(correct(1, 150), 3_000);
        assert_eq!(session.state(), SessionState::Completed);
    }
}
