//! Port de `src/domain/config/authParams.ts` — validade de token de recuperação
//! de senha. Mesma regra do irmão adaptativo (CONSTITUTION §3): o número mora
//! aqui, nunca inline no caso de uso.

use super::time_units::MS_PER_MINUTE;

/// Validade do token de recuperação de senha, em minutos.
pub const PASSWORD_RESET_TOKEN_TTL_MINUTES: i64 = 60;

/// A mesma validade, já em milissegundos — é o que o caso de uso soma ao clock.
pub const PASSWORD_RESET_TOKEN_TTL_MS: i64 = PASSWORD_RESET_TOKEN_TTL_MINUTES * MS_PER_MINUTE;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ttl_do_token_de_recuperacao_e_hora() {
        assert_eq!(PASSWORD_RESET_TOKEN_TTL_MINUTES, 60);
        assert_eq!(PASSWORD_RESET_TOKEN_TTL_MS, 3_600_000);
    }
}
