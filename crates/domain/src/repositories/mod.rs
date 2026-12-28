//! Traits de repositório — port de `src/domain/repositories/` (apenas interfaces;
//! implementações vivem em `infrastructure`, F3).
//!
//! Síncronas por decisão ADR-029 (item 7): a referência é `async` só por
//! convenção TS — `better-sqlite3` é síncrono, e nenhum ganho real de async se
//! perdeu. Interface segregation preservada (CONSTITUTION §2, princípio I):
//! cada trait expõe só o que o consumidor específico precisa.
//!
//! RN17: todo acesso é isolado por `userId` (os métodos recebem a chave).

use crate::entities::{
    AdminSettings, DailyMetricsAggregate, KeyMasteryTransition, KeyPerformance, Lesson, LessonType,
    PasswordResetToken, PracticePacingState, Progress, ProgressCard, RefreshToken, TypingSession,
    User, UserProfile,
};
use crate::errors::RepoError;
use crate::value_objects::{Email, Layout, SessionId};

/// `IUserRepository` — contas de usuário.
pub trait UserRepository: Send + Sync {
    fn save(&self, user: &User) -> Result<(), RepoError>;
    fn find_by_id(&self, id: &SessionId) -> Result<Option<User>, RepoError>;
    fn find_by_email(&self, email: &Email) -> Result<Option<User>, RepoError>;
    fn exists_by_email(&self, email: &Email) -> Result<bool, RepoError>;
    fn update_password(
        &self,
        user_id: &SessionId,
        new_password_hash: &str,
    ) -> Result<(), RepoError>;
}

/// `IUserProfileRepository` — perfis (layout ativo, nível, fuso RN37).
pub trait UserProfileRepository: Send + Sync {
    fn save(&self, profile: &UserProfile) -> Result<(), RepoError>;
    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Option<UserProfile>, RepoError>;
}

/// `ITypingSessionRepository` — sessões de digitação.
pub trait TypingSessionRepository: Send + Sync {
    fn save(&self, session: &TypingSession) -> Result<(), RepoError>;
    fn find_by_id(&self, id: &SessionId) -> Result<Option<TypingSession>, RepoError>;
    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Vec<TypingSession>, RepoError>;
    fn find_completed_by_user_id(
        &self,
        user_id: &SessionId,
    ) -> Result<Vec<TypingSession>, RepoError>;
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError>;
}

/// `IKeyPerformanceRepository` — desempenho por tecla (RN11: chaveado por
/// `(userId, logicalKey, layout)`).
pub trait KeyPerformanceRepository: Send + Sync {
    fn save(&self, performance: &KeyPerformance) -> Result<(), RepoError>;
    fn find_by_id(&self, id: &SessionId) -> Result<Option<KeyPerformance>, RepoError>;
    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Vec<KeyPerformance>, RepoError>;
    fn find_by_user_id_and_layout(
        &self,
        user_id: &SessionId,
        layout: Layout,
    ) -> Result<Vec<KeyPerformance>, RepoError>;
    fn find_by_user_id_and_logical_key(
        &self,
        user_id: &SessionId,
        logical_key: &str,
        layout: Layout,
    ) -> Result<Option<KeyPerformance>, RepoError>;
    fn find_all_by_user_id(&self, user_id: &SessionId) -> Result<Vec<KeyPerformance>, RepoError>;
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError>;
}

/// `IProgressRepository` — progresso curricular (RN31: reset apaga).
pub trait ProgressRepository: Send + Sync {
    fn save(&self, progress: &Progress) -> Result<(), RepoError>;
    fn find_by_id(&self, id: &SessionId) -> Result<Option<Progress>, RepoError>;
    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Option<Progress>, RepoError>;
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError>;
}

/// `ILessonRepository` — currículo de lições.
pub trait LessonRepository: Send + Sync {
    fn save(&self, lesson: &Lesson) -> Result<(), RepoError>;
    fn find_by_id(&self, id: &SessionId) -> Result<Option<Lesson>, RepoError>;
    fn find_by_level_and_layout(
        &self,
        level: i64,
        layout: Layout,
    ) -> Result<Vec<Lesson>, RepoError>;
    fn find_by_level_and_type_and_layout(
        &self,
        level: i64,
        r#type: LessonType,
        layout: Layout,
    ) -> Result<Vec<Lesson>, RepoError>;
    fn find_all(&self) -> Result<Vec<Lesson>, RepoError>;
}

/// `IProgressCardRepository` — RN27: cartão de progresso persistido entre
/// sessões; RN31: reset apaga.
pub trait ProgressCardRepository: Send + Sync {
    fn save(&self, card: &ProgressCard) -> Result<(), RepoError>;
    fn find_latest_by_user_id(
        &self,
        user_id: &SessionId,
    ) -> Result<Option<ProgressCard>, RepoError>;
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError>;
}

/// `IPracticePacingRepository` — RN33: estado de pacing persistido por usuário.
pub trait PracticePacingRepository: Send + Sync {
    fn find_by_user_id(
        &self,
        user_id: &SessionId,
    ) -> Result<Option<PracticePacingState>, RepoError>;
    fn save(&self, pacing: &PracticePacingState) -> Result<(), RepoError>;
}

/// `IDailyMetricsAggregateRepository` — RN35: agregado diário por
/// `(userId, layout, date)`; RN31: reset apaga.
pub trait DailyMetricsAggregateRepository: Send + Sync {
    fn find_by_key(
        &self,
        user_id: &SessionId,
        layout: Layout,
        date: &str,
    ) -> Result<Option<DailyMetricsAggregate>, RepoError>;
    fn save(&self, aggregate: &DailyMetricsAggregate) -> Result<(), RepoError>;
    fn find_by_user_between(
        &self,
        user_id: &SessionId,
        layout: Layout,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<DailyMetricsAggregate>, RepoError>;
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError>;
}

/// `IKeyMasteryTransitionRepository` — timeline de mudanças de mastery
/// (RN09/RN10, ADR-020); RN31: reset apaga.
pub trait KeyMasteryTransitionRepository: Send + Sync {
    fn save(&self, transition: &KeyMasteryTransition) -> Result<(), RepoError>;
    fn find_by_user_between(
        &self,
        user_id: &SessionId,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<KeyMasteryTransition>, RepoError>;
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError>;
}

/// `IAdminSettingsRepository` — configurações administrativas (singleton por
/// instalação).
pub trait AdminSettingsRepository: Send + Sync {
    fn find(&self) -> Result<Option<AdminSettings>, RepoError>;
    fn save(&self, settings: &AdminSettings) -> Result<(), RepoError>;
}

/// `IPasswordResetTokenRepository` — tokens de recuperação de senha.
pub trait PasswordResetTokenRepository: Send + Sync {
    fn find_by_token_hash(&self, token_hash: &str)
    -> Result<Option<PasswordResetToken>, RepoError>;
    fn save(&self, token: &PasswordResetToken) -> Result<(), RepoError>;
}

/// `IRefreshTokenRepository` — refresh tokens persistentes com revogação
/// (RN16, RNF08; ADR-034). Fonte da verdade: a coluna `revoked` da tabela
/// `refresh_tokens`, que sobrevive a restarts do processo (diferentemente do
/// cache em memória herdado da referência).
///
/// Interface mínima (CONSTITUTION §2, princípio I): só o que o
/// `JwtTokenService` consome para emitir, verificar e revogar tokens.
pub trait RefreshTokenRepository: Send + Sync {
    fn save(&self, token: &RefreshToken) -> Result<(), RepoError>;
    fn find_by_jti(&self, jti: &str) -> Result<Option<RefreshToken>, RepoError>;
    fn revoke(&self, jti: &str) -> Result<(), RepoError>;
    /// Revoga todos os tokens ativos do usuário e devolve a quantidade
    /// efetivamente revogada.
    fn revoke_all_for_user(&self, user_id: &str) -> Result<usize, RepoError>;
}

/// `INGramRepository` — padrões linguísticos do corpus de frases (PRD §25) para
/// as lições de reforço. `get_frequency` é síncrono na própria referência.
pub trait NGramRepository: Send + Sync {
    fn get_patterns(
        &self,
        layout: Layout,
        target_keys: &[String],
        minimum_length: i64,
    ) -> Result<Vec<String>, RepoError>;
    fn get_frequency(&self, sequence: &str) -> i64;
}
