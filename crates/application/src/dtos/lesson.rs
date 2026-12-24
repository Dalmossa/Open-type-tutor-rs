//! DTOs de lição — espelhos de `src/application/dtos/LessonDTOs.ts`.
//!
//! As respostas reusam os DTOs de domínio (`LessonDto`); o filtro de entrada
//! traz o enum de wire para `type` (mesmo padrão de `EventTypeInput`).

use serde::Deserialize;

/// Filtro de `GET /lessons` — `ListLessonsDTO` da referência (todos opcionais).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListLessonsDto {
    pub level: Option<i64>,
    pub r#type: Option<LessonTypeInput>,
    pub layout: Option<String>,
}

/// `LessonDTO['type']` no fio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum LessonTypeInput {
    #[serde(rename = "INTRODUCTION")]
    Introduction,
    #[serde(rename = "PRACTICE")]
    Practice,
    #[serde(rename = "REINFORCEMENT")]
    Reinforcement,
    #[serde(rename = "ASSESSMENT")]
    Assessment,
}

impl LessonTypeInput {
    pub fn to_domain(&self) -> domain::entities::LessonType {
        match self {
            Self::Introduction => domain::entities::LessonType::Introduction,
            Self::Practice => domain::entities::LessonType::Practice,
            Self::Reinforcement => domain::entities::LessonType::Reinforcement,
            Self::Assessment => domain::entities::LessonType::Assessment,
        }
    }
}
