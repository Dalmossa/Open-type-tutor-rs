//! RefreshToken — port de `src/application/use-cases/RefreshToken.ts`.
//!
//! TASK-034c: rotação de refresh token — verifica, **revoga o antigo** (por
//! `jti`), emite o par novo. Token revogado/inválido ⇒ erro de token (401 na
//! borda).
//!
//! D1/D2: CAS + leitura do usuário + emissão do par novo na MESMA transação.
//! O par só é devolvido após commit bem-sucedido; qualquer erro faz rollback.

use std::sync::Arc;

use chrono::Utc;
use domain::errors::DomainError;
use domain::value_objects::SessionId;
use domain::wire::to_iso_string;

use crate::dtos::auth::{RefreshTokenDto, RefreshTokenResponse};
use crate::error::UseCaseError;
use crate::ports::{TokenService, TransactionManager, TransactionalTokenService};

pub struct RefreshToken<TM: TransactionManager> {
    token_service: Arc<dyn TokenService>,
    transactional_token_service: Arc<dyn TransactionalTokenService>,
    transaction_manager: TM,
}

impl<TM: TransactionManager> RefreshToken<TM> {
    pub fn new(
        token_service: Arc<dyn TokenService>,
        transactional_token_service: Arc<dyn TransactionalTokenService>,
        transaction_manager: TM,
    ) -> Self {
        Self {
            token_service,
            transactional_token_service,
            transaction_manager,
        }
    }

    pub fn execute(&self, dto: &RefreshTokenDto) -> Result<RefreshTokenResponse, UseCaseError> {
        let payload = self
            .token_service
            .verify_refresh_token(&dto.refresh_token)?;

        // D1/D2: CAS + leitura do usuário + emissão do par novo na MESMA
        // transação. O par só é devolvido após commit bem-sucedido; qualquer
        // erro faz rollback (incluindo o CAS que não revogou nenhuma linha).
        let now_iso = to_iso_string(Utc::now());
        let user_id = payload.user_id.clone();
        let jti = payload.jti.clone();

        let tt_service = self.transactional_token_service.clone();

        self.transaction_manager.run_in_transaction(move |tx| {
            let revoked = tt_service
                .revoke_refresh_cas_in(&user_id, &jti, &now_iso, tx.refresh_tokens)
                .map_err(UseCaseError::Port)?;
            if !revoked {
                return Err(UseCaseError::Token(crate::ports::TokenVerifyError::Invalid));
            }

            let user = tx
                .users
                .find_by_id(&SessionId::parse(&user_id).map_err(UseCaseError::Validation)?)?
                .ok_or_else(|| {
                    UseCaseError::Domain(DomainError::UserNotFound(
                        "Usuário não encontrado".to_string(),
                    ))
                })?;

            let access_token = tt_service
                .sign_access_token(user.id().value(), user.role())
                .map_err(UseCaseError::Port)?;
            let new_refresh_token = tt_service
                .sign_refresh_token_in(user.id().value(), tx.refresh_tokens)
                .map_err(UseCaseError::Port)?;

            Ok(RefreshTokenResponse {
                access_token,
                refresh_token: new_refresh_token,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dtos::auth::{LoginDto, RegisterUserDto};
    use crate::ports::TransactionalTokenService;
    use crate::test_fakes::{
        FakePasswordHasher, FakePasswordValidator, FakeTokenService, FakeTransactionManager,
        FakeUserRepository,
    };
    use crate::use_cases::{Login, RegisterUser};
    use chrono::TimeZone;
    use domain::entities::UserRole;
    use std::sync::Arc;

    struct FakeTransactionalTokenService(Arc<FakeTokenService>);

    impl TransactionalTokenService for FakeTransactionalTokenService {
        fn sign_access_token(
            &self,
            user_id: &str,
            role: UserRole,
        ) -> Result<String, crate::error::PortError> {
            TokenService::sign_access_token(self.0.as_ref(), user_id, role)
        }

        fn sign_refresh_token_in(
            &self,
            user_id: &str,
            _refresh_tokens: &dyn crate::ports::transaction::RefreshTokenRepositoryTx,
        ) -> Result<String, crate::error::PortError> {
            TokenService::sign_refresh_token(self.0.as_ref(), user_id)
        }

        fn revoke_refresh_cas_in(
            &self,
            _user_id: &str,
            jti: &str,
            _now_iso: &str,
            _refresh_tokens: &dyn crate::ports::transaction::RefreshTokenRepositoryTx,
        ) -> Result<bool, crate::error::PortError> {
            TokenService::revoke_refresh_token(self.0.as_ref(), jti)?;
            Ok(true)
        }
    }

    fn setup() -> (
        Arc<FakeUserRepository>,
        Arc<FakeTokenService>,
        Login,
        RefreshToken<FakeTransactionManager>,
    ) {
        let repo = Arc::new(FakeUserRepository::default());
        let register = RegisterUser::new(
            repo.clone(),
            Arc::new(FakePasswordHasher),
            Arc::new(FakePasswordValidator),
        );
        register
            .execute(
                &RegisterUserDto {
                    name: "João Silva".to_string(),
                    email: "joao@example.com".to_string(),
                    password: "senha1234".to_string(),
                },
                Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap(),
            )
            .unwrap();
        let token_service = Arc::new(FakeTokenService::default());
        let login = Login::new(
            repo.clone(),
            Arc::new(FakePasswordHasher),
            token_service.clone(),
        );
        let refresh = RefreshToken::new(
            token_service.clone(),
            Arc::new(FakeTransactionalTokenService(token_service.clone())),
            FakeTransactionManager::new(repo.clone()),
        );
        (repo, token_service, login, refresh)
    }

    fn login_refresh_token(refresh_case: &Login) -> String {
        refresh_case
            .execute(&LoginDto {
                email: "joao@example.com".to_string(),
                password: "senha1234".to_string(),
            })
            .unwrap()
            .refresh_token
    }

    #[test]
    fn task034c_deve_retornar_novos_tokens_para_refresh_valido() {
        let (_repo, _ts, login, refresh) = setup();
        let old_refresh = login_refresh_token(&login);

        let result = refresh
            .execute(&RefreshTokenDto {
                refresh_token: old_refresh.clone(),
            })
            .unwrap();

        assert!(!result.access_token.is_empty());
        assert!(!result.refresh_token.is_empty());
        assert_ne!(result.refresh_token, old_refresh); // rotacionou
    }

    #[test]
    fn task034c_deve_revogar_refresh_antigo_apos_rotacao() {
        let (_repo, token_service, login, refresh) = setup();
        let old_refresh = login_refresh_token(&login);
        let old_jti = token_service
            .verify_refresh_token(&old_refresh)
            .unwrap()
            .jti;

        refresh
            .execute(&RefreshTokenDto {
                refresh_token: old_refresh.clone(),
            })
            .unwrap();

        assert!(!token_service.is_refresh_token_active(&old_refresh));
        // O novo token continua válido.
        let result = refresh.execute(&RefreshTokenDto {
            refresh_token: old_refresh.clone(),
        });
        assert!(result.is_err());
        let _ = old_jti;
    }

    #[test]
    fn task034c_deve_rejeitar_refresh_token_revogado() {
        let (_repo, _ts, login, refresh) = setup();
        let old_refresh = login_refresh_token(&login);

        refresh
            .execute(&RefreshTokenDto {
                refresh_token: old_refresh.clone(),
            })
            .unwrap();

        let err = refresh
            .execute(&RefreshTokenDto {
                refresh_token: old_refresh,
            })
            .unwrap_err();
        assert!(matches!(err, UseCaseError::Token(_)));
    }

    #[test]
    fn task034c_deve_rejeitar_refresh_token_invalido() {
        let (_repo, _ts, _login, refresh) = setup();
        let err = refresh
            .execute(&RefreshTokenDto {
                refresh_token: "tokeninvalido".to_string(),
            })
            .unwrap_err();
        assert!(matches!(err, UseCaseError::Token(_)));
    }
}
