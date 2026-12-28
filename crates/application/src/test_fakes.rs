//! Dobros de teste da camada de aplicação (apenas `cfg(test)`).
//!
//! Espelham os dublês que a referência usa nos testes de caso de uso
//! (`InMemoryUserRepository`, `BcryptPasswordHasher`, `AuthPasswordValidator`,
//! `JwtTokenService`). As implementações **reais** chegam no F3
//! (infrastructure); aqui o contrato basta: hasher determinístico
//! (`hashed:<senha>` — o mesmo do `fakeHasher` dos testes da referência),
//! validator de mínimo 8 caracteres e token service opaco com revogação por
//! `jti` e por usuário.

use std::sync::{Arc, Mutex};

use domain::entities::{User, UserRole};
use domain::errors::RepoError;
use domain::repositories::UserRepository;
use domain::value_objects::{Email, SessionId};

use crate::error::{PortError, UseCaseError};
use crate::ports::token::{
    AccessTokenClaims, RefreshTokenClaims, TokenHasher, TokenService, TokenVerifyError,
};
use crate::ports::transaction::{AuthTransactionalRepositories, TransactionManager};
use crate::ports::{PasswordHasher, PasswordValidation, PasswordValidator};

/// `InMemoryUserRepository` — repositório de usuário em memória.
#[derive(Default)]
pub struct FakeUserRepository {
    users: Mutex<Vec<User>>,
}

impl FakeUserRepository {
    pub fn with_user(&self, user: User) {
        self.users.lock().unwrap().push(user);
    }
}

impl UserRepository for FakeUserRepository {
    fn save(&self, user: &User) -> Result<(), RepoError> {
        let mut users = self.users.lock().unwrap();
        if let Some(slot) = users.iter_mut().position(|u| u.id().equals(user.id())) {
            users[slot] = user.clone();
        } else {
            users.push(user.clone());
        }
        Ok(())
    }

    fn find_by_id(&self, id: &SessionId) -> Result<Option<User>, RepoError> {
        Ok(self
            .users
            .lock()
            .unwrap()
            .iter()
            .find(|u| u.id().equals(id))
            .cloned())
    }

    fn find_by_email(&self, email: &Email) -> Result<Option<User>, RepoError> {
        Ok(self
            .users
            .lock()
            .unwrap()
            .iter()
            .find(|u| u.email().equals(email))
            .cloned())
    }

    fn exists_by_email(&self, email: &Email) -> Result<bool, RepoError> {
        Ok(self
            .users
            .lock()
            .unwrap()
            .iter()
            .any(|u| u.email().equals(email)))
    }

    fn update_password(
        &self,
        user_id: &SessionId,
        new_password_hash: &str,
    ) -> Result<(), RepoError> {
        let mut users = self.users.lock().unwrap();
        let user = users
            .iter_mut()
            .find(|u| u.id().equals(user_id))
            .ok_or_else(|| RepoError::new("usuário não encontrado"))?;
        // User é imutável: reconstrói com o novo hash.
        let rebuilt = User::create(
            domain::entities::UserProps {
                id: Some(user.id().clone()),
                name: user.name().to_string(),
                email: user.email().clone(),
                password_hash: new_password_hash.to_string(),
                created_at: Some(user.created_at()),
                role: Some(user.role()),
            },
            user.created_at(),
        )
        .map_err(|e| RepoError::new(e.to_string()))?;
        *user = rebuilt;
        Ok(())
    }
}

/// `BcryptPasswordHasher` substituto determinístico — o mesmo formato do
/// `fakeHasher` dos testes da referência (`hashed:<senha>`). O hash bcrypt real
/// (12 rounds, `$2b$`) é testado no F3.
pub struct FakePasswordHasher;

impl PasswordHasher for FakePasswordHasher {
    fn hash(&self, password: &str) -> Result<String, PortError> {
        Ok(format!("hashed:{password}"))
    }

    fn compare(&self, password: &str, hash: &str) -> Result<bool, PortError> {
        Ok(hash == format!("hashed:{password}"))
    }
}

/// `AuthPasswordValidator` substituto — mínimo de 8 caracteres
/// (`MIN_PASSWORD_LENGTH`). A política real é portada no F3.
pub struct FakePasswordValidator;

impl PasswordValidator for FakePasswordValidator {
    fn validate(&self, password: &str) -> PasswordValidation {
        if password.chars().count() < 8 {
            PasswordValidation::invalid("Senha deve ter pelo menos 8 caracteres")
        } else {
            PasswordValidation::ok()
        }
    }
}

/// `JwtTokenService` substituto — tokens opacos determinísticos com revogação
/// por `jti` e por usuário (a mesma propriedade que o serviço real garante:
/// reset de senha expulsa todas as sessões). A criptografia JWT real (HS256,
/// expiração 15m/30d) é testada no F3.
#[derive(Default)]
pub struct FakeTokenService {
    issued: Mutex<Vec<(String, String)>>, // (token, jti)
    revoked: Mutex<Vec<String>>,          // tokens revogados
    counter: Mutex<u64>,
}

impl FakeTokenService {
    /// Um token já emitido e **não** revogado? (espelho de
    /// `isRefreshTokenRevoked` negativa dos testes da referência)
    pub fn is_refresh_token_active(&self, token: &str) -> bool {
        self.verify_refresh_token(token).is_ok()
    }

    pub fn revoked_count(&self) -> usize {
        self.revoked.lock().unwrap().len()
    }
}

impl TokenService for FakeTokenService {
    fn sign_access_token(&self, user_id: &str, role: UserRole) -> Result<String, PortError> {
        Ok(format!("access:{user_id}:{role:?}"))
    }

    fn sign_refresh_token(&self, user_id: &str) -> Result<String, PortError> {
        let mut counter = self.counter.lock().unwrap();
        *counter += 1;
        let jti = format!("jti{counter}");
        let token = format!("refresh:{user_id}:{jti}");
        self.issued.lock().unwrap().push((token.clone(), jti));
        Ok(token)
    }

    fn verify_access_token(&self, token: &str) -> Result<AccessTokenClaims, TokenVerifyError> {
        let rest = token
            .strip_prefix("access:")
            .ok_or(TokenVerifyError::Invalid)?;
        let (user_id, role) = rest.rsplit_once(':').ok_or(TokenVerifyError::Invalid)?;
        let role = match role {
            "User" => UserRole::User,
            "Admin" => UserRole::Admin,
            _ => return Err(TokenVerifyError::Invalid),
        };
        Ok(AccessTokenClaims {
            user_id: user_id.to_string(),
            role,
        })
    }

    fn verify_refresh_token(&self, token: &str) -> Result<RefreshTokenClaims, TokenVerifyError> {
        if self.revoked.lock().unwrap().iter().any(|t| t == token) {
            return Err(TokenVerifyError::Invalid);
        }
        let rest = token
            .strip_prefix("refresh:")
            .ok_or(TokenVerifyError::Invalid)?;
        let (user_id, jti) = rest.rsplit_once(':').ok_or(TokenVerifyError::Invalid)?;
        // Só vale token que este serviço emitiu (paridade: o JWT real exige
        // assinatura válida).
        if !self
            .issued
            .lock()
            .unwrap()
            .iter()
            .any(|(issued, _)| issued == token)
        {
            return Err(TokenVerifyError::Invalid);
        }
        Ok(RefreshTokenClaims {
            user_id: user_id.to_string(),
            jti: jti.to_string(),
        })
    }

    fn revoke_refresh_token(&self, jti: &str) -> Result<(), PortError> {
        let matching: Vec<String> = self
            .issued
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, issued_jti)| issued_jti == jti)
            .map(|(token, _)| token.clone())
            .collect();
        self.revoked.lock().unwrap().extend(matching);
        Ok(())
    }

    fn revoke_all_refresh_tokens_for_user(&self, user_id: &str) -> Result<usize, PortError> {
        let prefix = format!("refresh:{user_id}:");
        let matching: Vec<String> = self
            .issued
            .lock()
            .unwrap()
            .iter()
            .filter(|(token, _)| token.starts_with(&prefix))
            .map(|(token, _)| token.clone())
            .collect();
        let count = matching.len();
        self.revoked.lock().unwrap().extend(matching);
        Ok(count)
    }
}

/// `TransactionManager` de teste: executa `work` sobre um conjunto de
/// repositórios em memória sem transação real (atomicidade e rollback são
/// verificados nos testes de integração SQLite em `server`/`infrastructure`).
pub struct FakeTransactionManager {
    users: Arc<FakeUserRepository>,
}

impl FakeTransactionManager {
    pub fn new(users: Arc<FakeUserRepository>) -> Self {
        Self { users }
    }
}

impl TransactionManager for FakeTransactionManager {
    fn run_in_transaction<T, F>(&self, work: F) -> Result<T, UseCaseError>
    where
        F: FnOnce(&AuthTransactionalRepositories) -> Result<T, UseCaseError>,
    {
        let users = FakeUserRepositoryTx {
            tx: self.users.clone(),
        };
        let refresh_tokens = FakeRefreshTokenRepositoryTx;
        let password_reset_tokens = FakePasswordResetTokenRepositoryTx;
        work(&AuthTransactionalRepositories {
            users: &users,
            refresh_tokens: &refresh_tokens,
            password_reset_tokens: &password_reset_tokens,
        })
    }
}

struct FakeUserRepositoryTx {
    tx: Arc<FakeUserRepository>,
}

impl crate::ports::transaction::UserRepositoryTx for FakeUserRepositoryTx {
    fn find_by_id(&self, id: &SessionId) -> Result<Option<User>, UseCaseError> {
        UserRepository::find_by_id(self.tx.as_ref(), id).map_err(UseCaseError::Storage)
    }
    fn update_password(
        &self,
        user_id: &SessionId,
        new_password_hash: &str,
    ) -> Result<(), UseCaseError> {
        UserRepository::update_password(self.tx.as_ref(), user_id, new_password_hash)
            .map_err(UseCaseError::Storage)
    }
}

struct FakeRefreshTokenRepositoryTx;

impl crate::ports::transaction::RefreshTokenRepositoryTx for FakeRefreshTokenRepositoryTx {
    fn save(&self, _token: &domain::entities::RefreshToken) -> Result<(), UseCaseError> {
        Ok(())
    }
    fn revoke_cas(&self, _user_id: &str, _jti: &str, _now_iso: &str) -> Result<bool, UseCaseError> {
        Ok(true)
    }
    fn revoke_all_for_user(&self, _user_id: &str) -> Result<usize, UseCaseError> {
        Ok(0)
    }
}

struct FakePasswordResetTokenRepositoryTx;

impl crate::ports::transaction::PasswordResetTokenRepositoryTx
    for FakePasswordResetTokenRepositoryTx
{
    fn find_by_token_hash(
        &self,
        _token_hash: &str,
    ) -> Result<Option<domain::entities::PasswordResetToken>, UseCaseError> {
        Ok(None)
    }
    fn save(&self, _token: &domain::entities::PasswordResetToken) -> Result<(), UseCaseError> {
        Ok(())
    }
}

/// `Sha256TokenHasher` substituto — determinístico (o requisito do
/// `ITokenHasher`: mesmo token ⇒ mesmo hash). O SHA-256 real é portado no F3.
pub struct FakeTokenHasher;

impl TokenHasher for FakeTokenHasher {
    fn hash(&self, token: &str) -> String {
        format!("sha:{token}")
    }
}

/// Usuário de teste pronto (para seeds de repositório).
pub fn test_user(
    id: &str,
    name: &str,
    email: &str,
    password_hash: &str,
    created_at: chrono::DateTime<chrono::Utc>,
    role: UserRole,
) -> User {
    User::create(
        domain::entities::UserProps {
            id: Some(SessionId::parse(id).expect("id de teste é UUID válido")),
            name: name.to_string(),
            email: Email::create(email).expect("email de teste é válido"),
            password_hash: password_hash.to_string(),
            created_at: Some(created_at),
            role: Some(role),
        },
        created_at,
    )
    .expect("usuário de teste é válido")
}

// ---------------------------------------------------------------------------
// Dobros de repositório do cluster de sessão/progressão (F2.3+), espelhando
// os `InMemory*Repository` da referência. Upsert por identidade (save depois
// de mutações), como os dobras da referência.

use chrono::{DateTime, Utc};
use domain::entities::{
    AdminSettings, DailyMetricsAggregate, KeyMasteryTransition, KeyPerformance, Lesson,
    PracticePacingState, Progress, ProgressCard, TypingSession, UserProfile,
};
use domain::repositories::{
    AdminSettingsRepository, DailyMetricsAggregateRepository, KeyMasteryTransitionRepository,
    KeyPerformanceRepository, LessonRepository, PracticePacingRepository, ProgressCardRepository,
    ProgressRepository, TypingSessionRepository, UserProfileRepository,
};
use domain::value_objects::Layout;

/// `InMemoryTypingSessionRepository`.
#[derive(Default)]
pub struct FakeTypingSessionRepository {
    sessions: Mutex<Vec<TypingSession>>,
}

impl FakeTypingSessionRepository {
    pub fn with_session(&self, session: TypingSession) {
        self.upsert(session);
    }

    fn upsert(&self, session: TypingSession) {
        let mut sessions = self.sessions.lock().unwrap();
        match sessions.iter().position(|s| s.id().equals(session.id())) {
            Some(slot) => sessions[slot] = session,
            None => sessions.push(session),
        }
    }

    pub fn all(&self) -> Vec<TypingSession> {
        self.sessions.lock().unwrap().clone()
    }
}

impl TypingSessionRepository for FakeTypingSessionRepository {
    fn save(&self, session: &TypingSession) -> Result<(), RepoError> {
        self.upsert(session.clone());
        Ok(())
    }
    fn find_by_id(&self, id: &SessionId) -> Result<Option<TypingSession>, RepoError> {
        Ok(self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.id().equals(id))
            .cloned())
    }
    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Vec<TypingSession>, RepoError> {
        Ok(self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.user_id().equals(user_id))
            .cloned()
            .collect())
    }
    fn find_completed_by_user_id(
        &self,
        user_id: &SessionId,
    ) -> Result<Vec<TypingSession>, RepoError> {
        Ok(self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.user_id().equals(user_id))
            .filter(|s| s.state() == domain::entities::SessionState::Completed)
            .cloned()
            .collect())
    }
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        self.sessions
            .lock()
            .unwrap()
            .retain(|s| !s.user_id().equals(user_id));
        Ok(())
    }
}

/// `InMemoryLessonRepository`.
#[derive(Default)]
pub struct FakeLessonRepository {
    lessons: Mutex<Vec<Lesson>>,
}

impl FakeLessonRepository {
    pub fn with_lesson(&self, lesson: Lesson) {
        let mut lessons = self.lessons.lock().unwrap();
        match lessons.iter().position(|l| l.id().equals(lesson.id())) {
            Some(slot) => lessons[slot] = lesson,
            None => lessons.push(lesson),
        }
    }
}

impl LessonRepository for FakeLessonRepository {
    fn save(&self, lesson: &Lesson) -> Result<(), RepoError> {
        let mut lessons = self.lessons.lock().unwrap();
        match lessons.iter().position(|l| l.id().equals(lesson.id())) {
            Some(slot) => lessons[slot] = lesson.clone(),
            None => lessons.push(lesson.clone()),
        }
        Ok(())
    }
    fn find_by_id(&self, id: &SessionId) -> Result<Option<Lesson>, RepoError> {
        Ok(self
            .lessons
            .lock()
            .unwrap()
            .iter()
            .find(|l| l.id().equals(id))
            .cloned())
    }
    fn find_by_level_and_layout(
        &self,
        level: i64,
        layout: Layout,
    ) -> Result<Vec<Lesson>, RepoError> {
        Ok(self
            .lessons
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.level() == level && l.layout().equals(&layout))
            .cloned()
            .collect())
    }
    fn find_by_level_and_type_and_layout(
        &self,
        level: i64,
        r#type: domain::entities::LessonType,
        layout: Layout,
    ) -> Result<Vec<Lesson>, RepoError> {
        Ok(self
            .lessons
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.level() == level && l.r#type() == r#type && l.layout().equals(&layout))
            .cloned()
            .collect())
    }
    fn find_all(&self) -> Result<Vec<Lesson>, RepoError> {
        Ok(self.lessons.lock().unwrap().clone())
    }
}

/// `InMemoryUserProfileRepository`.
#[derive(Default)]
pub struct FakeUserProfileRepository {
    profiles: Mutex<Vec<UserProfile>>,
}

impl FakeUserProfileRepository {
    pub fn with_profile(&self, profile: UserProfile) {
        let mut profiles = self.profiles.lock().unwrap();
        match profiles
            .iter()
            .position(|p| p.user_id().equals(profile.user_id()))
        {
            Some(slot) => profiles[slot] = profile,
            None => profiles.push(profile),
        }
    }
}

impl UserProfileRepository for FakeUserProfileRepository {
    fn save(&self, profile: &UserProfile) -> Result<(), RepoError> {
        let mut profiles = self.profiles.lock().unwrap();
        match profiles
            .iter()
            .position(|p| p.user_id().equals(profile.user_id()))
        {
            Some(slot) => profiles[slot] = profile.clone(),
            None => profiles.push(profile.clone()),
        }
        Ok(())
    }
    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Option<UserProfile>, RepoError> {
        Ok(self
            .profiles
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.user_id().equals(user_id))
            .cloned())
    }
}

/// `InMemoryPracticePacingRepository`.
#[derive(Default)]
pub struct FakePracticePacingRepository {
    pacing: Mutex<Vec<PracticePacingState>>,
}

impl PracticePacingRepository for FakePracticePacingRepository {
    fn find_by_user_id(
        &self,
        user_id: &SessionId,
    ) -> Result<Option<PracticePacingState>, RepoError> {
        Ok(self
            .pacing
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.user_id().equals(user_id))
            .cloned())
    }
    fn save(&self, pacing: &PracticePacingState) -> Result<(), RepoError> {
        let mut all = self.pacing.lock().unwrap();
        match all
            .iter()
            .position(|p| p.user_id().equals(pacing.user_id()))
        {
            Some(slot) => all[slot] = pacing.clone(),
            None => all.push(pacing.clone()),
        }
        Ok(())
    }
}

/// `InMemoryAdminSettingsRepository` (o da referência vive no próprio teste —
/// singleton por instalação).
#[derive(Default)]
pub struct FakeAdminSettingsRepository {
    settings: Mutex<Option<AdminSettings>>,
}

impl FakeAdminSettingsRepository {
    pub fn set(&self, settings: Option<AdminSettings>) {
        *self.settings.lock().unwrap() = settings;
    }
}

impl AdminSettingsRepository for FakeAdminSettingsRepository {
    fn find(&self) -> Result<Option<AdminSettings>, RepoError> {
        Ok(*self.settings.lock().unwrap())
    }
    fn save(&self, settings: &AdminSettings) -> Result<(), RepoError> {
        *self.settings.lock().unwrap() = Some(*settings);
        Ok(())
    }
}

/// `InMemoryKeyPerformanceRepository`.
#[derive(Default)]
pub struct FakeKeyPerformanceRepository {
    performances: Mutex<Vec<KeyPerformance>>,
}

impl FakeKeyPerformanceRepository {
    pub fn all(&self) -> Vec<KeyPerformance> {
        self.performances.lock().unwrap().clone()
    }
}

impl KeyPerformanceRepository for FakeKeyPerformanceRepository {
    fn save(&self, performance: &KeyPerformance) -> Result<(), RepoError> {
        let mut all = self.performances.lock().unwrap();
        match all.iter().position(|p| p.id().equals(performance.id())) {
            Some(slot) => all[slot] = performance.clone(),
            None => all.push(performance.clone()),
        }
        Ok(())
    }
    fn find_by_id(&self, id: &SessionId) -> Result<Option<KeyPerformance>, RepoError> {
        Ok(self
            .performances
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.id().equals(id))
            .cloned())
    }
    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Vec<KeyPerformance>, RepoError> {
        Ok(self
            .performances
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.user_id().equals(user_id))
            .cloned()
            .collect())
    }
    fn find_by_user_id_and_layout(
        &self,
        user_id: &SessionId,
        layout: Layout,
    ) -> Result<Vec<KeyPerformance>, RepoError> {
        Ok(self
            .performances
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.user_id().equals(user_id) && p.layout().equals(&layout))
            .cloned()
            .collect())
    }
    fn find_by_user_id_and_logical_key(
        &self,
        user_id: &SessionId,
        logical_key: &str,
        layout: Layout,
    ) -> Result<Option<KeyPerformance>, RepoError> {
        Ok(self
            .performances
            .lock()
            .unwrap()
            .iter()
            .find(|p| {
                p.user_id().equals(user_id)
                    && p.logical_key() == logical_key
                    && p.layout().equals(&layout)
            })
            .cloned())
    }
    fn find_all_by_user_id(&self, user_id: &SessionId) -> Result<Vec<KeyPerformance>, RepoError> {
        self.find_by_user_id(user_id)
    }
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        self.performances
            .lock()
            .unwrap()
            .retain(|p| !p.user_id().equals(user_id));
        Ok(())
    }
}

/// `InMemoryProgressRepository`.
#[derive(Default)]
pub struct FakeProgressRepository {
    progresses: Mutex<Vec<Progress>>,
}

impl ProgressRepository for FakeProgressRepository {
    fn save(&self, progress: &Progress) -> Result<(), RepoError> {
        let mut all = self.progresses.lock().unwrap();
        match all.iter().position(|p| p.id().equals(progress.id())) {
            Some(slot) => all[slot] = progress.clone(),
            None => all.push(progress.clone()),
        }
        Ok(())
    }
    fn find_by_id(&self, id: &SessionId) -> Result<Option<Progress>, RepoError> {
        Ok(self
            .progresses
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.id().equals(id))
            .cloned())
    }
    fn find_by_user_id(&self, user_id: &SessionId) -> Result<Option<Progress>, RepoError> {
        Ok(self
            .progresses
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.user_id().equals(user_id))
            .cloned())
    }
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        self.progresses
            .lock()
            .unwrap()
            .retain(|p| !p.user_id().equals(user_id));
        Ok(())
    }
}

/// `InMemoryDailyMetricsAggregateRepository`.
#[derive(Default)]
pub struct FakeDailyMetricsAggregateRepository {
    aggregates: Mutex<Vec<DailyMetricsAggregate>>,
}

impl FakeDailyMetricsAggregateRepository {
    pub fn all(&self) -> Vec<DailyMetricsAggregate> {
        self.aggregates.lock().unwrap().clone()
    }
}

impl DailyMetricsAggregateRepository for FakeDailyMetricsAggregateRepository {
    fn find_by_key(
        &self,
        user_id: &SessionId,
        layout: Layout,
        date: &str,
    ) -> Result<Option<DailyMetricsAggregate>, RepoError> {
        Ok(self
            .aggregates
            .lock()
            .unwrap()
            .iter()
            .find(|a| a.user_id().equals(user_id) && a.layout().equals(&layout) && a.date() == date)
            .cloned())
    }
    fn save(&self, aggregate: &DailyMetricsAggregate) -> Result<(), RepoError> {
        let mut all = self.aggregates.lock().unwrap();
        match all.iter().position(|a| {
            a.user_id().equals(aggregate.user_id())
                && a.layout().equals(&aggregate.layout())
                && a.date() == aggregate.date()
        }) {
            Some(slot) => all[slot] = aggregate.clone(),
            None => all.push(aggregate.clone()),
        }
        Ok(())
    }
    fn find_by_user_between(
        &self,
        user_id: &SessionId,
        layout: Layout,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<DailyMetricsAggregate>, RepoError> {
        // Datas YYYY-MM-DD: comparação lexicográfica == cronológica.
        Ok(self
            .aggregates
            .lock()
            .unwrap()
            .iter()
            .filter(|a| {
                a.user_id().equals(user_id)
                    && a.layout().equals(&layout)
                    && a.date() >= from_date
                    && a.date() <= to_date
            })
            .cloned()
            .collect())
    }
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        self.aggregates
            .lock()
            .unwrap()
            .retain(|a| !a.user_id().equals(user_id));
        Ok(())
    }
}

/// `InMemoryKeyMasteryTransitionRepository` (timeline append-only).
#[derive(Default)]
pub struct FakeKeyMasteryTransitionRepository {
    transitions: Mutex<Vec<KeyMasteryTransition>>,
}

impl FakeKeyMasteryTransitionRepository {
    pub fn all(&self) -> Vec<KeyMasteryTransition> {
        self.transitions.lock().unwrap().clone()
    }
}

impl KeyMasteryTransitionRepository for FakeKeyMasteryTransitionRepository {
    fn save(&self, transition: &KeyMasteryTransition) -> Result<(), RepoError> {
        self.transitions.lock().unwrap().push(transition.clone());
        Ok(())
    }
    fn find_by_user_between(
        &self,
        user_id: &SessionId,
        from_date: &str,
        to_date: &str,
    ) -> Result<Vec<KeyMasteryTransition>, RepoError> {
        Ok(self
            .transitions
            .lock()
            .unwrap()
            .iter()
            .filter(|t| t.user_id().equals(user_id) && t.date() >= from_date && t.date() <= to_date)
            .cloned()
            .collect())
    }
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        self.transitions
            .lock()
            .unwrap()
            .retain(|t| !t.user_id().equals(user_id));
        Ok(())
    }
}

/// `InMemoryProgressCardRepository` — `find_latest_by_user_id` devolve o último
/// cartão inserido do usuário (ordem de inserção == cronológica nos testes).
#[derive(Default)]
pub struct FakeProgressCardRepository {
    cards: Mutex<Vec<ProgressCard>>,
}

impl FakeProgressCardRepository {
    pub fn all(&self) -> Vec<ProgressCard> {
        self.cards.lock().unwrap().clone()
    }
}

impl ProgressCardRepository for FakeProgressCardRepository {
    fn save(&self, card: &ProgressCard) -> Result<(), RepoError> {
        let mut all = self.cards.lock().unwrap();
        match all.iter().position(|c| c.id().equals(card.id())) {
            Some(slot) => all[slot] = card.clone(),
            None => all.push(card.clone()),
        }
        Ok(())
    }
    fn find_latest_by_user_id(
        &self,
        user_id: &SessionId,
    ) -> Result<Option<ProgressCard>, RepoError> {
        // Último cartão inserido do usuário (ordem de inserção == cronológica
        // nos testes): varre de trás para frente até achar o primeiro match.
        Ok(self
            .cards
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|c| c.user_id().equals(user_id))
            .cloned())
    }
    fn delete_by_user_id(&self, user_id: &SessionId) -> Result<(), RepoError> {
        self.cards
            .lock()
            .unwrap()
            .retain(|c| !c.user_id().equals(user_id));
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Helpers de fixture (espelham os helpers dos testes da referência).

/// Sessão IDLE para `(userId, lessonId)` no layout ABNT2.
pub fn session_for(user_id: &str, lesson_id: &str) -> TypingSession {
    TypingSession::create(domain::entities::CreateTypingSessionProps {
        user_id: SessionId::parse(user_id).expect("id de teste é UUID válido"),
        lesson_id: SessionId::parse(lesson_id).expect("id de teste é UUID válido"),
        layout: Layout::create("ABNT2").expect("layout de teste é válido"),
    })
}

/// Sessão RUNNING iniciada em `now`.
pub fn running_session(user_id: &str, lesson_id: &str, now: DateTime<Utc>) -> TypingSession {
    session_for(user_id, lesson_id)
        .start(now)
        .expect("IDLE→RUNNING é transição válida")
}

/// Guarda as mensagens para os testes inspecionarem.
#[derive(Default)]
pub struct FakeEmailSender {
    pub sent: std::sync::Mutex<Vec<crate::ports::email::EmailMessage>>,
}

impl crate::ports::email::EmailSender for FakeEmailSender {
    fn send(&self, message: crate::ports::email::EmailMessage) {
        self.sent.lock().unwrap().push(message);
    }
}
