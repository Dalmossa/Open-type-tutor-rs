//! Entidade Lesson — port de `src/domain/entities/Lesson.ts`.
//!
//! PRD §8: unidade curricular (nível, teclas-alvo, tipo, dificuldade, fase
//! pedagógica). Imutável; `title` é normalizado (trim) na criação.

use serde::Serialize;

use crate::errors::ValidationError;
use crate::value_objects::{Layout, PedagogicalPhase, SessionId};

/// Tipo da lição (valores de wire idênticos aos da referência).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum LessonType {
    #[serde(rename = "INTRODUCTION")]
    Introduction,
    #[serde(rename = "PRACTICE")]
    Practice,
    #[serde(rename = "REINFORCEMENT")]
    Reinforcement,
    #[serde(rename = "ASSESSMENT")]
    Assessment,
}

/// Dificuldade da lição.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum LessonDifficulty {
    #[serde(rename = "GUIDED")]
    Guided,
    #[serde(rename = "REINFORCEMENT")]
    Reinforcement,
    #[serde(rename = "FREE")]
    Free,
}

/// Parâmetros de criação — espelho de `LessonProps`.
#[derive(Debug, Clone)]
pub struct LessonProps {
    pub id: Option<SessionId>,
    pub level: i64,
    pub title: String,
    pub content: String,
    pub target_keys: Vec<String>,
    pub difficulty: LessonDifficulty,
    pub r#type: LessonType,
    pub layout: Layout,
    pub pedagogical_phase: Option<PedagogicalPhase>,
    pub lesson_in_phase: Option<i64>,
}

/// DTO de resposta — espelho de `LessonDTO` (campos nullable como `null`,
/// nunca omitidos).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonDto {
    pub id: String,
    pub level: i64,
    pub title: String,
    pub content: String,
    pub target_keys: Vec<String>,
    pub difficulty: LessonDifficulty,
    pub r#type: LessonType,
    pub layout: String,
    pub pedagogical_phase: Option<String>,
    pub lesson_in_phase: Option<i64>,
}

/// Lição do currículo. Imutável.
#[derive(Debug, Clone)]
pub struct Lesson {
    id: SessionId,
    level: i64,
    title: String,
    content: String,
    target_keys: Vec<String>,
    difficulty: LessonDifficulty,
    r#type: LessonType,
    layout: Layout,
    pedagogical_phase: Option<PedagogicalPhase>,
    lesson_in_phase: Option<i64>,
}

impl Lesson {
    /// Cria uma lição validada (mensagens idênticas às da referência). Em Rust,
    /// tipo/dificuldade/layout/fase são enums/VOs válidos por construção.
    pub fn create(props: LessonProps) -> Result<Self, ValidationError> {
        if props.title.trim().is_empty() {
            return Err(ValidationError::new("Título é obrigatório"));
        }
        if props.content.is_empty() {
            return Err(ValidationError::new("Conteúdo é obrigatório"));
        }
        if props.target_keys.is_empty() {
            return Err(ValidationError::new("Target keys não pode ser vazio"));
        }
        if props.level < 1 {
            return Err(ValidationError::new("Nível deve ser maior ou igual a 1"));
        }
        if props
            .lesson_in_phase
            .is_some_and(|lesson_in_phase| lesson_in_phase < 1)
        {
            return Err(ValidationError::new(
                "Número da lição na fase deve ser maior ou igual a 1",
            ));
        }

        Ok(Self {
            id: props.id.unwrap_or_else(SessionId::generate),
            level: props.level,
            title: props.title.trim().to_string(),
            content: props.content,
            target_keys: props.target_keys,
            difficulty: props.difficulty,
            r#type: props.r#type,
            layout: props.layout,
            pedagogical_phase: props.pedagogical_phase,
            lesson_in_phase: props.lesson_in_phase,
        })
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    pub fn level(&self) -> i64 {
        self.level
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    pub fn target_keys(&self) -> &[String] {
        &self.target_keys
    }

    pub fn difficulty(&self) -> LessonDifficulty {
        self.difficulty
    }

    pub fn r#type(&self) -> LessonType {
        self.r#type
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn pedagogical_phase(&self) -> Option<PedagogicalPhase> {
        self.pedagogical_phase
    }

    pub fn lesson_in_phase(&self) -> Option<i64> {
        self.lesson_in_phase
    }

    pub fn equals(&self, other: &Lesson) -> bool {
        self.id.equals(other.id())
    }

    pub fn to_dto(&self) -> LessonDto {
        LessonDto {
            id: self.id.value().to_string(),
            level: self.level,
            title: self.title.clone(),
            content: self.content.clone(),
            target_keys: self.target_keys.clone(),
            difficulty: self.difficulty,
            r#type: self.r#type,
            layout: self.layout.value().to_string(),
            pedagogical_phase: self.pedagogical_phase.map(|p| p.value().to_string()),
            lesson_in_phase: self.lesson_in_phase,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn abnt2() -> Layout {
        Layout::create("ABNT2").unwrap()
    }

    fn base_props() -> LessonProps {
        LessonProps {
            id: Some(valid_id()),
            level: 1,
            title: "Introdução às teclas centrais".to_string(),
            content: "asdf jkl;".to_string(),
            target_keys: ["a", "s", "d", "f", "j", "k", "l", ";"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            difficulty: LessonDifficulty::Guided,
            r#type: LessonType::Introduction,
            layout: abnt2(),
            pedagogical_phase: None,
            lesson_in_phase: None,
        }
    }

    #[test]
    fn deve_criar_lesson_com_todos_os_campos() {
        // PRD §8 - Lesson entity
        let lesson = Lesson::create(base_props()).unwrap();
        assert!(lesson.id().equals(&valid_id()));
        assert_eq!(lesson.level(), 1);
        assert_eq!(lesson.title(), "Introdução às teclas centrais");
        assert_eq!(lesson.content(), "asdf jkl;");
        assert_eq!(lesson.target_keys().len(), 8);
        assert_eq!(lesson.difficulty(), LessonDifficulty::Guided);
        assert_eq!(lesson.r#type(), LessonType::Introduction);
        assert!(lesson.layout().equals(&abnt2()));
    }

    #[test]
    fn deve_gerar_id_automaticamente_se_nao_fornecido() {
        let mut props = base_props();
        props.id = None;
        let lesson = Lesson::create(props).unwrap();
        assert!(SessionId::parse(lesson.id().value()).is_ok());
    }

    #[test]
    fn deve_aceitar_todos_os_tipos_de_licao() {
        // PRD §8 - tipos: INTRODUCTION, PRACTICE, REINFORCEMENT, ASSESSMENT.
        for r#type in [
            LessonType::Introduction,
            LessonType::Practice,
            LessonType::Reinforcement,
            LessonType::Assessment,
        ] {
            let mut props = base_props();
            props.r#type = r#type;
            assert_eq!(Lesson::create(props).unwrap().r#type(), r#type);
        }
    }

    #[test]
    fn deve_aceitar_todas_as_dificuldades() {
        for difficulty in [
            LessonDifficulty::Guided,
            LessonDifficulty::Reinforcement,
            LessonDifficulty::Free,
        ] {
            let mut props = base_props();
            props.difficulty = difficulty;
            assert_eq!(Lesson::create(props).unwrap().difficulty(), difficulty);
        }
    }

    #[test]
    fn deve_lancar_erro_para_titulo_vazio() {
        let mut props = base_props();
        props.title = "".to_string();
        assert_eq!(
            Lesson::create(props).unwrap_err().to_string(),
            "Título é obrigatório"
        );

        let mut props = base_props();
        props.title = "   ".to_string();
        assert!(Lesson::create(props).is_err());
    }

    #[test]
    fn deve_lancar_erro_para_conteudo_vazio() {
        let mut props = base_props();
        props.content = "".to_string();
        assert_eq!(
            Lesson::create(props).unwrap_err().to_string(),
            "Conteúdo é obrigatório"
        );
    }

    #[test]
    fn deve_lancar_erro_para_target_keys_vazio() {
        let mut props = base_props();
        props.target_keys = vec![];
        assert_eq!(
            Lesson::create(props).unwrap_err().to_string(),
            "Target keys não pode ser vazio"
        );
    }

    #[test]
    fn deve_lancar_erro_para_nivel_menor_que_1() {
        let mut props = base_props();
        props.level = 0;
        assert_eq!(
            Lesson::create(props).unwrap_err().to_string(),
            "Nível deve ser maior ou igual a 1"
        );
    }

    #[test]
    fn deve_rejeitar_lesson_in_phase_menor_que_1() {
        let mut props = base_props();
        props.lesson_in_phase = Some(0);
        assert_eq!(
            Lesson::create(props).unwrap_err().to_string(),
            "Número da lição na fase deve ser maior ou igual a 1"
        );
    }

    #[test]
    fn lessons_com_mesmo_id_devem_ser_iguais() {
        let p1 = base_props();
        let mut p2 = base_props();
        p2.level = 2;
        p2.title = "Outro".to_string();
        p2.content = "def".to_string();
        p2.layout = Layout::create("US-INTERNATIONAL").unwrap();
        assert!(
            Lesson::create(p1)
                .unwrap()
                .equals(&Lesson::create(p2).unwrap())
        );
    }

    #[test]
    fn lessons_com_ids_diferentes_nao_devem_ser_iguais() {
        let mut p1 = base_props();
        let mut p2 = base_props();
        p1.id = None;
        p2.id = None;
        assert!(
            !Lesson::create(p1)
                .unwrap()
                .equals(&Lesson::create(p2).unwrap())
        );
    }

    #[test]
    fn to_dto_retorna_dados_corretos() {
        // PRD §8 - Serialização: difficulty/type/layout como strings de wire;
        // fase e número na fase como null quando ausentes.
        let lesson = Lesson::create(base_props()).unwrap();
        let json = serde_json::to_value(lesson.to_dto()).unwrap();
        assert_eq!(json["id"], valid_id().value());
        assert_eq!(json["level"], 1);
        assert_eq!(json["title"], "Introdução às teclas centrais");
        assert_eq!(json["content"], "asdf jkl;");
        assert_eq!(json["targetKeys"].as_array().unwrap().len(), 8);
        assert_eq!(json["difficulty"], "GUIDED");
        assert_eq!(json["type"], "INTRODUCTION");
        assert_eq!(json["layout"], "ABNT2");
        assert!(json["pedagogicalPhase"].is_null());
        assert!(json["lessonInPhase"].is_null());
    }

    #[test]
    fn to_dto_inclui_fase_pedagogica_quando_presente() {
        let mut props = base_props();
        props.pedagogical_phase = Some(PedagogicalPhase::create("HOME_ROW").unwrap());
        props.lesson_in_phase = Some(2);
        let lesson = Lesson::create(props).unwrap();
        let json = serde_json::to_value(lesson.to_dto()).unwrap();
        assert_eq!(json["pedagogicalPhase"], "HOME_ROW");
        assert_eq!(json["lessonInPhase"], 2);
    }
}
