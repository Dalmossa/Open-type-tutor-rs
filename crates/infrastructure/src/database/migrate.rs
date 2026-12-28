//! Abertura, migração e seeds do banco SQLite (F3.1/F3.2).
//!
//! `open` cria o banco (e o diretório pai), aplica o schema idempotente e os
//! seeds (`INSERT OR IGNORE` por chave primária — reexecução é no-op). Abrir o
//! banco vivo da referência é um no-op de schema: as tabelas já existem com o
//! mesmo shape (ADR-027 + DECISIONS-PENDENTES D1).

use std::path::Path;

use domain::errors::RepoError;
use rusqlite::Connection;

use crate::seeds;

/// Schema final consolidado das 17 migrações da referência (idempotente).
/// Permanece idêntico ao dump da referência (ADR-027); a extensão de refresh
/// tokens vive em `0002_refresh_tokens.sql` (ADR-034) para não quebrar a
/// paridade nem a importação do banco vivo.
const SCHEMA_SQL: &str = include_str!("../../migrations/0001_schema.sql");
const REFRESH_TOKENS_SQL: &str = include_str!("../../migrations/0002_refresh_tokens.sql");

fn repo_err(context: &str, error: rusqlite::Error) -> RepoError {
    RepoError::new(format!("{context}: {error}"))
}

/// Abre (criando se preciso) o banco com schema + seeds aplicados.
pub fn open(db_path: &Path) -> Result<Connection, RepoError> {
    if let Some(parent) = db_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty() && !parent.exists())
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| RepoError::new(format!("criar diretório do banco: {e}")))?;
    }

    let conn = Connection::open(db_path).map_err(|e| repo_err("abrir banco SQLite", e))?;
    conn.execute_batch("PRAGMA journal_mode = WAL;")
        .map_err(|e| repo_err("pragma journal_mode", e))?;
    migrate(&conn)?;
    seed(&conn)?;
    Ok(conn)
}

/// Aplica o schema (idempotente — `IF NOT EXISTS` em tudo): primeiro o
/// schema de paridade com a referência, depois a extensão de refresh tokens.
pub fn migrate(conn: &Connection) -> Result<(), RepoError> {
    conn.execute_batch(SCHEMA_SQL)
        .map_err(|e| repo_err("aplicar schema", e))?;
    conn.execute_batch(REFRESH_TOKENS_SQL)
        .map_err(|e| repo_err("aplicar migração de refresh_tokens", e))?;
    Ok(())
}

/// Aplica os seeds da referência (currículo de lições + admin settings
/// default). `INSERT OR IGNORE`: nunca sobrescreve linha existente (lições são
/// somente-seed na referência; admin settings atualizáveis pelo admin).
pub fn seed(conn: &Connection) -> Result<(), RepoError> {
    for &(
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
    ) in seeds::LESSONS
    {
        conn.execute(
            "INSERT OR IGNORE INTO lessons
                (id, level, title, content, targetKeys, difficulty, type, layout, pedagogicalPhase, lessonInPhase)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params![
                id,
                level,
                title,
                content,
                target_keys,
                difficulty,
                r#type,
                layout,
                phase,
                lesson_in_phase
            ],
        )
        .map_err(|e| repo_err("seed de lição", e))?;
    }

    let (id, macro_break_enabled, threshold, macro_break_ms, block_ms, break_ms, updated_at) =
        seeds::ADMIN_SETTINGS;
    conn.execute(
        "INSERT OR IGNORE INTO admin_settings
            (id, macroBreakEnabled, macroLessonsThreshold, macroBreakDurationMs,
             microBlockDurationMs, microBreakDurationMs, updatedAt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            id,
            macro_break_enabled,
            threshold,
            macro_break_ms,
            block_ms,
            break_ms,
            updated_at
        ],
    )
    .map_err(|e| repo_err("seed de admin_settings", e))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Normaliza DDL para comparação: remove whitespace e o `IF NOT EXISTS`
    /// idempotente (a referência não usa).
    fn normalize_ddl(sql: &str) -> String {
        sql.chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .replace("IFNOTEXISTS", "")
    }

    fn temp_db_path(name: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "opentype_tutor_rs_test_{name}_{}_{name}.sqlite",
            std::process::id()
        ));
        // Limpa resquícios de execuções anteriores.
        for suffix in ["", "-wal", "-shm"] {
            let stale = path.with_file_name(format!(
                "{}{suffix}",
                path.file_name().unwrap().to_string_lossy()
            ));
            let _ = std::fs::remove_file(stale);
        }
        path
    }

    #[test]
    fn open_cria_schema_e_seeds() {
        let path = temp_db_path("create");
        let conn = open(&path).expect("open em banco novo");

        let lessons: i64 = conn
            .query_row("SELECT COUNT(*) FROM lessons", [], |row| row.get(0))
            .unwrap();
        assert_eq!(lessons, 107);

        let settings: i64 = conn
            .query_row("SELECT COUNT(*) FROM admin_settings", [], |row| row.get(0))
            .unwrap();
        assert_eq!(settings, 1);

        // Tabelas do schema final (dump da referência).
        for table in [
            "users",
            "user_profiles",
            "lessons",
            "typing_sessions",
            "key_performances",
            "progress",
            "progress_cards",
            "practice_pacing",
            "daily_metrics_aggregate",
            "key_mastery_transition",
            "admin_settings",
            "password_reset_tokens",
            "refresh_tokens",
        ] {
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "tabela {table} ausente");
        }

        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
    }

    #[test]
    fn migrate_e_seed_sao_idempotentes() {
        let path = temp_db_path("idempotent");
        let conn = open(&path).expect("primeira abertura");
        // Reexecuta schema + seeds sobre banco já populado: no-op.
        migrate(&conn).expect("re-migrate");
        seed(&conn).expect("re-seed");

        let lessons: i64 = conn
            .query_row("SELECT COUNT(*) FROM lessons", [], |row| row.get(0))
            .unwrap();
        assert_eq!(lessons, 107);

        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
    }

    #[test]
    fn schema_pareia_com_o_banco_da_referencia_quando_disponivel() {
        // Paridade ADR-027 contra o banco vivo da referência — só roda com
        // `OPENTYPE_REF_DB` apontando para `data/opentype.sqlite` da
        // referência (drive externo; ausente em CI/outras máquinas).
        let Ok(ref_db) = std::env::var("OPENTYPE_REF_DB") else {
            eprintln!("OPENTYPE_REF_DB não definido — paridade com a referência pulada");
            return;
        };
        let ref_path = Path::new(&ref_db);
        if !ref_path.exists() {
            eprintln!("banco de referência não encontrado em {ref_db} — pulando");
            return;
        }

        let ref_conn =
            Connection::open_with_flags(ref_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .expect("abrir referência em read-only");
        let ref_schema: std::collections::BTreeMap<String, String> = {
            let mut stmt = ref_conn
                .prepare(
                    "SELECT name, sql FROM sqlite_master
                     WHERE sql IS NOT NULL AND name NOT IN ('migrations', 'sqlite_sequence')",
                )
                .unwrap();
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .unwrap();
            rows.map(|r| r.unwrap())
                .collect::<std::collections::BTreeMap<_, _>>()
        };

        let base = Connection::open_in_memory().expect("banco base em memória");
        base.execute_batch(SCHEMA_SQL).expect("0001_schema.sql");
        let read_schema = |conn: &Connection| -> std::collections::BTreeMap<String, String> {
            let mut stmt = conn
                .prepare(
                    "SELECT name, sql FROM sqlite_master
                     WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%'",
                )
                .unwrap();
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .unwrap();
            rows.map(|r| r.unwrap()).collect()
        };
        let base_schema = read_schema(&base);

        // ADR-027 intacto: 0001_schema.sql sozinho é idêntico à referência.
        assert_eq!(
            base_schema.len(),
            ref_schema.len(),
            "0001_schema.sql divergiu da referência"
        );
        for (name, ref_ddl) in &ref_schema {
            assert_eq!(
                normalize_ddl(ref_ddl),
                normalize_ddl(
                    base_schema
                        .get(name)
                        .unwrap_or_else(|| panic!("{name} ausente"))
                ),
                "DDL de {name} difere da referência"
            );
        }

        // ADR-034: a única extensão permitida sobre 0001 são os 3 objetos de
        // `0002_refresh_tokens.sql`; nenhum objeto da referência é alterado.
        let path = temp_db_path("parity");
        let conn = open(&path).expect("banco novo");
        let new_schema = read_schema(&conn);
        let extras: std::collections::BTreeSet<&str> = new_schema
            .keys()
            .filter(|name| !base_schema.contains_key(*name))
            .map(String::as_str)
            .collect();
        assert_eq!(
            extras,
            [
                "IDX_refresh_tokens_revoked",
                "IDX_refresh_tokens_userId",
                "refresh_tokens",
            ]
            .into_iter()
            .collect()
        );
        for (name, base_ddl) in &base_schema {
            assert_eq!(
                normalize_ddl(base_ddl),
                normalize_ddl(
                    new_schema
                        .get(name)
                        .unwrap_or_else(|| panic!("{name} ausente"))
                ),
                "DDL de {name} foi alterado pela migração 0002"
            );
        }

        drop(conn);
        drop(base);
        drop(ref_conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
    }

    #[test]
    fn rn16_migracao_0002_preserva_usuarios_existentes() {
        // Importação D1 + ADR-034: um banco criado só com 0001 (como o banco
        // vivo da referência) recebe a tabela nova sem perder nenhum dado.
        let conn = Connection::open_in_memory().expect("banco em memória");
        conn.execute_batch(SCHEMA_SQL).expect("0001_schema.sql");
        conn.execute(
            "INSERT INTO users (id, name, email, passwordHash, role, createdAt)
             VALUES ('u1', 'Ana', 'ana@exemplo.com', 'hash-bcrypt', 'user', '2026-12-27T12:00:00.000Z')",
            [],
        )
        .expect("usuário existente");

        migrate(&conn).expect("migrar banco existente");
        migrate(&conn).expect("re-migrar é idempotente");

        let (name, email): (String, String) = conn
            .query_row("SELECT name, email FROM users WHERE id = 'u1'", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .expect("usuário preservado");
        assert_eq!(name, "Ana");
        assert_eq!(email, "ana@exemplo.com");

        let table: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'refresh_tokens'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(table, 1);
    }
}
