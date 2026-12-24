//! ListLessons + GetLesson — port de
//! `src/application/use-cases/{ListLessons,GetLesson}.ts`.
//!
//! ListLessons: filtro de nível/tipo/layout; layout do filtro ou do perfil do
//! usuário (default ABNT2); sem nível, busca tudo e filtra em memória
//! (paridade com o `filter` da referência).

use std::sync::Arc;

use domain::entities::LessonDto;
use domain::errors::DomainError;
use domain::repositories::{LessonRepository, UserProfileRepository};
use domain::value_objects::{Layout, SessionId};

use crate::dtos::lesson::ListLessonsDto;
use crate::error::UseCaseError;

pub struct ListLessons {
    lesson_repository: Arc<dyn LessonRepository>,
    profile_repository: Arc<dyn UserProfileRepository>,
}

impl ListLessons {
    pub fn new(
        lesson_repository: Arc<dyn LessonRepository>,
        profile_repository: Arc<dyn UserProfileRepository>,
    ) -> Self {
        Self {
            lesson_repository,
            profile_repository,
        }
    }

    pub fn execute(
        &self,
        auth_user_id: &str,
        filters: &ListLessonsDto,
    ) -> Result<Vec<LessonDto>, UseCaseError> {
        let layout = match &filters.layout {
            Some(layout) => Layout::create(layout).map_err(UseCaseError::Validation)?,
            None => self.active_layout(auth_user_id)?,
        };

        let lessons: Vec<domain::entities::Lesson> = match filters.level {
            Some(level) => match filters.r#type {
                Some(r#type) => self
                    .lesson_repository
                    .find_by_level_and_type_and_layout(level, r#type.to_domain(), layout)
                    .map_err(UseCaseError::Storage)?,
                None => self
                    .lesson_repository
                    .find_by_level_and_layout(level, layout)
                    .map_err(UseCaseError::Storage)?,
            },
            None => {
                let all = self
                    .lesson_repository
                    .find_all()
                    .map_err(UseCaseError::Storage)?;
                all.into_iter()
                    .filter(|lesson| match filters.r#type {
                        Some(r#type) => {
                            lesson.r#type() == r#type.to_domain() && lesson.layout().equals(&layout)
                        }
                        None => lesson.layout().equals(&layout),
                    })
                    .collect()
            }
        };

        Ok(lessons.iter().map(|lesson| lesson.to_dto()).collect())
    }

    fn active_layout(&self, auth_user_id: &str) -> Result<Layout, UseCaseError> {
        let user_id = SessionId::parse(auth_user_id).map_err(UseCaseError::Validation)?;
        let profile = self
            .profile_repository
            .find_by_user_id(&user_id)
            .map_err(UseCaseError::Storage)?;
        Ok(profile
            .as_ref()
            .map(|p| p.active_layout())
            .unwrap_or(Layout::Abnt2))
    }
}

pub struct GetLesson {
    lesson_repository: Arc<dyn LessonRepository>,
}

impl GetLesson {
    pub fn new(lesson_repository: Arc<dyn LessonRepository>) -> Self {
        Self { lesson_repository }
    }

    pub fn execute(&self, lesson_id: &str) -> Result<LessonDto, UseCaseError> {
        let id = SessionId::parse(lesson_id).map_err(UseCaseError::Validation)?;
        let lesson = self
            .lesson_repository
            .find_by_id(&id)
            .map_err(UseCaseError::Storage)?
            .ok_or_else(|| {
                UseCaseError::Domain(DomainError::LessonNotFound(
                    "Lição não encontrada".to_string(),
                ))
            })?;
        Ok(lesson.to_dto())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{FakeLessonRepository, FakeUserProfileRepository};
    use domain::entities::{
        Lesson, LessonDifficulty, LessonProps, LessonType, UserProfile, UserProfileProps,
    };

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";

    fn lesson(id_suffix: u8, level: i64, r#type: LessonType, layout: &str) -> Lesson {
        Lesson::create(LessonProps {
            id: Some(
                SessionId::parse(&format!("{id_suffix:08}-1111-4111-8111-111111111111")).unwrap(),
            ),
            level,
            title: "Lição".to_string(),
            content: "aaa".to_string(),
            target_keys: vec!["a".to_string()],
            difficulty: LessonDifficulty::Guided,
            r#type,
            layout: Layout::create(layout).unwrap(),
            pedagogical_phase: None,
            lesson_in_phase: None,
        })
        .unwrap()
    }

    #[test]
    fn get_lesson_retorna_dto_ou_not_found() {
        let lessons = Arc::new(FakeLessonRepository::default());
        let target = lesson(0x10, 1, LessonType::Practice, "ABNT2");
        let target_id = target.id().value().to_string();
        lessons.with_lesson(target);
        let use_case = GetLesson::new(lessons);

        let dto = use_case.execute(&target_id).unwrap();
        assert_eq!(dto.id, target_id);

        let err = use_case
            .execute("550e8400-e29b-41d4-a716-446655440099")
            .unwrap_err();
        assert!(matches!(
            err,
            UseCaseError::Domain(DomainError::LessonNotFound(_))
        ));
    }

    #[test]
    fn list_lessons_filtra_por_layout_do_perfil() {
        let lessons = Arc::new(FakeLessonRepository::default());
        let profiles = Arc::new(FakeUserProfileRepository::default());
        lessons.with_lesson(lesson(0x01, 1, LessonType::Practice, "ABNT2"));
        lessons.with_lesson(lesson(0x02, 1, LessonType::Practice, "US-INTERNATIONAL"));
        profiles.with_profile(
            UserProfile::create(UserProfileProps {
                user_id: SessionId::parse(USER_ID).unwrap(),
                active_layout: Some(Layout::create("US-INTERNATIONAL").unwrap()),
                current_level: None,
                timezone: None,
            })
            .unwrap(),
        );
        let use_case = ListLessons::new(lessons, profiles);

        let result = use_case
            .execute(USER_ID, &ListLessonsDto::default())
            .unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].layout, "US-INTERNATIONAL");
    }

    #[test]
    fn list_lessons_sem_perfil_usa_abnt2() {
        let lessons = Arc::new(FakeLessonRepository::default());
        let profiles = Arc::new(FakeUserProfileRepository::default());
        lessons.with_lesson(lesson(0x01, 1, LessonType::Practice, "ABNT2"));
        lessons.with_lesson(lesson(0x02, 1, LessonType::Practice, "US-INTERNATIONAL"));
        let use_case = ListLessons::new(lessons, profiles);

        let result = use_case
            .execute(USER_ID, &ListLessonsDto::default())
            .unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].layout, "ABNT2");
    }

    #[test]
    fn list_lessons_filtra_por_nivel_e_tipo() {
        let lessons = Arc::new(FakeLessonRepository::default());
        let profiles = Arc::new(FakeUserProfileRepository::default());
        lessons.with_lesson(lesson(0x01, 1, LessonType::Practice, "ABNT2"));
        lessons.with_lesson(lesson(0x02, 2, LessonType::Practice, "ABNT2"));
        lessons.with_lesson(lesson(0x03, 1, LessonType::Reinforcement, "ABNT2"));
        let use_case = ListLessons::new(lessons, profiles);

        // Sem filtros: tudo do layout.
        assert_eq!(
            use_case
                .execute(USER_ID, &ListLessonsDto::default())
                .unwrap()
                .len(),
            3
        );

        // Por nível (caminho do repositório).
        let filters = ListLessonsDto {
            level: Some(1),
            r#type: None,
            layout: None,
        };
        assert_eq!(use_case.execute(USER_ID, &filters).unwrap().len(), 2);

        // Por nível + tipo.
        let filters = ListLessonsDto {
            level: Some(1),
            r#type: Some(crate::dtos::lesson::LessonTypeInput::Reinforcement),
            layout: None,
        };
        let result = use_case.execute(USER_ID, &filters).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].r#type, LessonType::Reinforcement);

        // Sem nível, com tipo (caminho do filter em memória).
        let filters = ListLessonsDto {
            level: None,
            r#type: Some(crate::dtos::lesson::LessonTypeInput::Practice),
            layout: None,
        };
        assert_eq!(use_case.execute(USER_ID, &filters).unwrap().len(), 2);
    }

    #[test]
    fn list_lessons_rejeita_layout_invalido() {
        let lessons = Arc::new(FakeLessonRepository::default());
        let profiles = Arc::new(FakeUserProfileRepository::default());
        let use_case = ListLessons::new(lessons, profiles);
        let filters = ListLessonsDto {
            level: None,
            r#type: None,
            layout: Some("QWERTZ".to_string()),
        };
        assert!(use_case.execute(USER_ID, &filters).is_err());
    }
}
