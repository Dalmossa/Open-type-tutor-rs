//! ProgressionEngine — port de `src/domain/services/ProgressionEngine.ts`.
//!
//! PRD §23: progressão curricular por nível (lições acumuladas) e seleção da
//! próxima lição. Estático na referência; em Rust, funções associadas.
//!
//! Ordenação por id: a referência usa `localeCompare` (collation do runtime);
//! para UUIDs v4 em minúsculas (`[0-9a-f-]`) a ordem byte a byte do Rust é
//! idêntica à colação CLDR (hífen < dígitos < letras minúsculas) — assumuição
//! documentada e travada por teste.

use chrono::{DateTime, Utc};

use crate::config::AdaptiveParams;
use crate::entities::{Lesson, Progress};

/// Dados de conclusão — espelho de `LessonCompletionData` da referência
/// (opcionais; o motor os ignora — parâmetro preservado por assinatura).
#[derive(Debug, Clone, Copy, Default)]
pub struct LessonCompletionData {
    pub practice_time_ms: Option<i64>,
    pub characters_typed: Option<i64>,
}

/// Motor de progressão (estático, como na referência).
pub struct ProgressionEngine;

impl ProgressionEngine {
    /// PRD §23 - conclui a lição: incrementa a contagem (uma vez só — lição já
    /// é a atual não reconta), aponta a lição atual e avança o nível quando a
    /// contagem acumulada atinge `LESSONS_PER_LEVEL × nível`. Clock injetado
    /// (o `Progress.completeLesson` da referência lê `new Date()` interno).
    pub fn complete_lesson(
        progress: &Progress,
        lesson: &Lesson,
        now: DateTime<Utc>,
        _completion_data: Option<&LessonCompletionData>,
    ) -> Progress {
        // Check if this lesson was already completed (same as current lesson)
        let is_already_completed = progress.current_lesson_id().equals(lesson.id());

        let mut new_progress = progress.clone();

        // Update current lesson and increment completed count if not already completed
        if !is_already_completed {
            new_progress = new_progress.complete_lesson(lesson.id().clone(), now);
        }

        // Check for level advancement (contagem acumulada vs 3×nível)
        let params = AdaptiveParams::defaults();
        let completed_in_current_level = new_progress.completed_lessons();
        let lessons_needed_for_next_level = params.lessons_per_level * new_progress.current_level();
        if completed_in_current_level >= lessons_needed_for_next_level {
            let new_level = new_progress.current_level() + 1;
            new_progress = new_progress
                .set_level(new_level)
                .expect("nível atual ≥ 1 ⇒ nível+1 sempre válido");
        }

        new_progress
    }

    /// PRD §23 - próxima lição: a seguinte no nível atual (ordenadas por id);
    /// nível atual sem a lição em curso ⇒ primeira do nível; nível coberto ⇒
    /// primeira do próximo; senão `None`.
    pub fn get_next_lesson<'a>(
        progress: &Progress,
        available_lessons: &'a [Lesson],
    ) -> Option<&'a Lesson> {
        let mut current_level_lessons: Vec<&Lesson> = available_lessons
            .iter()
            .filter(|l| l.level() == progress.current_level())
            .collect();
        current_level_lessons.sort_by(|a, b| a.id().value().cmp(b.id().value()));

        // Current lesson not in the current level → nothing started yet in this level
        let current_lesson_index = current_level_lessons
            .iter()
            .position(|l| l.id().equals(progress.current_lesson_id()));

        let current_lesson_index = match current_lesson_index {
            Some(idx) => idx,
            None => return current_level_lessons.first().copied(),
        };

        // Next incomplete lesson in the current level is the one right after the current
        if let Some(next) = current_level_lessons.get(current_lesson_index + 1) {
            return Some(*next);
        }

        // Current level fully covered → look at the next level
        let mut next_level_lessons: Vec<&Lesson> = available_lessons
            .iter()
            .filter(|l| l.level() == progress.current_level() + 1)
            .collect();
        next_level_lessons.sort_by(|a, b| a.id().value().cmp(b.id().value()));

        next_level_lessons.first().copied()
    }

    /// PRD §23 - taxa de conclusão do nível atual (1 quando o nível não tem
    /// lições ou está concluído; contagem limitada ao tamanho do nível).
    pub fn get_level_completion_rate(progress: &Progress, available_lessons: &[Lesson]) -> f64 {
        let current_level_lessons: Vec<&Lesson> = available_lessons
            .iter()
            .filter(|l| l.level() == progress.current_level())
            .collect();

        if current_level_lessons.is_empty() {
            return 1.0;
        }

        // Count completed lessons in current level
        let completed_in_level = progress
            .completed_lessons()
            .min(current_level_lessons.len() as i64);

        completed_in_level as f64 / current_level_lessons.len() as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{LessonDifficulty, LessonProps, LessonType};
    use crate::value_objects::{Layout, SessionId};
    use chrono::TimeZone;

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn abnt2() -> Layout {
        Layout::create("ABNT2").unwrap()
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn create_progress(
        current_lesson_id: Option<SessionId>,
        current_level: i64,
        completed: i64,
    ) -> Progress {
        Progress::create(crate::entities::ProgressProps {
            id: None,
            user_id: user_id(),
            current_lesson_id: current_lesson_id.unwrap_or_else(SessionId::generate),
            current_level,
            completed_lessons: completed,
            last_completed_at: None,
        })
        .unwrap()
    }

    fn lesson_id(suffix: u8) -> SessionId {
        SessionId::parse(&format!("550e8400-e29b-41d4-a716-44665544000{suffix}")).unwrap()
    }

    fn create_lesson(
        id: SessionId,
        level: i64,
        r#type: LessonType,
        difficulty: LessonDifficulty,
    ) -> Lesson {
        Lesson::create(LessonProps {
            id: Some(id),
            level,
            title: "Test Lesson".to_string(),
            content: "Test content".to_string(),
            target_keys: vec!["a".to_string(), "b".to_string(), "c".to_string()],
            difficulty,
            r#type,
            layout: abnt2(),
            pedagogical_phase: None,
            lesson_in_phase: None,
        })
        .unwrap()
    }

    fn practice_lesson(id: SessionId, level: i64) -> Lesson {
        create_lesson(id, level, LessonType::Practice, LessonDifficulty::Guided)
    }

    #[test]
    fn prd23_deve_incrementar_completed_lessons_ao_concluir_licao() {
        let progress = create_progress(None, 1, 0);
        let lesson = practice_lesson(lesson_id(1), 1);

        let updated = ProgressionEngine::complete_lesson(&progress, &lesson, now(), None);
        assert_eq!(updated.completed_lessons(), 1);
    }

    #[test]
    fn prd23_nao_deve_duplicar_licao_ja_concluida() {
        let id = lesson_id(1);
        let progress = create_progress(Some(id.clone()), 1, 1);
        let lesson = practice_lesson(id, 1);

        let updated = ProgressionEngine::complete_lesson(&progress, &lesson, now(), None);
        assert_eq!(updated.completed_lessons(), 1);
    }

    #[test]
    fn prd23_deve_atualizar_current_lesson_id_para_a_licao_concluida() {
        let progress = create_progress(None, 1, 0);
        let lesson = practice_lesson(lesson_id(1), 1);

        let updated = ProgressionEngine::complete_lesson(&progress, &lesson, now(), None);
        assert!(updated.current_lesson_id().equals(lesson.id()));
    }

    #[test]
    fn prd23_deve_avancar_de_nivel_ao_completar_licoes_do_nivel() {
        // 3 lições (LESSONS_PER_LEVEL) ⇒ nível 2 (contagem acumulada ≥ 3×1).
        let l1 = practice_lesson(lesson_id(1), 1);
        let l2 = practice_lesson(lesson_id(2), 1);
        let l3 = practice_lesson(lesson_id(3), 1);

        let mut progress = create_progress(None, 1, 0);
        progress = ProgressionEngine::complete_lesson(&progress, &l1, now(), None);
        progress = ProgressionEngine::complete_lesson(&progress, &l2, now(), None);
        progress = ProgressionEngine::complete_lesson(&progress, &l3, now(), None);

        assert_eq!(progress.current_level(), 2);
    }

    #[test]
    fn prd23_nivel_nunca_menor_que_1() {
        let progress = create_progress(None, 1, 0);
        let lesson = practice_lesson(SessionId::generate(), 1);
        let updated = ProgressionEngine::complete_lesson(&progress, &lesson, now(), None);
        assert!(updated.current_level() >= 1);
    }

    #[test]
    fn deve_selecionar_proxima_licao_do_mesmo_nivel() {
        let l1 = practice_lesson(lesson_id(1), 1);
        let l2 = practice_lesson(lesson_id(2), 1);
        let l3 = practice_lesson(lesson_id(3), 1);
        let (l1_id, l2_id) = (l1.id().clone(), l2.id().clone());
        let lessons = [l1, l2, l3];

        let progress = create_progress(Some(l1_id), 1, 1);
        let next = ProgressionEngine::get_next_lesson(&progress, &lessons);
        assert!(next.is_some());
        assert!(next.unwrap().id().equals(&l2_id));
    }

    #[test]
    fn deve_retornar_none_quando_nivel_concluido_sem_proximo_nivel() {
        let l1 = practice_lesson(lesson_id(1), 1);
        let l2 = practice_lesson(lesson_id(2), 1);
        let l2_id = l2.id().clone();
        let lessons = [l1, l2];

        let progress = create_progress(Some(l2_id), 1, 2);
        assert!(ProgressionEngine::get_next_lesson(&progress, &lessons).is_none());
    }

    #[test]
    fn deve_retornar_primeira_licao_do_proximo_nivel_ao_avancar() {
        let l1 = practice_lesson(lesson_id(1), 1);
        let l2 = practice_lesson(lesson_id(2), 1);
        let l3 = practice_lesson(lesson_id(3), 2);
        let l4 = practice_lesson(lesson_id(4), 2);
        let (l2_id, l3_id) = (l2.id().clone(), l3.id().clone());
        let lessons = [l1, l2, l3, l4];

        // Lição em curso (l2) não está no nível atual (2) ⇒ primeira do nível 2.
        let progress = create_progress(Some(l2_id), 2, 2);
        let next = ProgressionEngine::get_next_lesson(&progress, &lessons);
        assert!(next.is_some());
        let next = next.unwrap();
        assert!(next.id().equals(&l3_id));
        assert_eq!(next.level(), 2);
    }

    #[test]
    fn deve_retornar_none_quando_nivel_atual_nao_tem_licoes() {
        let l = practice_lesson(lesson_id(1), 2);
        let progress = create_progress(None, 1, 0);
        assert!(ProgressionEngine::get_next_lesson(&progress, &[l]).is_none());
    }

    #[test]
    fn reforco_e_demas_tipos_contam_na_progressao() {
        // O motor não filtra por tipo (paridade): a referência conta qualquer
        // lição concluída; a "regra" do nome do teste da referência é frouxa
        // (assertiva ≥ 1). Portado o comportamento real.
        let normal = practice_lesson(lesson_id(1), 1);
        let reinforcement = create_lesson(
            lesson_id(2),
            1,
            LessonType::Reinforcement,
            LessonDifficulty::Reinforcement,
        );

        let mut progress = create_progress(None, 1, 0);
        progress = ProgressionEngine::complete_lesson(&progress, &reinforcement, now(), None);
        progress = ProgressionEngine::complete_lesson(&progress, &reinforcement, now(), None);
        progress = ProgressionEngine::complete_lesson(&progress, &normal, now(), None);
        assert!(progress.completed_lessons() >= 1);

        // 4 tipos distintos → contagem 4.
        let intro = create_lesson(
            lesson_id(3),
            1,
            LessonType::Introduction,
            LessonDifficulty::Guided,
        );
        let practice = create_lesson(
            lesson_id(4),
            1,
            LessonType::Practice,
            LessonDifficulty::Guided,
        );
        let reinforce2 = create_lesson(
            lesson_id(5),
            1,
            LessonType::Reinforcement,
            LessonDifficulty::Reinforcement,
        );
        let assessment = create_lesson(
            lesson_id(6),
            1,
            LessonType::Assessment,
            LessonDifficulty::Free,
        );

        let mut p = create_progress(None, 1, 0);
        p = ProgressionEngine::complete_lesson(&p, &intro, now(), None);
        p = ProgressionEngine::complete_lesson(&p, &practice, now(), None);
        p = ProgressionEngine::complete_lesson(&p, &reinforce2, now(), None);
        p = ProgressionEngine::complete_lesson(&p, &assessment, now(), None);
        assert_eq!(p.completed_lessons(), 4);
    }

    #[test]
    fn deve_calcular_taxa_de_conclusao_do_nivel() {
        let l1 = practice_lesson(lesson_id(1), 1);
        let l2 = practice_lesson(lesson_id(2), 1);
        let l3 = practice_lesson(lesson_id(3), 1);
        let l4 = practice_lesson(lesson_id(4), 2);
        let lessons = [l1, l2, l3, l4];

        let progress = create_progress(None, 1, 2);
        let rate = ProgressionEngine::get_level_completion_rate(&progress, &lessons);
        assert!((rate - 2.0 / 3.0).abs() < 1e-2);
    }

    #[test]
    fn taxa_de_conclusao_e_um_quando_nivel_concluido_ou_vazio() {
        let l1 = practice_lesson(lesson_id(1), 1);
        let l2 = practice_lesson(lesson_id(2), 1);
        let progress = create_progress(None, 1, 2);
        assert_eq!(
            ProgressionEngine::get_level_completion_rate(&progress, &[l1, l2]),
            1.0
        );

        let l_level2 = practice_lesson(lesson_id(3), 2);
        let progress = create_progress(None, 1, 0);
        assert_eq!(
            ProgressionEngine::get_level_completion_rate(&progress, &[l_level2]),
            1.0
        );
    }

    #[test]
    fn ordenacao_por_id_e_estavel_para_uuids() {
        // localeCompare (referência) == ordem byte a byte (Rust) para UUIDs:
        // ids fora de ordem no array devem ser ordenados por id na seleção.
        let l_b = practice_lesson(lesson_id(2), 1);
        let l_a = practice_lesson(lesson_id(1), 1);
        let (l_a_id, l_b_id) = (l_a.id().clone(), l_b.id().clone());
        let lessons = [l_b, l_a]; // ordem inversa de propósito

        let progress = create_progress(Some(l_a_id), 1, 1);
        let next = ProgressionEngine::get_next_lesson(&progress, &lessons);
        assert!(next.is_some());
        assert!(next.unwrap().id().equals(&l_b_id));
    }
}
