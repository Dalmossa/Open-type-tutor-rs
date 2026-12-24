//! AdaptiveLessonEngine — port de `src/domain/services/AdaptiveLessonEngine.ts`.
//!
//! RN19/RN23 (PRD §24–§25): gera lições de reforço distribuindo o alvo de
//! caracteres (150) entre pools de mastery (WEAK 60% / CONSOLIDATING 25% /
//! MASTERED 15%; LEARNING é derivado por subtração e, com os defaults, nasce
//! com ruído de ponto flutuante ~2.8e-17 < epsilon ⇒ pool inexistente), com
//! arredondamento determinístico por maior resto e desempate
//! `WEAK > CONSOLIDATING > MASTERED`.
//!
//! Paridade de ponto flutuante (ADR-029 item 4): a soma de `totalWeight`
//! segue a ordem de inserção dos pools (WEAK, CONSOLIDATING, LEARNING,
//! MASTERED, UNKNOWN — a ordem do `Map` da referência) e o comparador do sort
//! é o da referência, inclusive a tolerância de empate. Com os params de
//! produto os restos são sempre iguais ou distantes ≥ 0.25 — o comparador é
//! uma ordem total válida nesse caminho; params adversariais herdam a mesma
//! fragilidade teórica da referência.
//!
//! `userId` não é parâmetro (o corpo nunca o leu — comentário da referência);
//! a identidade do usuário já entrou via `keyPerformances`, chaveado por
//! `(userId, layout)`.

use std::collections::HashSet;

use crate::config::AdaptiveParams;
use crate::entities::{KeyPerformance, Lesson, LessonDifficulty, LessonProps, LessonType};
use crate::errors::{RepoError, ValidationError};
use crate::repositories::NGramRepository;
use crate::value_objects::Layout;

/// Erros da geração de lição de reforço: falha de storage (repositório de
/// n-gramas) ou invariante de lição (validação). Na referência, ambos são
/// `Error` cru propagado até a borda — que mapeia os dois para 500 INTERNAL
/// (`toAppError.ts`). Mantidos distintos aqui para rastreabilidade.
#[derive(Debug, thiserror::Error)]
pub enum ReinforcementLessonError {
    #[error("{0}")]
    Storage(#[from] RepoError),
    #[error("{0}")]
    Validation(#[from] ValidationError),
}

/// Estado do pool de reforço (os cinco de `MasteryState`, na ordem de
/// inserção dos pools da referência).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolState {
    Weak,
    Consolidating,
    Learning,
    Mastered,
    Unknown,
}

impl PoolState {
    const ORDER: [PoolState; 5] = [
        PoolState::Weak,
        PoolState::Consolidating,
        PoolState::Learning,
        PoolState::Mastered,
        PoolState::Unknown,
    ];

    fn from_mastery(state: crate::entities::MasteryState) -> Self {
        match state {
            crate::entities::MasteryState::Weak => Self::Weak,
            crate::entities::MasteryState::Consolidating => Self::Consolidating,
            crate::entities::MasteryState::Learning => Self::Learning,
            crate::entities::MasteryState::Mastered => Self::Mastered,
            crate::entities::MasteryState::Unknown => Self::Unknown,
        }
    }

    /// RN19 - prioridade do desempate (maior primeiro).
    fn priority(&self) -> i64 {
        match self {
            Self::Weak => 3,
            Self::Consolidating => 2,
            Self::Mastered => 1,
            Self::Learning => 0,
            Self::Unknown => -1,
        }
    }
}

/// Alocação de caracteres de um pool — espelho de `PoolAllocation`.
#[derive(Debug, Clone)]
struct PoolAllocation {
    mastery_state: PoolState,
    weight: f64,
    target_count: i64,
    keys: Vec<KeyPerformance>,
}

/// Motor de lições de reforço (construído com o repositório de n-gramas e os
/// params — convenção do construtor da referência, `params = adaptiveParams`).
/// Trait object (`&dyn NGramRepository`): injeção por interface, como a
/// referência; o motor não é caminho crítico de CPU.
pub struct AdaptiveLessonEngine<'a> {
    ngram: &'a dyn NGramRepository,
    params: AdaptiveParams,
}

/// Comprimento mínimo de padrão pedido ao repositório (`MINIMUM_PATTERN_LENGTH`).
const MINIMUM_PATTERN_LENGTH: i64 = 1;

impl<'a> AdaptiveLessonEngine<'a> {
    pub fn new(ngram: &'a dyn NGramRepository, params: AdaptiveParams) -> Self {
        Self { ngram, params }
    }

    /// Gera a lição de reforço. `forced_target_keys` Some+non-empty substitui a
    /// resolução por pools (PRD §24); conteúdo vem dos padrões do corpus
    /// (PRD §25) ou, sem padrões, das próprias teclas-alvo (§24.3).
    pub fn generate_reinforcement_lesson(
        &self,
        key_performances: &[KeyPerformance],
        layout: Layout,
        level: i64,
        forced_target_keys: Option<&[String]>,
    ) -> Result<Lesson, ReinforcementLessonError> {
        let target_characters = self.params.reinforcement_target_characters;

        let target_keys: Vec<String> = match forced_target_keys {
            Some(keys) if !keys.is_empty() => keys.to_vec(),
            _ => self.resolve_target_keys(key_performances, target_characters),
        };

        // PRD §25 - conteúdo a partir de padrões linguísticos reais (corpus de
        // frases), aproximando do alvo de caracteres (§24.3). Se o repositório
        // não devolver padrões, cai de volta para as teclas-alvo (sem perder a
        // lição válida).
        let patterns = self
            .ngram
            .get_patterns(layout, &target_keys, MINIMUM_PATTERN_LENGTH)?;
        let content = self.generate_lesson_content(&patterns, &target_keys, target_characters);

        Lesson::create(LessonProps {
            id: None,
            title: format!("Lição de Reforço - Nível {level}"),
            content,
            target_keys,
            difficulty: LessonDifficulty::Reinforcement,
            r#type: LessonType::Reinforcement,
            level,
            layout,
            pedagogical_phase: None,
            lesson_in_phase: None,
        })
        .map_err(ReinforcementLessonError::from)
    }

    fn resolve_target_keys(
        &self,
        key_performances: &[KeyPerformance],
        target_characters: i64,
    ) -> Vec<String> {
        let pools = self.categorize_into_pools(key_performances);
        let allocations = self.allocate_characters(pools, target_characters);
        let selected = self.select_target_keys(&allocations);

        if !selected.is_empty() {
            return selected;
        }

        // RN23 (§24.4) - Fallback sem pool selecionável: usuário novo, todas as
        // teclas UNKNOWN/LEARNING. Usa as teclas praticadas, ordenadas por
        // frequência de N-gram (sort estável + dedup preservando a primeira
        // ocorrência — o `[...new Set(arr.sort(...))]` da referência).
        let mut keys: Vec<String> = key_performances
            .iter()
            .map(|kp| kp.logical_key().to_string())
            .collect();
        keys.sort_by(|a, b| {
            self.ngram
                .get_frequency(b)
                .cmp(&self.ngram.get_frequency(a))
        });
        let mut seen = HashSet::new();
        keys.into_iter()
            .filter(|k| seen.insert(k.clone()))
            .collect()
    }

    /// Pools na ordem de inserção da referência (a iteração do `Map` governa a
    /// soma de ponto flutuante de `totalWeight` — ADR-029 item 4).
    fn categorize_into_pools(
        &self,
        key_performances: &[KeyPerformance],
    ) -> Vec<(PoolState, Vec<KeyPerformance>)> {
        let mut pools: Vec<(PoolState, Vec<KeyPerformance>)> =
            PoolState::ORDER.iter().map(|s| (*s, Vec::new())).collect();

        for kp in key_performances {
            let state = PoolState::from_mastery(kp.mastery_state());
            if let Some(pool) = pools.iter_mut().find(|(s, _)| *s == state) {
                pool.1.push(kp.clone());
            }
        }

        pools
    }

    /// PRD §24.1 - pesos por estado. LEARNING é derivado por subtração (nesta
    /// ordem: `1 - WEAK - CONSOLIDATING - MASTERED`), nunca paramétrico — e
    /// nasce com ruído de ponto flutuante.
    fn pool_weights(&self) -> [(PoolState, f64); 5] {
        [
            (PoolState::Weak, self.params.weak_pool_weight),
            (
                PoolState::Consolidating,
                self.params.consolidating_pool_weight,
            ),
            (PoolState::Mastered, self.params.mastered_pool_weight),
            (
                PoolState::Learning,
                1.0 - self.params.weak_pool_weight
                    - self.params.consolidating_pool_weight
                    - self.params.mastered_pool_weight,
            ),
            (PoolState::Unknown, 0.0),
        ]
    }

    fn allocate_characters(
        &self,
        pools: Vec<(PoolState, Vec<KeyPerformance>)>,
        target_characters: i64,
    ) -> Vec<PoolAllocation> {
        let mut selected = self.select_reinforcement_pools(&pools);

        if selected.is_empty() {
            return Vec::new();
        }

        // Soma na ordem de inserção dos pools (ordem do `Map` da referência) —
        // mesma sequência de ponto flutuante do laço original.
        let total_weight: f64 = selected.iter().map(|pool| pool.weight).sum();
        let mut remaining_chars = target_characters;

        for pool in selected.iter_mut() {
            let base_count = (pool.weight / total_weight * target_characters as f64).floor() as i64;
            pool.target_count = base_count;
            remaining_chars -= base_count;
        }

        self.sort_by_remainder_then_priority(&mut selected, total_weight, target_characters);

        for pool in selected.iter_mut() {
            if remaining_chars <= 0 {
                break;
            }
            let available = pool.keys.len() as i64;
            let can_add = (remaining_chars).min(available - pool.target_count);
            if can_add > 0 {
                pool.target_count += can_add;
                remaining_chars -= can_add;
            }
        }

        selected
    }

    /// PRD §24.1 - pool derivado (LEARNING = 0%) tem ruído de ponto flutuante
    /// após a subtração; peso ~0 (≤ epsilon) é tratado como pool inexistente
    /// de reforço. Estado fora dos quatro ponderados (UNKNOWN) vale 0.
    fn select_reinforcement_pools(
        &self,
        pools: &[(PoolState, Vec<KeyPerformance>)],
    ) -> Vec<PoolAllocation> {
        let weights = self.pool_weights();
        let mut selected = Vec::new();

        for (state, keys) in pools {
            let weight = weights
                .iter()
                .find(|(s, _)| s == state)
                .map(|(_, w)| *w)
                .unwrap_or(0.0);
            if !keys.is_empty() && weight > self.params.min_pool_weight_epsilon {
                selected.push(PoolAllocation {
                    mastery_state: *state,
                    weight,
                    target_count: 0,
                    keys: keys.clone(),
                });
            }
        }

        selected
    }

    /// RN19 - desempate de arredondamento: primeiro o resto decimal (maior
    /// primeiro), e no empate de resto (dentro da tolerância) a prioridade do
    /// estado do pool. Estável, como o `Array.sort` do JS.
    fn sort_by_remainder_then_priority(
        &self,
        pools: &mut [PoolAllocation],
        total_weight: f64,
        target_characters: i64,
    ) {
        let remainder_of = |pool: &PoolAllocation| -> f64 {
            let proportional_share = pool.weight / total_weight * target_characters as f64;
            proportional_share - proportional_share.floor()
        };

        pools.sort_by(|a, b| {
            let remainder_a = remainder_of(a);
            let remainder_b = remainder_of(b);

            if (remainder_a - remainder_b).abs() > self.params.pool_remainder_tie_epsilon {
                // Maior resto primeiro (remainderB - remainderA < 0 ⇒ a antes).
                remainder_b
                    .partial_cmp(&remainder_a)
                    .unwrap_or(std::cmp::Ordering::Equal)
            } else {
                b.mastery_state.priority().cmp(&a.mastery_state.priority())
            }
        });
    }

    /// Teclas de cada pool, ordenadas por frequência de N-gram (desc, estável),
    /// até o limite alocado.
    fn select_target_keys(&self, allocations: &[PoolAllocation]) -> Vec<String> {
        let mut target_keys = Vec::new();

        for pool in allocations {
            let mut sorted_keys = pool.keys.clone();
            sorted_keys.sort_by(|a, b| {
                self.ngram
                    .get_frequency(b.logical_key())
                    .cmp(&self.ngram.get_frequency(a.logical_key()))
            });

            let to_take = (pool.target_count as usize).min(sorted_keys.len());
            for key in sorted_keys.iter().take(to_take) {
                target_keys.push(key.logical_key().to_string());
            }
        }

        target_keys
    }

    /// PRD §24.3 - conteúdo: padrões do corpus enquanto couberem no alvo de
    /// caracteres (sobra de uma unidade pelo separador, como no
    /// `content.length + pattern.length + 1` da referência); sem padrões,
    /// teclas-alvo únicas. Comprimento em code points (o `.length` do JS
    /// conta UTF-16; para o corpus ASCII normalizado — ADR-016 da referência
    /// — e caracteres BMP pré-compostos, as cont coincidem).
    fn generate_lesson_content(
        &self,
        patterns: &[String],
        target_keys: &[String],
        target_characters: i64,
    ) -> String {
        if patterns.is_empty() {
            let mut seen = HashSet::new();
            let unique: Vec<String> = target_keys
                .iter()
                .filter(|k| seen.insert((*k).clone()))
                .cloned()
                .collect();
            return unique.join(" ");
        }

        let mut content = String::new();
        let mut content_len: i64 = 0;
        for pattern in patterns {
            let pattern_len = pattern.chars().count() as i64;
            if content_len + pattern_len + 1 > target_characters {
                break;
            }
            if !content.is_empty() {
                content.push(' ');
                content_len += 1;
            }
            content.push_str(pattern);
            content_len += pattern_len;
        }
        if content.is_empty() {
            target_keys.join(" ")
        } else {
            content
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{KeyAttempt, KeyPerformanceProps, MasteryState};
    use crate::errors::RepoError;
    use crate::value_objects::SessionId;
    use chrono::{DateTime, TimeZone, Utc};
    use std::collections::BTreeMap;

    /// Mock espelhando `createMockNGramRepository` da referência (padrões
    /// vazios; frequências dos n-gramas comuns do corpus).
    struct MockNGramRepository {
        ngrams: BTreeMap<String, i64>,
    }

    impl MockNGramRepository {
        fn new() -> Self {
            let mut ngrams = BTreeMap::new();
            for (seq, freq) in [
                ("a", 100),
                ("b", 50),
                ("c", 50),
                ("d", 50),
                ("e", 100),
                ("f", 30),
                ("g", 30),
                ("h", 20),
                ("i", 100),
                ("j", 20),
                ("ab", 80),
                ("de", 80),
                ("ei", 60),
                ("ar", 70),
                ("te", 70),
            ] {
                ngrams.insert(seq.to_string(), freq);
            }
            Self { ngrams }
        }
    }

    impl NGramRepository for MockNGramRepository {
        fn get_patterns(
            &self,
            _layout: Layout,
            _target_keys: &[String],
            _minimum_length: i64,
        ) -> Result<Vec<String>, RepoError> {
            Ok(vec![])
        }

        fn get_frequency(&self, sequence: &str) -> i64 {
            *self.ngrams.get(sequence).unwrap_or(&0)
        }
    }

    fn user_id() -> SessionId {
        SessionId::parse("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn abnt2() -> Layout {
        Layout::create("ABNT2").unwrap()
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
    }

    /// Espelho de `createKeyPerformance` da referência: `attempts` tentativas
    /// (as `errors` primeiras são erro), latência fixa, e override final do
    /// estado de mastery via reconstruct.
    fn create_key_performance(
        logical_key: &str,
        attempts: i64,
        errors: i64,
        average_latency_ms: f64,
        mastery_state: Option<MasteryState>,
    ) -> KeyPerformance {
        let mut kp = KeyPerformance::create(KeyPerformanceProps {
            id: None,
            user_id: user_id(),
            logical_key: logical_key.to_string(),
            layout: abnt2(),
            attempts: None,
            errors: None,
            average_latency_ms: None,
            last_practiced_at: None,
            consecutive_mastery_sessions: None,
            regression_sessions: None,
            mastery_state: None,
        })
        .unwrap();

        for i in 0..attempts {
            kp = kp.record_attempt(
                KeyAttempt {
                    is_error: i < errors,
                    latency_ms: average_latency_ms as i64,
                },
                now(),
            );
        }

        if let Some(state) = mastery_state {
            let mut internal = kp.to_internal();
            internal.mastery_state = state;
            kp = KeyPerformance::reconstruct(internal);
        }

        kp
    }

    fn create_mock_key_performances() -> Vec<KeyPerformance> {
        vec![
            create_key_performance("a", 10, 5, 400.0, Some(MasteryState::Weak)),
            create_key_performance("b", 10, 2, 300.0, Some(MasteryState::Consolidating)),
            create_key_performance("c", 10, 1, 150.0, Some(MasteryState::Learning)),
            create_key_performance("d", 10, 0, 100.0, Some(MasteryState::Learning)),
            create_key_performance("e", 10, 8, 500.0, Some(MasteryState::Weak)),
            create_key_performance("f", 10, 3, 250.0, Some(MasteryState::Consolidating)),
            create_key_performance("g", 10, 1, 100.0, Some(MasteryState::Learning)),
            create_key_performance("h", 10, 0, 80.0, Some(MasteryState::Learning)),
            create_key_performance("i", 10, 6, 450.0, Some(MasteryState::Weak)),
            create_key_performance("j", 10, 2, 200.0, Some(MasteryState::Consolidating)),
        ]
    }

    fn engine<'a>(repo: &'a MockNGramRepository) -> AdaptiveLessonEngine<'a> {
        AdaptiveLessonEngine::new(repo, AdaptiveParams::defaults())
    }

    #[test]
    fn rn19_distribui_150_caracteres_entre_os_pools() {
        // WEAK 60% / CONSOLIDATING 25% (LEARNING derivado ~0 é pool inexistente
        // com os defaults; MASTERED vazio também sai).
        let repo = MockNGramRepository::new();
        let kps = create_mock_key_performances();
        let lesson = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 1, None)
            .unwrap();

        assert!(!lesson.target_keys().is_empty());
        assert!(lesson.target_keys().len() <= 150);
    }

    #[test]
    fn rn19_desempate_determinatico_weak_prioritario() {
        // Estados calculados: a=CONSOLIDATING (0.46), b/c=LEARNING (pool fora).
        // Só o pool CONSOLIDATING entra → tecla "a" é selecionada.
        let repo = MockNGramRepository::new();
        let kps = vec![
            create_key_performance("a", 10, 5, 350.0, None),
            create_key_performance("b", 10, 3, 300.0, None),
            create_key_performance("c", 10, 1, 200.0, None),
        ];
        let lesson = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 1, None)
            .unwrap();
        assert!(lesson.target_keys().contains(&"a".to_string()));
    }

    #[test]
    fn rn19_prioriza_weak_sobre_consolidating_em_empate_de_arredondamento() {
        let repo = MockNGramRepository::new();
        let kps = vec![
            create_key_performance("a", 20, 10, 400.0, Some(MasteryState::Weak)),
            create_key_performance("b", 20, 5, 300.0, Some(MasteryState::Consolidating)),
            create_key_performance("c", 20, 1, 150.0, Some(MasteryState::Learning)),
            create_key_performance("d", 20, 0, 100.0, Some(MasteryState::Learning)),
        ];
        let lesson = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 1, None)
            .unwrap();

        // Teclas WEAK aparecem primeiro em targetKeys.
        let weak_index = lesson.target_keys().iter().position(|k| k == "a");
        let consolidating_index = lesson.target_keys().iter().position(|k| k == "b");
        if let (Some(w), Some(c)) = (weak_index, consolidating_index) {
            assert!(w < c);
        }
    }

    #[test]
    fn pool_vazio_redistribui_para_os_outros() {
        // Só WEAK: os 150 caracteres inteiros vão para o pool WEAK.
        let repo = MockNGramRepository::new();
        let kps = vec![
            create_key_performance("a", 10, 8, 500.0, Some(MasteryState::Weak)),
            create_key_performance("b", 10, 7, 450.0, Some(MasteryState::Weak)),
        ];
        let lesson = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 1, None)
            .unwrap();
        assert!(!lesson.target_keys().is_empty());
        assert!(lesson.target_keys().contains(&"a".to_string()));
        assert!(lesson.target_keys().contains(&"b".to_string()));
    }

    #[test]
    fn redistribui_de_consolidating_para_weak_quando_learning_vazio() {
        let repo = MockNGramRepository::new();
        let kps = vec![
            create_key_performance("a", 10, 5, 350.0, Some(MasteryState::Weak)),
            create_key_performance("b", 10, 3, 300.0, Some(MasteryState::Consolidating)),
        ];
        let lesson = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 1, None)
            .unwrap();
        assert!(!lesson.target_keys().is_empty());
    }

    #[test]
    fn prd243_respeita_reinforcement_target_characters() {
        // 50 teclas: 10 WEAK, 20 CONSOLIDATING, 20 LEARNING (fora).
        let repo = MockNGramRepository::new();
        let kps: Vec<KeyPerformance> = (0..50)
            .map(|i| {
                let state = if i < 10 {
                    MasteryState::Weak
                } else if i < 30 {
                    MasteryState::Consolidating
                } else {
                    MasteryState::Learning
                };
                create_key_performance(
                    &((97 + i) as u8 as char).to_string(),
                    10,
                    i / 2,
                    (200 + i * 5) as f64,
                    Some(state),
                )
            })
            .collect();
        let lesson = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 1, None)
            .unwrap();
        assert!(lesson.target_keys().len() <= 150);
    }

    #[test]
    fn ngram_frequency_ordena_chaves_dentro_do_pool() {
        // 'a' tem frequência 100, 'z' tem 0 → 'a' primeiro.
        let repo = MockNGramRepository::new();
        let kps = vec![
            create_key_performance("a", 10, 5, 350.0, Some(MasteryState::Weak)),
            create_key_performance("z", 10, 5, 350.0, Some(MasteryState::Weak)),
        ];
        let lesson = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 1, None)
            .unwrap();

        let a_index = lesson.target_keys().iter().position(|k| k == "a");
        let z_index = lesson.target_keys().iter().position(|k| k == "z");
        if let (Some(a), Some(z)) = (a_index, z_index) {
            assert!(a < z);
        }
    }

    #[test]
    fn layout_isolation_gera_licoes_validas_para_cada_layout() {
        let repo = MockNGramRepository::new();
        let kps = vec![
            create_key_performance("a", 10, 5, 350.0, Some(MasteryState::Weak)),
            create_key_performance("b", 10, 3, 300.0, Some(MasteryState::Consolidating)),
        ];
        let us_layout = Layout::create("US-INTERNATIONAL").unwrap();
        let lesson_abnt2 = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 1, None)
            .unwrap();
        let lesson_us = engine(&repo)
            .generate_reinforcement_lesson(&kps, us_layout, 1, None)
            .unwrap();
        assert!(!lesson_abnt2.target_keys().is_empty());
        assert!(!lesson_us.target_keys().is_empty());
    }

    #[test]
    fn rn23_fallback_sem_pool_selecionavel() {
        // Teclas exclusivamente UNKNOWN/LEARNING → fallback usa as teclas
        // praticadas ordenadas por frequência (PRD §24.4).
        let repo = MockNGramRepository::new();
        let kps = vec![
            create_key_performance("a", 2, 0, 200.0, Some(MasteryState::Unknown)),
            create_key_performance("s", 5, 0, 200.0, Some(MasteryState::Learning)),
        ];
        let lesson = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 1, None)
            .unwrap();

        assert_eq!(lesson.r#type(), LessonType::Reinforcement);
        assert!(!lesson.target_keys().is_empty());
        assert!(lesson.target_keys().contains(&"s".to_string()));
        assert!(lesson.target_keys().contains(&"a".to_string()));
        assert!(!lesson.content().is_empty());
    }

    #[test]
    fn sem_dados_de_performance_gera_licao_invalida() {
        // Sem KeyPerformance nenhuma → targetKeys vazio → conteúdo vazio →
        // "Conteúdo é obrigatório" (a referência rejeita com o mesmo erro).
        let repo = MockNGramRepository::new();
        let err = engine(&repo)
            .generate_reinforcement_lesson(&[], abnt2(), 1, None)
            .unwrap_err();
        assert_eq!(err.to_string(), "Conteúdo é obrigatório");
    }

    #[test]
    fn forced_target_keys_substituem_a_resolucao_por_pools() {
        let repo = MockNGramRepository::new();
        let kps = create_mock_key_performances();
        let forced = vec!["q".to_string(), "w".to_string()];
        let lesson = engine(&repo)
            .generate_reinforcement_lesson(&kps, abnt2(), 3, Some(&forced))
            .unwrap();
        assert_eq!(lesson.target_keys(), &forced);
        assert_eq!(lesson.title(), "Lição de Reforço - Nível 3");
    }
}
