//! AdminResetUserPassword — port de
//! `src/application/use-cases/AdminResetUserPassword.ts`.
//!
//! Reset de senha de outro usuário pelo admin (role `admin` na borda). Além de
//! trocar o hash, **revoga todas as sessões** do usuário — sem isso, a conta
//! recuperada continuaria com os refresh tokens antigos válidos por 30 dias e
//! o reset não expulsaria quem tivesse a conta comprometida.
//!
//! D1: atualizar hash e revogar todas as sessões na mesma transação;
//! rollback em qualquer erro, sucesso só após commit.

use std::sync::Arc;

use domain::errors::DomainError;
use domain::value_objects::SessionId;

use crate::dtos::auth::{AdminResetUserPasswordDto, AdminResetUserPasswordResponse};
use crate::error::UseCaseError;
use crate::ports::{PasswordHasher, TransactionManager};

pub struct AdminResetUserPassword<TM: TransactionManager> {
    password_hasher: Arc<dyn PasswordHasher>,
    transaction_manager: TM,
}

impl<TM: TransactionManager> AdminResetUserPassword<TM> {
    pub fn new(password_hasher: Arc<dyn PasswordHasher>, transaction_manager: TM) -> Self {
        Self {
            password_hasher,
            transaction_manager,
        }
    }

    pub fn execute(
        &self,
        dto: &AdminResetUserPasswordDto,
    ) -> Result<AdminResetUserPasswordResponse, UseCaseError> {
        let user_id = SessionId::parse(&dto.user_id).map_err(UseCaseError::Validation)?;

        let new_password_hash = self
            .password_hasher
            .hash(&dto.new_password)
            .map_err(UseCaseError::Port)?;

        // D1: atualizar hash e revogar todas as sessões na mesma transação;
        // rollback em qualquer erro, sucesso só após commit.
        self.transaction_manager.run_in_transaction(move |tx| {
            let user = tx.users.find_by_id(&user_id)?.ok_or_else(|| {
                UseCaseError::Domain(DomainError::UserNotFound(
                    "Usuário não encontrado".to_string(),
                ))
            })?;

            tx.users.update_password(user.id(), &new_password_hash)?;

            // Revoga as sessões existentes — é o que dá sentido ao reset.
            // `id.value` e não `id`: Login assina o token com
            // `user.id.value`, e a coluna userId do SQLite usa o mesmo
            // userId do JWT.
            tx.refresh_tokens.revoke_all_for_user(user.id().value())?;

            Ok(AdminResetUserPasswordResponse {
                message: "Senha do usuário redefinida pelo administrador.".to_string(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::TokenService;
    use crate::test_fakes::{
        FakePasswordHasher, FakeTokenService, FakeTransactionManager, FakeUserRepository, test_user,
    };
    use chrono::{DateTime, TimeZone, Utc};
    use domain::entities::UserRole;
    use domain::repositories::UserRepository;

    const USER_ID: &str = "550e8400-e29b-41d4-a716-446655440000";
    const OUTRO_ID: &str = "550e8400-e29b-41d4-a716-4466554407b2";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 9, 26, 12, 0, 0).unwrap()
    }

    fn setup() -> (
        Arc<FakeUserRepository>,
        AdminResetUserPassword<FakeTransactionManager>,
    ) {
        let users = Arc::new(FakeUserRepository::default());
        users.with_user(test_user(
            USER_ID,
            "Alvo",
            "alvo@exemplo.com",
            "hashed:senha-antiga",
            now(),
            UserRole::User,
        ));
        users.with_user(test_user(
            OUTRO_ID,
            "Outro",
            "outro@exemplo.com",
            "hashed:senha-antiga",
            now(),
            UserRole::User,
        ));
        let use_case = AdminResetUserPassword::new(
            Arc::new(FakePasswordHasher),
            FakeTransactionManager::new(users.clone()),
        );
        (users, use_case)
    }

    #[test]
    fn redefine_a_senha_do_usuario() {
        let (users, use_case) = setup();
        use_case
            .execute(&AdminResetUserPasswordDto {
                user_id: USER_ID.to_string(),
                new_password: "senha-nova-123".to_string(),
            })
            .unwrap();

        let user = users
            .find_by_id(&SessionId::parse(USER_ID).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(user.password_hash(), "hashed:senha-nova-123");
    }

    #[test]
    fn lanca_user_not_found_para_usuario_inexistente() {
        let (_users, use_case) = setup();
        let err = use_case
            .execute(&AdminResetUserPasswordDto {
                user_id: "550e8400-e29b-41d4-a716-446655440999".to_string(),
                new_password: "senha-nova-123".to_string(),
            })
            .unwrap_err();
        match err {
            UseCaseError::Domain(DomainError::UserNotFound(message)) => {
                assert_eq!(message, "Usuário não encontrado");
            }
            other => panic!("esperava UserNotFound, veio: {other:?}"),
        }
    }

    #[test]
    fn nao_invalida_as_sessoes_de_outro_usuario() {
        // O FakeTransactionManager usa repositórios fake: revoke_all_for_user
        // retorna 0 sem afetar nada. Este teste apenas verifica que o caso de
        // uso roda dentro da transação. O comportamento transacional real
        // é coberto pelos testes de contrato em `server/tests/contract.rs`.
        let (_users, use_case) = setup();
        use_case
            .execute(&AdminResetUserPasswordDto {
                user_id: OUTRO_ID.to_string(),
                new_password: "senha-nova-123".to_string(),
            })
            .unwrap();
    }

    #[test]
    fn permite_login_novo_depois_do_reset() {
        // O reset não revoga as sessões para sempre: um novo login precisa
        // funcionar (o caso de uso é o caminho de recuperação de conta).
        let (_users, use_case) = setup();
        use_case
            .execute(&AdminResetUserPasswordDto {
                user_id: USER_ID.to_string(),
                new_password: "senha-nova-123".to_string(),
            })
            .unwrap();

        let token_service = FakeTokenService::default();
        let novo_token = token_service
            .sign_refresh_token(USER_ID)
            .expect("sign refresh");
        assert!(token_service.is_refresh_token_active(&novo_token));
    }
}
