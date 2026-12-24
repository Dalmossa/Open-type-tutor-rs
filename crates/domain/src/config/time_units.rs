//! Port de `src/domain/config/timeUnits.ts` — unidades compartilhadas.
//!
//! Não são parâmetros de algoritmo (moram em `adaptive_params`), e sim **unidades**:
//! `60000` inlineizado numa divisão significa "milissegundos para minutos".

/// Milissegundos em um segundo. Usado para converter o `exp` do JWT (NumericDate,
/// em segundos).
pub const MS_PER_SECOND: i64 = 1000;

/// Milissegundos em um minuto. Usado para normalizar duração ativa em minutos (WPM).
pub const MS_PER_MINUTE: i64 = 60_000;

/// Milissegundos em um dia. Usado para normalizar "dias desde a última prática"
/// (RecencyScore).
pub const MS_PER_DAY: i64 = 86_400_000;

/// Caracteres por palavra na convenção de WPM (palavra padrão de 5 teclas).
/// Não é parâmetro do algoritmo adaptativo: é a definição de "palavra" que o WPM
/// representa, e vale igual para WPM bruto, líquido e agregado diário.
pub const CHARS_PER_WORD: f64 = 5.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unidades_parcem_com_a_referencia() {
        assert_eq!(MS_PER_SECOND, 1000);
        assert_eq!(MS_PER_MINUTE, 60_000);
        assert_eq!(MS_PER_DAY, 86_400_000);
        assert_eq!(CHARS_PER_WORD, 5.0);
    }
}
