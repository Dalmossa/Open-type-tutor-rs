//! Entidade Progress — port de `src/domain/entities/Progress.ts`.
//!
//! PRD §22: progresso curricular do usuário (lição atual, nível, contagem de
//! lições concluídas). Imutável; `complete_lesson` injeta o clock (ADR-029).

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::errors::ValidationError;
use crate::value_objects::SessionId;
use crate::wire::to_iso_string;

/// Parâmetros de criação — espelho de `ProgressProps`.
#[derive(Debug, Clone)]
pub struct ProgressProps {
    pub id: Option<SessionId>,
    pub user_id: SessionId,
    pub current_lesson_id: SessionId,
    pub current_level: i64,
    pub completed_lessons: i64,
    pub last_completed_at: Option<DateTime<Utc>>,
}

/// DTO de resposta — espelho de `ProgressDTO`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressDto {
    pub id: String,
    pub user_id: String,
    pub current_lesson_id: String,
    pub current_level: i64,
    pub completed_lessons: i64,
    pub last_completed_at: Option<String>,
}

/// Progresso do usuário. Imutável.
#[derive(Debug, Clone)]
pub struct Progress {
    id: SessionId,
    user_id: SessionId,
    current_lesson_id: SessionId,
    current_level: i64,
    completed_lessons: i64,
    last_completed_at: Option<DateTime<Utc>>,
}

impl Progress {
    /// Cria um Progress validado.
    pub fn create(props: ProgressProps) -> Result<Self, ValidationError> {
        if props.current_level < 1 {
            return Err(ValidationError::new("Nível deve ser maior ou igual a 1"));
        }
        if props.completed_lessons < 0 {
            return Err(ValidationError::new(
                "Completed lessons não pode ser negativo",
            ));
        }
        Ok(Self {
            id: props.id.unwrap_or_else(SessionId::generate),
            user_id: props.user_id,
            current_lesson_id: props.current_lesson_id,
            current_level: props.current_level,
            completed_lessons: props.completed_lessons,
            last_completed_at: props.last_completed_at,
        })
    }

    /// PRD §22 - conclui a lição atual e aponta para a próxima (clock injetado:
    /// na referência, `new Date()` interno).
    pub fn complete_lesson(&self, next_lesson_id: SessionId, now: DateTime<Utc>) -> Self {
        Self {
            id: self.id.clone(),
            user_id: self.user_id.clone(),
            current_lesson_id: next_lesson_id,
            current_level: self.current_level,
            completed_lessons: self.completed_lessons + 1,
            last_completed_at: Some(now),
        }
    }

    /// PRD §22 - avança um nível (imutável).
    pub fn advance_level(&self) -> Self {
        Self {
            current_level: self.current_level + 1,
            ..self.clone()
        }
    }

    pub fn set_level(&self, level: i64) -> Result<Self, ValidationError> {
        if level < 1 {
            return Err(ValidationError::new("Nível deve ser maior ou igual a 1"));
        }
        Ok(Self {
            current_level: level,
            ..self.clone()
        })
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    pub fn user_id(&self) -> &SessionId {
        &self.user_id
    }

    pub fn current_lesson_id(&self) -> &SessionId {
        &self.current_lesson_id
    }

    pub fn current_level(&self) -> i64 {
        self.current_level
    }

    pub fn completed_lessons(&self) -> i64 {
        self.completed_lessons
    }

    pub fn last_completed_at(&self) -> Option<DateTime<Utc>> {
        self.last_completed_at
    }

    pub fn equals(&self, other: &Progress) -> bool {
        self.user_id.equals(other.user_id())
    }

    pub fn to_dto(&self) -> ProgressDto {
        ProgressDto {
            id: self.id.value().to_string(),
            user_id: self.user_id.value().to_string(),
            current_lesson_id: self.current_lesson_id.value().to_string(),
            current_level: self.current_level,
            completed_lessons: self.completed_lessons,
            last_completed_at: self.last_completed_at.map(to_iso_string),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn lesson_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440001").unwrap()
    }

    fn base() -> Progress {
        Progress::create(ProgressProps {
            id: None,
            user_id: user_id(),
            current_lesson_id: lesson_id(),
            current_level: 1,
            completed_lessons: 0,
            last_completed_at: None,
        })
        .unwrap()
    }

    #[test]
    fn prd22_deve_criar_progress_com_campos_obrigatorios() {
        let progress = base();
        assert!(progress.user_id().equals(&user_id()));
        assert!(progress.current_lesson_id().equals(&lesson_id()));
        assert_eq!(progress.current_level(), 1);
        assert_eq!(progress.completed_lessons(), 0);
        assert!(progress.last_completed_at().is_none());
    }

    #[test]
    fn prd22_deve_gerar_id_automaticamente_se_nao_fornecido() {
        assert!(SessionId::parse(base().id().value()).is_ok());
    }

    #[test]
    fn prd22_deve_incrementar_completed_lessons_ao_concluir_licao() {
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap();
        let progress = base().complete_lesson(lesson_id(), now);
        assert_eq!(progress.completed_lessons(), 1);
        assert_eq!(progress.last_completed_at(), Some(now));
    }

    #[test]
    fn prd22_deve_atualizar_current_lesson_id_ao_concluir_licao() {
        let next = SessionId::generate();
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap();
        let progress = base().complete_lesson(next.clone(), now);
        assert!(progress.current_lesson_id().equals(&next));
    }

    #[test]
    fn prd22_deve_permitir_avancar_de_nivel() {
        let progress = Progress::create(ProgressProps {
            id: None,
            user_id: user_id(),
            current_lesson_id: lesson_id(),
            current_level: 1,
            completed_lessons: 5,
            last_completed_at: None,
        })
        .unwrap()
        .advance_level();
        assert_eq!(progress.current_level(), 2);
    }

    #[test]
    fn prd22_deve_lancar_erro_para_nivel_menor_que_1() {
        let err = Progress::create(ProgressProps {
            id: None,
            user_id: user_id(),
            current_lesson_id: lesson_id(),
            current_level: 0,
            completed_lessons: 0,
            last_completed_at: None,
        })
        .unwrap_err();
        assert_eq!(err.to_string(), "Nível deve ser maior ou igual a 1");

        assert_eq!(
            base().set_level(0).unwrap_err().to_string(),
            "Nível deve ser maior ou igual a 1"
        );
    }

    #[test]
    fn prd22_deve_lancar_erro_para_completed_lessons_negativo() {
        let err = Progress::create(ProgressProps {
            id: None,
            user_id: user_id(),
            current_lesson_id: lesson_id(),
            current_level: 1,
            completed_lessons: -1,
            last_completed_at: None,
        })
        .unwrap_err();
        assert_eq!(err.to_string(), "Completed lessons não pode ser negativo");
    }

    #[test]
    fn prd22_progress_com_mesmo_user_id_devem_ser_iguais() {
        let p1 = base();
        let p2 = Progress::create(ProgressProps {
            id: None,
            user_id: user_id(),
            current_lesson_id: lesson_id(),
            current_level: 2,
            completed_lessons: 10,
            last_completed_at: Some(Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()),
        })
        .unwrap();
        assert!(p1.equals(&p2));
    }

    #[test]
    fn prd22_progress_com_user_ids_diferentes_nao_devem_ser_iguais() {
        let p2 = Progress::create(ProgressProps {
            id: None,
            user_id: SessionId::generate(),
            current_lesson_id: lesson_id(),
            current_level: 1,
            completed_lessons: 0,
            last_completed_at: None,
        })
        .unwrap();
        assert!(!base().equals(&p2));
    }

    #[test]
    fn prd22_to_dto_retorna_dados_corretos() {
        let progress = Progress::create(ProgressProps {
            id: None,
            user_id: user_id(),
            current_lesson_id: lesson_id(),
            current_level: 3,
            completed_lessons: 10,
            last_completed_at: Some(Utc.with_ymd_and_hms(2024, 1, 15, 10, 0, 0).unwrap()),
        })
        .unwrap();

        let json = serde_json::to_value(progress.to_dto()).unwrap();
        assert_eq!(json["userId"], user_id().value());
        assert_eq!(json["currentLessonId"], lesson_id().value());
        assert_eq!(json["currentLevel"], 3);
        assert_eq!(json["completedLessons"], 10);
        assert_eq!(json["lastCompletedAt"], "2024-01-15T10:00:00.000Z");
    }
}
