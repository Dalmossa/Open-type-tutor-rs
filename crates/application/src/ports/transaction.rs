//! Port de transação — fronteira entre `application` e a infraestrutura de
//! persistência (ADR-026: nenhum tipo de `rusqlite`/`Connection`/`Transaction`
//! aparece aqui).
//!
//! Os casos de uso que escrevem em mais de uma tabela recebem um
//! [`TransactionManager`] e executam todo o trabalho dentro de um escopo
//! transacional, onde os repositórios compartilham a mesma transação: qualquer
//! erro faz rollback; o resultado só é devolvido após commit bem-sucedido.
//!
//! `run_in_transaction` é genérico sobre `F` (não é `dyn`-seguro por conta
//! dos parâmetros de tipo), por isso os casos de uso são genéricos sobre
//! `TM: TransactionManager`. Os repositórios transacionais não precisam ser
//! `Sync` — a conexão SQLite (`rusqlite::Connection`) é `Send` mas não `Sync`.

use crate::error::UseCaseError;
use domain::entities::{PasswordResetToken, RefreshToken, User};
use domain::value_objects::SessionId;

/// Repositório de usuário vinculado a uma transação ativa.
pub trait UserRepositoryTx {
    fn find_by_id(&self, id: &SessionId) -> Result<Option<User>, UseCaseError>;
    fn update_password(
        &self,
        user_id: &SessionId,
        new_password_hash: &str,
    ) -> Result<(), UseCaseError>;
}

/// Repositório de refresh tokens vinculado a uma transação ativa.
///
/// `revoke_cas` é o compare-and-swap atômico da rotação (D2): casa `userId`,
/// `jti`, `revoked = 0` e `expiresAt > now_iso` em uma única instrução SQL e
/// devolve `true` somente se exatamente uma linha foi revogada.
pub trait RefreshTokenRepositoryTx {
    fn save(&self, token: &RefreshToken) -> Result<(), UseCaseError>;
    fn revoke_cas(&self, user_id: &str, jti: &str, now_iso: &str) -> Result<bool, UseCaseError>;
    fn revoke_all_for_user(&self, user_id: &str) -> Result<usize, UseCaseError>;
}

/// Repositório de tokens de recuperação de senha vinculado a uma transação.
pub trait PasswordResetTokenRepositoryTx {
    fn find_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<PasswordResetToken>, UseCaseError>;
    fn save(&self, token: &PasswordResetToken) -> Result<(), UseCaseError>;
}

/// Conjunto de repositórios de uma transação de autenticação/senha.
///
/// Mantém referências (`&dyn Trait`) aos repositórios ligados à transação ativa.
/// Como `run_in_transaction` é genérico e a closure é executada dentro da
/// mesma chamada, não há exigência de `'static` nem de `Arc`.
pub struct AuthTransactionalRepositories<'a> {
    pub users: &'a dyn UserRepositoryTx,
    pub refresh_tokens: &'a dyn RefreshTokenRepositoryTx,
    pub password_reset_tokens: &'a dyn PasswordResetTokenRepositoryTx,
}

/// Fábrica de escopos transacionais (port implementado em `infrastructure`).
pub trait TransactionManager: Send + Sync {
    /// Executa `work` dentro de uma transação. `work` recebe os repositórios
    /// ligados à transação ativa; qualquer erro faz rollback, o resultado só
    /// sai após commit bem-sucedido.
    fn run_in_transaction<T, F>(&self, work: F) -> Result<T, UseCaseError>
    where
        F: FnOnce(&AuthTransactionalRepositories) -> Result<T, UseCaseError>;
}

/// Operações de token dentro de uma transação (D1/D2): assinar o par novo e
/// revogar o token antigo por CAS compartilham a mesma transação, de modo que
/// a rotação só devolve o par após commit bem-sucedido.
pub trait TransactionalTokenService: Send + Sync {
    fn sign_access_token(
        &self,
        user_id: &str,
        role: domain::entities::UserRole,
    ) -> Result<String, crate::error::PortError>;
    /// Assina e persiste o novo refresh token na transação ativa.
    fn sign_refresh_token_in(
        &self,
        user_id: &str,
        refresh_tokens: &dyn RefreshTokenRepositoryTx,
    ) -> Result<String, crate::error::PortError>;
    /// CAS atômico na transação ativa; `Ok(false)` ⇒ token já
    /// usado/revogado/expirado/ausente (fail-closed na rotação).
    fn revoke_refresh_cas_in(
        &self,
        user_id: &str,
        jti: &str,
        now_iso: &str,
        refresh_tokens: &dyn RefreshTokenRepositoryTx,
    ) -> Result<bool, crate::error::PortError>;
}

/// Marcador de escopo transacional (usado pela infraestrutura para fixar o
/// tempo de vida dos repositórios ligados à transação).
pub trait TransactionScope {}
