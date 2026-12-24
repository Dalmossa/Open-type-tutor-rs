//! Helpers numéricos com semântica idêntica à do JavaScript (ADR-029, item 2).
//!
//! O domínio da referência roda sobre `Math.round`/`Math.floor`/`Math.max` do JS.
//! `f64::round` do Rust difere do JS em negativos (JS arredonda para +∞:
//! `Math.round(-2.5) === -2`; Rust: `(-2.5f64).round() == -3`). Todos os usos de
//! arredondamento na referência são em valores não-negativos (WPM, latência),
//! mas o helper existe para que a paridade não dependa dessa coincidência.

/// `Math.round` do JavaScript: `floor(x + 0.5)` (metades arredondam para +∞).
///
/// Uso na referência: `Math.round` em WPM bruto/líquido (`MetricsEngine`) e na
/// média de latência acumulada (`KeyPerformance::record_attempt`).
pub fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// `Math.floor` do JavaScript (idêntico ao `f64::floor` do Rust; o alias existe
/// para que a paridade fique explícita no código do domínio).
#[inline]
pub fn js_floor(x: f64) -> i64 {
    x.floor() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_round_metades_vao_para_mais_infinity() {
        // Math.round(2.5) === 3, Math.round(0.5) === 1, Math.round(-0.5) === 0 (JS)
        assert_eq!(js_round(2.5), 3);
        assert_eq!(js_round(0.5), 1);
        assert_eq!(js_round(-0.5), 0);
        assert_eq!(js_round(-2.5), -2); // difere de f64::round (que daria -3)
    }

    #[test]
    fn js_round_valores_inteiros_e_frandicionados() {
        assert_eq!(js_round(42.0), 42);
        assert_eq!(js_round(42.4), 42);
        assert_eq!(js_round(42.6), 43);
        assert_eq!(js_round(0.0), 0);
    }

    #[test]
    fn js_floor_trunca_para_baixo() {
        assert_eq!(js_floor(2.9), 2);
        assert_eq!(js_floor(-0.1), -1);
    }
}
