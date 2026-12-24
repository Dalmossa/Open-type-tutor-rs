//! `SqliteAdminSettingsRepository` — port de
//! `TypeOrmAdminSettingsRepository.ts`.
//!
//! Singleton por instalação (`id = 1`); booleano `macroBreakEnabled` 0/1.
//!
//! **Formato de `updatedAt`:** a referência é mista — o seed gravou
//! `YYYY-MM-DD HH:MM:SS` (datetime do TypeORM) e o repositório grava
//! `toISOString()`. Este port grava **`YYYY-MM-DD HH:MM:SS` UTC** (formato do
//! seed, como orientado no escopo do F3) e a coluna nunca é lida para o
//! domínio (`AdminSettings` não a carrega). A divergência com o
//! `TypeOrmAdminSettingsRepository.toRow` está registrada no TASK_PROGRESS.

use chrono::{DateTime, Utc};
use domain::entities::{AdminSettings, AdminSettingsDto};
use domain::errors::RepoError;
use domain::repositories::AdminSettingsRepository;

use super::{SharedConnection, bool_to_i64, i64_to_bool, lock_conn};

/// Formato datetime do TypeORM (seed de origem): `YYYY-MM-DD HH:MM:SS` UTC.
const TYPEORM_DATETIME_FORMAT: &str = "%Y-%m-%d %H:%M:%S";

pub fn typeorm_datetime(date: DateTime<Utc>) -> String {
    date.format(TYPEORM_DATETIME_FORMAT).to_string()
}

fn from_row(
    macro_break_enabled: i64,
    macro_lessons_threshold: i64,
    macro_break_duration_ms: i64,
    micro_block_duration_ms: i64,
    micro_break_duration_ms: i64,
) -> AdminSettings {
    AdminSettings::from_dto(&AdminSettingsDto {
        macro_break_enabled: i64_to_bool(macro_break_enabled),
        macro_lessons_threshold,
        macro_break_duration_ms,
        micro_block_duration_ms,
        micro_break_duration_ms,
    })
}

pub struct SqliteAdminSettingsRepository {
    conn: SharedConnection,
}

impl SqliteAdminSettingsRepository {
    pub fn new(conn: SharedConnection) -> Self {
        Self { conn }
    }
}

impl AdminSettingsRepository for SqliteAdminSettingsRepository {
    fn find(&self) -> Result<Option<AdminSettings>, RepoError> {
        let conn = lock_conn(&self.conn);
        let mut stmt = conn
            .prepare("SELECT macroBreakEnabled, macroLessonsThreshold, macroBreakDurationMs, microBlockDurationMs, microBreakDurationMs FROM admin_settings WHERE id = 1")
            .map_err(|e| RepoError::new(format!("admin_settings: preparar consulta ({e})")))?;
        let mut rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })
            .map_err(|e| RepoError::new(format!("admin_settings: consultar ({e})")))?;

        match rows.next() {
            Some(Ok(row)) => Ok(Some(from_row(row.0, row.1, row.2, row.3, row.4))),
            Some(Err(e)) => Err(RepoError::new(format!("admin_settings: ler linha ({e})"))),
            None => Ok(None),
        }
    }

    fn save(&self, settings: &AdminSettings) -> Result<(), RepoError> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO admin_settings (id, macroBreakEnabled, macroLessonsThreshold, macroBreakDurationMs, microBlockDurationMs, microBreakDurationMs, updatedAt)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               macroBreakEnabled = excluded.macroBreakEnabled,
               macroLessonsThreshold = excluded.macroLessonsThreshold,
               macroBreakDurationMs = excluded.macroBreakDurationMs,
               microBlockDurationMs = excluded.microBlockDurationMs,
               microBreakDurationMs = excluded.microBreakDurationMs,
               updatedAt = excluded.updatedAt",
            rusqlite::params![
                bool_to_i64(settings.macro_break_enabled()),
                settings.macro_lessons_threshold(),
                settings.macro_break_duration_ms(),
                settings.micro_block_duration_ms(),
                settings.micro_break_duration_ms(),
                typeorm_datetime(Utc::now()),
            ],
        )
        .map_err(|e| RepoError::new(format!("admin_settings: salvar ({e})")))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::test_support::memory_connection;
    use domain::entities::AdminSettingsProps;

    #[test]
    fn rn33_save_e_find_singleton_id_1() {
        let conn = memory_connection();
        let repo = SqliteAdminSettingsRepository::new(conn);

        // Sem linha persistida: find devolve None (o caso de uso usa o
        // fallback da fábrica — GetAdminSettings).
        assert!(repo.find().unwrap().is_none());

        let settings = AdminSettings::create(AdminSettingsProps {
            macro_break_enabled: Some(false),
            macro_lessons_threshold: Some(5),
            macro_break_duration_ms: Some(7_200_000),
            micro_block_duration_ms: Some(600_000),
            micro_break_duration_ms: Some(120_000),
        });
        repo.save(&settings).unwrap();

        let found = repo.find().unwrap().expect("encontrado");
        assert!(!found.macro_break_enabled());
        assert_eq!(found.macro_lessons_threshold(), 5);
        assert_eq!(found.macro_break_duration_ms(), 7_200_000);
        assert_eq!(found.micro_block_duration_ms(), 600_000);
        assert_eq!(found.micro_break_duration_ms(), 120_000);
    }

    #[test]
    fn rn33_save_e_upsert_no_singleton() {
        let conn = memory_connection();
        let repo = SqliteAdminSettingsRepository::new(conn);

        repo.save(&AdminSettings::create(AdminSettingsProps::default()))
            .unwrap();
        repo.save(&AdminSettings::create(AdminSettingsProps {
            macro_lessons_threshold: Some(9),
            ..AdminSettingsProps::default()
        }))
        .unwrap();

        let found = repo.find().unwrap().unwrap();
        assert_eq!(found.macro_lessons_threshold(), 9);
        // Uma única linha (singleton).
        let conn = lock_conn(&repo.conn);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM admin_settings", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn rn33_updated_at_em_formato_typeorm_e_booleano_0_1() {
        let conn = memory_connection();
        let repo = SqliteAdminSettingsRepository::new(conn);
        repo.save(&AdminSettings::create(AdminSettingsProps {
            macro_break_enabled: Some(false),
            ..AdminSettingsProps::default()
        }))
        .unwrap();

        let conn = lock_conn(&repo.conn);
        let (updated_at, enabled): (String, i64) = conn
            .query_row(
                "SELECT updatedAt, macroBreakEnabled FROM admin_settings WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        // Formato `YYYY-MM-DD HH:MM:SS` (sem T, sem Z, sem millis).
        assert_eq!(updated_at.len(), 19);
        assert!(updated_at.contains(' '));
        assert!(!updated_at.contains('T'));
        assert_eq!(enabled, 0);
    }

    #[test]
    fn typeorm_datetime_formata_utc() {
        let date = DateTime::parse_from_rfc3339("2026-09-26T14:13:45.123Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(typeorm_datetime(date), "2026-09-26 14:13:45");
    }
}
