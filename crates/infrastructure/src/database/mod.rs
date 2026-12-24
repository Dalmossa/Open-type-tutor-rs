//! Camada de banco (F3.1/F3.2): schema, migração e seeds.
//!
//! O schema (`migrations/0001_schema.sql`) é o estado final consolidado das 17
//! migrações TypeORM da referência, dumped do banco vivo — tabelas, colunas,
//! constraints, defaults e índices idênticos (ADR-027). Seeds (currículo de
//! 107 lições + admin settings default) são gerados do mesmo banco vivo.
//!
//! Formatos de dados gravados na referência (verificados no dump de
//! 2026-12-24): datas em ISO-8601 com milissegundos e `Z`
//! (`toISOString()`), exceto `admin_settings.updatedAt` (formato datetime do
//! TypeORM, `YYYY-MM-DD HH:MM:SS`); JSON camelCase em `metrics`, `keystrokes`,
//! `targetKeys`, `keysPracticed`, `keyCounts`, `insecureKeys`; booleanos como
//! inteiros 0/1.

pub mod migrate;

pub use migrate::{migrate, open, seed};

#[cfg(test)]
mod seeds_test {
    #[test]
    fn seeds_cobrem_o_curriculo_completo_da_referencia() {
        // Dump de 2026-12-24: 107 lições (27 sem fase pedagógica + 80 com).
        assert_eq!(crate::seeds::LESSONS.len(), 107);
        let with_phase = crate::seeds::LESSONS
            .iter()
            .filter(|lesson| lesson.8.is_some())
            .count();
        assert_eq!(with_phase, 80);
        let without_phase = crate::seeds::LESSONS.len() - with_phase;
        assert_eq!(without_phase, 27);
    }
}
