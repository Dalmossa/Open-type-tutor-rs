//! `SqliteLessonRepository` — port de `TypeOrmLessonRepository.ts`.
//!
//! `targetKeys` é coluna JSON (array camelCase de strings); as consultas da
//! referência não declaram `order` — o SQLite devolve em ordem de rowid
//! (inserção), o mesmo que better-sqlite3 devolve para o TypeORM.
//! RN25: colunas `pedagogicalPhase`/`lessonInPhase` nullable.

use domain::entities::{Lesson, LessonProps};
use domain::errors::RepoError;
use domain::repositories::LessonRepository;
use domain::value_objects::{Layout, SessionId};
use rusqlite::{Connection, params};

use super::{
    SharedConnection, from_json_text, lock_conn, parse_layout, parse_lesson_difficulty,
    parse_lesson_type, parse_phase, to_json_text,
};

type LessonRow = (
    String,
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<i64>,
);

fn from_row(row: LessonRow) -> Result<Lesson, RepoError> {
    let (
        id,
        level,
        title,
        content,
        target_keys,
        difficulty,
        r#type,
        layout,
        phase,
        lesson_in_phase,
    ) = row;
    let target_keys: Vec<String> = from_json_text(&target_keys, "lessons.targetKeys")?;
    Lesson::create(LessonProps {
        id: Some(SessionId::parse(&id).map_err(|e| RepoError::new(e.to_string()))?),
        level,
        title,
        content,
        target_keys,
        difficulty: parse_lesson_difficulty(&difficulty)?,
        r#type: parse_lesson_type(&r#type)?,
        layout: parse_layout(&layout)?,
        pedagogical_phase: match phase {
            Some(phase) => Some(parse_phase(&phase, "lessons.pedagogicalPhase")?),
            None => None,
        },
        lesson_in_phase,
    })
    .map_err(|e| RepoError::new(e.to_string()))
}

fn query_lessons(
    conn: &Connection,
    where_sql: &str,
    filters: &[&str],
    args: impl rusqlite::Params,
) -> Result<Vec<Lesson>, RepoError> {
    let where_clause = if filters.is_empty() {
        where_sql.to_string()
    } else {
        format!("{where_sql} AND {}", filters.join(" AND "))
    };
    let sql = format!(
        "SELECT id, level, title, content, targetKeys, difficulty, type, layout, pedagogicalPhase, lessonInPhase FROM lessons WHERE {where_clause}"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| RepoError::new(format!("lessons: preparar consulta ({e})")))?;
    let rows = stmt
        .query_map(args, |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<i64>>(9)?,
            ))
        })
        .map_err(|e| RepoError::new(format!("lessons: consultar ({e})")))?;

    let mut lessons = Vec::new();
    for row in rows {
        let row = row.map_err(|e| RepoError::new(format!("lessons: ler linha ({e})")))?;
        lessons.push(from_row(row)?);
    }
    Ok(lessons)
}

pub struct SqliteLessonRepository {
    conn: SharedConnection,
}

impl SqliteLessonRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl LessonRepository for SqliteLessonRepository {
    fn save(&self, lesson: &Lesson) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        let target_keys_json = to_json_text(lesson.target_keys(), "lessons.targetKeys")?;
        conn.execute(
            "INSERT INTO lessons (id, level, title, content, targetKeys, difficulty, type, layout, pedagogicalPhase, lessonInPhase)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
               level = excluded.level,
               title = excluded.title,
               content = excluded.content,
               targetKeys = excluded.targetKeys,
               difficulty = excluded.difficulty,
               type = excluded.type,
               layout = excluded.layout,
               pedagogicalPhase = excluded.pedagogicalPhase,
               lessonInPhase = excluded.lessonInPhase",
            params![
                lesson.id().value(),
                lesson.level(),
                lesson.title(),
                lesson.content(),
                target_keys_json,
                difficulty_wire(lesson.difficulty()),
                type_wire(lesson.r#type()),
                lesson.layout().value(),
                lesson.pedagogical_phase().map(|phase| phase.value().to_string()),
                lesson.lesson_in_phase(),
            ],
        )
        .map_err(|e| RepoError::new(format!("lessons: salvar ({e})")))?;
        Ok(())
    }

    fn find_by_id(&self, id: &SessionId) -> Result<Option<Lesson>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut lessons = query_lessons(&conn, "id = ?1", &[], params![id.value()])?;
        Ok(lessons.pop())
    }

    fn find_by_level_and_layout(
        &self,
        level: i64,
        layout: Layout,
    ) -> Result<Vec<Lesson>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_lessons(
            &conn,
            "level = ?1",
            &["layout = ?2"],
            params![level, layout.value()],
        )
    }

    fn find_by_level_and_type_and_layout(
        &self,
        level: i64,
        r#type: domain::entities::LessonType,
        layout: Layout,
    ) -> Result<Vec<Lesson>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_lessons(
            &conn,
            "level = ?1",
            &["type = ?2", "layout = ?3"],
            params![level, type_wire(r#type), layout.value()],
        )
    }

    fn find_all(&self) -> Result<Vec<Lesson>, RepoError> {
        let conn = lock_conn(&self.conn);
        query_lessons(&conn, "id IS NOT NULL", &[], params![])
    }
}

fn difficulty_wire(difficulty: domain::entities::LessonDifficulty) -> &'static str {
    match difficulty {
        domain::entities::LessonDifficulty::Guided => "GUIDED",
        domain::entities::LessonDifficulty::Reinforcement => "REINFORCEMENT",
        domain::entities::LessonDifficulty::Free => "FREE",
    }
}

fn type_wire(r#type: domain::entities::LessonType) -> &'static str {
    match r#type {
        domain::entities::LessonType::Introduction => "INTRODUCTION",
        domain::entities::LessonType::Practice => "PRACTICE",
        domain::entities::LessonType::Reinforcement => "REINFORCEMENT",
        domain::entities::LessonType::Assessment => "ASSESSMENT",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection_seeded;
    use domain::entities::{LessonDifficulty, LessonType};
    use domain::value_objects::PedagogicalPhase;

    fn lesson(
        id_suffix: u8,
        level: i64,
        r#type: LessonType,
        phase: Option<&str>,
        lip: Option<i64>,
    ) -> Lesson {
        Lesson::create(LessonProps {
            id: Some(
                SessionId::parse(&format!("9f1d1b40-0000-4000-8000-{id_suffix:012}")).unwrap(),
            ),
            level,
            title: "Lição de teste".to_string(),
            content: "asdf jkl;".to_string(),
            target_keys: vec!["a".to_string(), "s".to_string()],
            difficulty: LessonDifficulty::Guided,
            r#type,
            layout: Layout::create("ABNT2").unwrap(),
            pedagogical_phase: phase.map(|p| PedagogicalPhase::create(p).unwrap()),
            lesson_in_phase: lip,
        })
        .unwrap()
    }

    #[test]
    fn rn25_seeds_do_curriculo_ficam_acessiveis() {
        // Os 107 lições do seed (dump da referência) estão no banco migrado.
        let conn = memory_connection_seeded();
        let repo = SqliteLessonRepository::new(conn);
        let all = repo.find_all().unwrap();
        assert_eq!(all.len(), 107);

        let ergonomic = repo
            .find_by_level_and_type_and_layout(
                1,
                LessonType::Practice,
                Layout::create("ABNT2").unwrap(),
            )
            .unwrap();
        assert!(!ergonomic.is_empty());
    }

    #[test]
    fn rn24_save_e_find_round_trip_com_fase_e_target_keys_json() {
        let conn = memory_connection_seeded();
        let repo = SqliteLessonRepository::new(conn);

        let target = lesson(
            0x01,
            2,
            LessonType::Reinforcement,
            Some("HOME_ROW"),
            Some(3),
        );
        repo.save(&target).unwrap();

        let found = repo.find_by_id(target.id()).unwrap().expect("encontrada");
        assert!(found.equals(&target));
        assert_eq!(found.level(), 2);
        assert_eq!(found.target_keys(), ["a", "s"]);
        assert_eq!(
            found.pedagogical_phase().unwrap(),
            PedagogicalPhase::HomeRow
        );
        assert_eq!(found.lesson_in_phase(), Some(3));
        assert_eq!(found.r#type(), LessonType::Reinforcement);
    }

    #[test]
    fn rn24_save_e_upsert_por_id() {
        let conn = memory_connection_seeded();
        let repo = SqliteLessonRepository::new(conn);

        let target = lesson(0x02, 1, LessonType::Practice, None, None);
        repo.save(&target).unwrap();

        let updated = Lesson::create(LessonProps {
            id: Some(target.id().clone()),
            level: 5,
            title: "Título novo".to_string(),
            content: "conteúdo novo".to_string(),
            target_keys: vec!["z".to_string()],
            difficulty: LessonDifficulty::Free,
            r#type: LessonType::Assessment,
            layout: Layout::create("US-INTERNATIONAL").unwrap(),
            pedagogical_phase: None,
            lesson_in_phase: None,
        })
        .unwrap();
        repo.save(&updated).unwrap();

        let found = repo.find_by_id(target.id()).unwrap().unwrap();
        assert_eq!(found.level(), 5);
        assert_eq!(found.title(), "Título novo");
        assert_eq!(found.layout().value(), "US-INTERNATIONAL");
    }

    #[test]
    fn find_by_level_and_layout_filtra() {
        let conn = memory_connection_seeded();
        let repo = SqliteLessonRepository::new(conn);
        repo.save(&lesson(0x03, 9, LessonType::Practice, None, None))
            .unwrap();

        let level_9 = repo
            .find_by_level_and_layout(9, Layout::create("ABNT2").unwrap())
            .unwrap();
        assert_eq!(level_9.len(), 1);
        assert!(
            repo.find_by_level_and_layout(9, Layout::create("US-INTERNATIONAL").unwrap())
                .unwrap()
                .is_empty()
        );
    }
}
