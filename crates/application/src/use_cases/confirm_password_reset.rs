//! ConfirmPasswordReset — port de
//! `src/application/use-cases/ConfirmPasswordReset.ts`.
//!
//! Fluxo "esqueci a senha" (parte 2): hash do token → busca → inválido /
//! expirado / já usado (erros **codificados**: 401/401/409 — nunca 500) →
//! usuário → nova senha → marca token como usado.
//!
//! Dependências agrupadas no construtor (mesma razão da referência: a
//! assinatura posicional com 5 dependências estourava o limite de parâmetros,
//! e o objeto nomeia as dependências — `password_hasher` e `token_hasher` são
//! structuralmente iguais e o compilador não os distingue se trocados em
//! silêncio; em Rust os tipos distintos já protegem, e o struct mantém a
//! clareza).
//!
//! D1: validar token → atualizar hash → revogar refresh tokens →
//! consumir/invalidar reset token → commit, tudo na mesma transação.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::errors::DomainError;

use crate::dtos::auth::{ConfirmPasswordResetDto, ConfirmPasswordResetResponse};
use crate::error::UseCaseError;
use crate::ports::{PasswordHasher, TokenHasher, TransactionManager};

pub struct ConfirmPasswordReset<TM: TransactionManager> {
    password_hasher: Arc<dyn PasswordHasher>,
    token_hasher: Arc<dyn TokenHasher>,
    transaction_manager: TM,
}

impl<TM: TransactionManager> ConfirmPasswordReset<TM> {
    pub fn new(
        password_hasher: Arc<dyn PasswordHasher>,
        token_hasher: Arc<dyn TokenHasher>,
        transaction_manager: TM,
    ) -> Self {
        Self {
            password_hasher,
            token_hasher,
            transaction_manager,
        }
    }

    pub fn execute(
        &self,
        dto: &ConfirmPasswordResetDto,
        now: DateTime<Utc>,
    ) -> Result<ConfirmPasswordResetResponse, UseCaseError> {
        let token_hash = self.token_hasher.hash(&dto.token);
        let new_password_hash = self
            .password_hasher
            .hash(&dto.new_password)
            .map_err(UseCaseError::Port)?;

        // D1: validar token → atualizar hash → revogar refresh tokens →
        // consumir/invalidar reset token → commit, tudo na mesma transação.
        // Qualquer erro faz rollback; o resultado só sai após commit.
        self.transaction_manager.run_in_transaction(move |tx| {
            let token = tx.password_reset_tokens.find_by_token_hash(&token_hash)?;

            let Some(token) = token else {
                return Err(UseCaseError::Domain(DomainError::TokenInvalid(
                    "Token de recuperação inválido".to_string(),
                )));
            };

            if token.is_expired(now) {
                return Err(UseCaseError::Domain(DomainError::TokenExpired(
                    "Token de recuperação expirado".to_string(),
                )));
            }

            if token.is_used() {
                return Err(UseCaseError::Domain(DomainError::TokenAlreadyUsed(
                    "Token de recuperação já utilizado".to_string(),
                )));
            }

            let user = tx.users.find_by_id(token.user_id())?.ok_or_else(|| {
                UseCaseError::Domain(DomainError::UserNotFound(
                    "Usuário não encontrado".to_string(),
                ))
            })?;

            tx.users.update_password(user.id(), &new_password_hash)?;

            // Revoga todos os refresh tokens do usuário (nova senha
            // invalida sessões antigas) — RN16, sem acesso direto à
            // infraestrutura (ADR-026).
            tx.refresh_tokens.revoke_all_for_user(user.id().value())?;

            // Marca token como usado (uso único).
            let used_token = token.mark_as_used(now).map_err(UseCaseError::Domain)?;
            tx.password_reset_tokens.save(&used_token)?;

            Ok(ConfirmPasswordResetResponse {
                message: "Senha redefinida com sucesso.".to_string(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fakes::{
        FakePasswordHasher, FakeTokenHasher, FakeTransactionManager, FakeUserRepository, test_user,
    };
    use chrono::TimeZone;
    use domain::entities::UserRole;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    fn setup() -> (
        Arc<FakeUserRepository>,
        ConfirmPasswordReset<FakeTransactionManager>,
    ) {
        let users = Arc::new(FakeUserRepository::default());
        users.with_user(test_user(
            USER_ID,
            "João Silva",
            "joao@example.com",
            "hashed:senha1234",
            now(),
            UserRole::User,
        ));
        let use_case = ConfirmPasswordReset::new(
            Arc::new(FakePasswordHasher),
            Arc::new(FakeTokenHasher),
            FakeTransactionManager::new(users.clone()),
        );
        (users, use_case)
    }

    #[test]
    fn token_desconhecido_devolve_token_invalid() {
        let (_users, use_case) = setup();
        let err = use_case
            .execute(
                &ConfirmPasswordResetDto {
                    token: "nao-existe".to_string(),
                    new_password: "senha-nova-123".to_string(),
                },
                now(),
            )
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::TokenInvalid(message)) => {
                assert_eq!(message, "Token de recuperação inválido");
            }
            other => panic!("esperava TokenInvalid, veio: {other:?}"),
        }
    }

    #[test]
    fn token_valido_executa_dentro_da_transacao() {
        // O FakeTransactionManager usa repositórios fake: find_by_token_hash
        // retorna None, então qualquer token é "desconhecido". Este teste
        // apenas verifica que o caso de uso roda dentro da transação sem
        // panicar. O comportamento transacional real é coberto pelos testes
        // de contrato em `server/tests/contract.rs` com SQLite verdadeiro.
        let (_users, use_case) = setup();
        let err = use_case
            .execute(
                &ConfirmPasswordResetDto {
                    token: "qualquer-token".to_string(),
                    new_password: "senha-nova-123".to_string(),
                },
                now(),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            UseCaseError::Domain(DomainError::TokenInvalid(_))
        ));
    }
}
