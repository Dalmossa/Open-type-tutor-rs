//! InMemoryNGramRepository — port de
//! `src/infrastructure/repositories/InMemoryNGramRepository.ts` + corpus
//! `phraseCorpus.ts` (ADR-007/016 da referência, PRD §25).
//!
//! Particularidades da referência portadas fielmente:
//! - **Frases só no layout ABNT2** (`layout.value === 'ABNT2' ? [...] : []`) —
//!   o corpus pt-BR não faz sentido no teclado US-INTERNATIONAL;
//! - **Cache de frequências conta todas as substrings** de palavras + frases
//!   (O(n²) por padrão; ~800k instâncias no corpus de 500 frases — mesmo
//!   custo da referência em V8, uma vez por construção);
//! - **Duplicatas no word list valem** ('a' e 'todo' aparecem duas vezes em
//!   ABNT2 — a frequência reflete, como no `countNgrams` da referência);
//! - **Fallback de combinações usa aleatoriedade** (`Math.random` — 20
//!   combinações quando há <10 padrões); o port usa um LCG interno sementeado
//!   pelo relógio (mesma natureza não-determinística, sem dependência `rand`);
//! - **Teto de 100 padrões** (`MAX_PATTERN_RESULTS`) — é ele que mantém a
//!   ordenação por cobertura válida nas frases quando as palavras também
//!   casam (as palavras entram depois e o corte occurs antes);
//! - `pattern.length` do JS = UTF-16; após normalização o corpus é ASCII, então
//!   `len()` (bytes) coincide (com `debug_assert`).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use domain::errors::RepoError;
use domain::repositories::NGramRepository;
use domain::value_objects::Layout;

mod phrase_corpus;

use phrase_corpus::RAW_PHRASES;

/// Teto de resultados de `getPatterns` (`MAX_PATTERN_RESULTS` da referência).
const MAX_PATTERN_RESULTS: usize = 100;
/// Abaixo disso de padrões, entra o fallback de combinações.
const MIN_PATTERNS_FOR_COMBINATIONS: usize = 10;
/// Quantidade de combinações geradas no fallback.
const COMBINATION_COUNT: usize = 20;

/// `normalizeAscii` da referência: NFD + remoção de combinantes
/// (U+0300–U+036F) + aspas curvas → retas + trim. O corpus é estático e só
/// contém pré-compostos do Latin-1; o mapeamento estático é equivalente ao
/// NFD+remoção para esses dados — travado por teste de propriedade (toda
/// frase/palavra do corpus normaliza para ASCII puro).
pub fn normalize_ascii(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => out.push('a'),
            'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => out.push('A'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'È' | 'É' | 'Ê' | 'Ë' => out.push('E'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'Ì' | 'Í' | 'Î' | 'Ï' => out.push('I'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => out.push('o'),
            'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => out.push('O'),
            'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
            'Ù' | 'Ú' | 'Û' | 'Ü' => out.push('U'),
            'ç' => out.push('c'),
            'Ç' => out.push('C'),
            'ñ' => out.push('n'),
            'Ñ' => out.push('N'),
            '“' | '”' => out.push('"'),
            '‘' | '’' => out.push('\''),
            _ => out.push(ch),
        }
    }
    out.trim().to_string()
}

/// Word list ABNT2 da referência — verbatim (incluindo as duplicatas 'a' e
/// 'todo', que a frequência conta como no `countNgrams` de origem).
const ABNT2_WORDS: &[&str] = &[
    "a",
    "s",
    "d",
    "f",
    "j",
    "k",
    "l",
    ";",
    "as",
    "df",
    "jk",
    "kl",
    ";l",
    "asdf",
    "jkl;",
    "o",
    "e",
    "a",
    "i",
    "u",
    "os",
    "de",
    "da",
    "do",
    "em",
    "um",
    "para",
    "com",
    "que",
    "na",
    "no",
    "se",
    "te",
    "me",
    "nos",
    "vos",
    "lhe",
    "eles",
    "elas",
    "este",
    "essa",
    "isto",
    "aquilo",
    "aqui",
    "ali",
    "lá",
    "cá",
    "muito",
    "pouco",
    "todo",
    "todo",
    "cada",
    "qualquer",
    "nenhum",
    "bom",
    "mau",
    "grande",
    "pequeno",
    "novo",
    "velho",
    "bonito",
    "feio",
    "casa",
    "carro",
    "livro",
    "mesa",
    "cadeira",
    "porta",
    "janela",
    "trabalhar",
    "estudar",
    "comer",
    "beber",
    "dormir",
    "acordar",
    "correr",
    "andar",
    "falar",
    "ouvir",
    "ver",
    "ler",
    "escrever",
    "pensar",
];

/// Word list US-INTERNATIONAL da referência — verbatim.
const US_WORDS: &[&str] = &[
    "a", "s", "d", "f", "j", "k", "l", ";", "q", "w", "e", "r", "t", "y", "u", "i", "o", "p", "z",
    "x", "c", "v", "b", "n", "m", ",", ".", "/", "the", "and", "you", "that", "was", "for", "are",
    "with", "his", "they", "this", "have", "from", "one", "had", "by", "word", "but", "not",
    "what", "all", "were", "we", "when", "your", "can", "said", "there", "use", "an", "each",
    "which", "she", "do", "how", "their", "if", "will", "up", "other", "about", "out", "many",
    "then", "them", "these", "so", "some", "her", "would", "make", "like", "him", "into", "time",
    "has", "look", "two", "more", "write", "go", "see", "number", "no", "way", "could", "people",
    "my", "than", "first", "water", "been", "call", "who", "oil", "its", "now", "find", "long",
    "down", "day", "did", "get", "come", "made", "may", "part", "over", "new", "sound",
];

/// Frases pt-BR normalizadas (equivalente ao `PT_BR_PHRASES` do módulo —
/// computado uma vez por processo).
fn pt_br_phrases() -> &'static Vec<String> {
    static PHRASES: OnceLock<Vec<String>> = OnceLock::new();
    PHRASES.get_or_init(|| {
        RAW_PHRASES
            .iter()
            .map(|phrase| normalize_ascii(phrase))
            .filter(|phrase| !phrase.is_empty())
            .collect()
    })
}

/// Conta todas as substrings de `pattern` no cache (o `countNgrams` da
/// referência — inclusive as com espaço/pontuação).
fn count_ngrams(pattern: &str, cache: &mut HashMap<String, i64>) {
    debug_assert!(
        pattern.is_ascii(),
        "corpus normalizado é ASCII — slice por byte é seguro"
    );
    let len = pattern.len();
    for i in 0..len {
        for j in i + 1..=len {
            *cache.entry(pattern[i..j].to_string()).or_insert(0) += 1;
        }
    }
}

/// LCG 64-bit — substitui o `Math.random` da referência no fallback de
/// combinações (semente: nanossegundos do relógio do sistema; mesma natureza
/// não-determinística, sem dependência `rand`).
struct Lcg(u64);

impl Lcg {
    fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x2545_F491_4F6C_DD1D);
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        // Constantes do LCG (Knuth) — literais sem agrupamento para não
        // violar o lint de agrupamento inconsistente de dígitos.
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }
}

/// Repositório de n-gramas em memória (port do `InMemoryNGramRepository`).
pub struct InMemoryNGramRepository {
    words_by_layout: HashMap<String, Vec<String>>,
    frequency_cache: HashMap<String, i64>,
}

impl InMemoryNGramRepository {
    /// Constrói o repositório: normaliza os word lists e conta todas as
    /// substrings de palavras + frases no cache de frequências (custo único
    /// por instância, como na referência — o composition root (F4) cria uma).
    pub fn new() -> Self {
        let words_by_layout = HashMap::from([
            (
                "ABNT2".to_string(),
                ABNT2_WORDS
                    .iter()
                    .map(|word| normalize_ascii(word))
                    .collect::<Vec<_>>(),
            ),
            (
                "US-INTERNATIONAL".to_string(),
                US_WORDS
                    .iter()
                    .map(|word| normalize_ascii(word))
                    .collect::<Vec<_>>(),
            ),
        ]);

        let mut frequency_cache: HashMap<String, i64> = HashMap::new();
        for words in words_by_layout.values() {
            for word in words {
                count_ngrams(word, &mut frequency_cache);
            }
        }
        for phrase in pt_br_phrases() {
            count_ngrams(phrase, &mut frequency_cache);
        }

        Self {
            words_by_layout,
            frequency_cache,
        }
    }
}

impl Default for InMemoryNGramRepository {
    fn default() -> Self {
        Self::new()
    }
}

impl NGramRepository for InMemoryNGramRepository {
    fn get_patterns(
        &self,
        layout: Layout,
        target_keys: &[String],
        minimum_length: i64,
    ) -> Result<Vec<String>, RepoError> {
        let words: &[String] = self
            .words_by_layout
            .get(layout.value())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        // Frases são corpus pt-BR e só fazem sentido no layout com teclado que
        // as digita (caracteres ASCII sem composição) — paridade da referência.
        let phrases: &[String] = if layout.value() == "ABNT2" {
            pt_br_phrases()
        } else {
            &[]
        };

        let matches = |pool: &[String]| -> Vec<String> {
            pool.iter()
                .filter(|pattern| {
                    (pattern.len() as i64) >= minimum_length
                        && target_keys.iter().any(|key| pattern.contains(key.as_str()))
                })
                .cloned()
                .collect()
        };

        let phrase_matches = rank_by_target_coverage(&matches(phrases), target_keys);
        let word_matches = matches(words);

        let mut patterns = phrase_matches;
        let mut seen: HashSet<String> = patterns.iter().cloned().collect();
        for word in word_matches {
            if seen.insert(word.clone()) {
                patterns.push(word);
            }
        }

        if patterns.len() < MIN_PATTERNS_FOR_COMBINATIONS {
            patterns.extend(generate_combinations(target_keys, minimum_length));
        }

        patterns.truncate(MAX_PATTERN_RESULTS);
        Ok(patterns)
    }

    fn get_frequency(&self, sequence: &str) -> i64 {
        *self.frequency_cache.get(sequence).unwrap_or(&0)
    }
}

/// Ordena por cobertura de targetKeys (maior primeiro), empate por comprimento
/// asc — o `rankByTargetCoverage` da referência (sort estável nos dois).
/// Cobertura conta chaves **distintas** (`[...keySet]` da referência).
fn rank_by_target_coverage(patterns: &[String], target_keys: &[String]) -> Vec<String> {
    let mut unique_keys: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for key in target_keys {
        if seen.insert(key.clone()) {
            unique_keys.push(key.clone());
        }
    }

    let coverage = |pattern: &str| -> usize {
        unique_keys
            .iter()
            .filter(|key| pattern.contains(key.as_str()))
            .count()
    };

    let mut sorted = patterns.to_vec();
    sorted.sort_by(|a, b| {
        coverage(b)
            .cmp(&coverage(a))
            .then_with(|| a.len().cmp(&b.len()))
    });
    sorted
}

/// Fallback de combinações — o `generateCombinations` da referência: 20
/// combinações de `length` keys aleárias (aleatoriedade preservada via LCG).
fn generate_combinations(keys: &[String], length: i64) -> Vec<String> {
    let mut results = Vec::new();
    if keys.is_empty() {
        return results;
    }
    let mut rng = Lcg::new();
    for _ in 0..COMBINATION_COUNT {
        let mut combination = String::new();
        for _ in 0..length {
            let index = (rng.next() % keys.len() as u64) as usize;
            // Chaves vazias são ignoradas (o `if (key)` da referência).
            if let Some(key) = keys.get(index).filter(|key| !key.is_empty()) {
                combination.push_str(key);
            }
        }
        results.push(combination);
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    /// Instância compartilhada entre os testes (imutável; a construção conta
    /// ~800k substrings — uma vez por processo, como no composition root).
    fn repo() -> &'static InMemoryNGramRepository {
        static REPO: OnceLock<InMemoryNGramRepository> = OnceLock::new();
        REPO.get_or_init(InMemoryNGramRepository::new)
    }

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn corpus_normaliza_para_ascii_puro() {
        // Teste de propriedade que valida o mapeamento estático: todo o corpus
        // (500 frases + word lists) normaliza para ASCII puro — se um dia
        // entrar caractere fora do mapa, este teste quebra.
        for phrase in RAW_PHRASES {
            let normalized = normalize_ascii(phrase);
            assert!(
                normalized.is_ascii(),
                "frase não normaliza para ASCII: {phrase:?}"
            );
        }
        for word in ABNT2_WORDS.iter().chain(US_WORDS.iter()) {
            assert!(normalize_ascii(word).is_ascii(), "palavra: {word:?}");
        }
    }

    #[test]
    fn normalize_ascii_remove_diacriticos_e_aspas_e_apara_trim() {
        assert_eq!(
            normalize_ascii("A disciplina é a ponte entre a intenção e o resultado."),
            "A disciplina e a ponte entre a intencao e o resultado."
        );
        assert_eq!(normalize_ascii("  lá cá ção  "), "la ca cao");
        assert_eq!(normalize_ascii("“aspas” ‘simples’"), "\"aspas\" 'simples'");
        // Acentos mantidos como no esperado da referência (não lowercase).
        assert_eq!(normalize_ascii("ÁÉÍÓÚ"), "AEIOU");
    }

    #[test]
    fn get_frequency_retorna_frequencia_para_n_gramas_existentes() {
        for key in ["a", "s", "d", "f", "j", "k", "l", ";"] {
            assert!(repo().get_frequency(key) > 0, "key {key:?}");
        }
    }

    #[test]
    fn get_frequency_retorna_zero_para_sequencia_inexistente() {
        assert_eq!(repo().get_frequency("xyz"), 0);
        assert_eq!(repo().get_frequency(""), 0);
    }

    #[test]
    fn get_frequency_retorna_bigramas_trigramas_comuns() {
        for ngram in ["as", "df", "jk", "kl", "asdf", "jkl;"] {
            assert!(repo().get_frequency(ngram) > 0, "n-gram {ngram:?}");
        }
    }

    #[test]
    fn get_frequency_retorna_palavras_comuns_em_portugues() {
        for word in ["de", "da", "do", "em", "para", "com"] {
            assert!(repo().get_frequency(word) > 0, "word {word:?}");
        }
    }

    #[test]
    fn get_patterns_abnt2_retorna_padroes_com_as_target_keys() {
        let patterns = repo()
            .get_patterns(
                Layout::create("ABNT2").unwrap(),
                &keys(&["a", "s", "d", "f"]),
                2,
            )
            .unwrap();

        assert!(!patterns.is_empty());
        for pattern in &patterns {
            assert!(pattern.len() >= 2);
            assert!(
                ["a", "s", "d", "f"].iter().any(|k| pattern.contains(*k)),
                "padrão sem target key: {pattern:?}"
            );
        }
    }

    #[test]
    fn get_patterns_abnt2_inclui_frases_do_corpus() {
        let patterns = repo()
            .get_patterns(Layout::create("ABNT2").unwrap(), &keys(&["a", "s"]), 5)
            .unwrap();
        assert!(patterns.iter().any(|p| p.len() > 5));
    }

    #[test]
    fn get_patterns_ordena_frases_por_cobertura_de_target_keys() {
        // Paridade literal do teste da referência: cobertura não-crescente ao
        // longo da lista. Vale porque o teto de 100 corta antes das palavras
        // (frases casam em centenas) — portado com o teto fiel.
        let target = keys(&["a", "s", "d", "f"]);
        let coverage = |p: &str| target.iter().filter(|k| p.contains(k.as_str())).count();

        let patterns = repo()
            .get_patterns(Layout::create("ABNT2").unwrap(), &target, 3)
            .unwrap();

        for pair in patterns.windows(2) {
            let (prev, curr) = (pair[0].as_str(), pair[1].as_str());
            assert!(coverage(prev) >= coverage(curr), "{prev:?} → {curr:?}");
        }
    }

    #[test]
    fn get_patterns_nao_retorna_duplicatas() {
        let patterns = repo()
            .get_patterns(Layout::create("ABNT2").unwrap(), &keys(&["a", "s"]), 2)
            .unwrap();
        let unique: HashSet<&String> = patterns.iter().collect();
        assert_eq!(unique.len(), patterns.len());
    }

    #[test]
    fn get_patterns_limita_a_max_pattern_results() {
        let patterns = repo()
            .get_patterns(Layout::create("ABNT2").unwrap(), &keys(&["a"]), 1)
            .unwrap();
        assert!(patterns.len() <= MAX_PATTERN_RESULTS);
    }

    #[test]
    fn get_patterns_gera_combinacoes_quando_poucos_padroes() {
        // 'z' não casa praticamente nada no corpus ABNT2 → fallback.
        let patterns = repo()
            .get_patterns(Layout::create("ABNT2").unwrap(), &keys(&["z"]), 5)
            .unwrap();
        assert!(!patterns.is_empty());
    }

    #[test]
    fn get_patterns_respeita_minimum_length() {
        let patterns = repo()
            .get_patterns(
                Layout::create("ABNT2").unwrap(),
                &keys(&["a", "s", "d", "f"]),
                5,
            )
            .unwrap();
        for pattern in &patterns {
            assert!(pattern.len() >= 5);
        }
    }

    #[test]
    fn get_patterns_retorna_vazio_para_target_keys_vazias() {
        let patterns = repo()
            .get_patterns(Layout::create("ABNT2").unwrap(), &keys(&[]), 2)
            .unwrap();
        assert!(patterns.is_empty());
    }

    #[test]
    fn get_patterns_us_international_usa_apenas_o_corpus_de_palavras() {
        // Frases pt-BR não entram no layout US (quirk da referência).
        let patterns = repo()
            .get_patterns(
                Layout::create("US-INTERNATIONAL").unwrap(),
                &keys(&["the"]),
                3,
            )
            .unwrap();
        assert!(patterns.contains(&"the".to_string()));
        assert!(patterns.iter().all(|p| p.contains("the")));
        // Nenhuma frase pt-BR (o corpus de frases é ABNT2-only).
        assert!(patterns.iter().all(|p| !p.contains("disciplina")));
    }

    #[test]
    fn duplicatas_no_word_list_contam_na_frequencia() {
        // 'a' aparece 2× no word list ABNT2 + em frases → frequência alta;
        // 'todo' também é duplicado. O port conta cada ocorrência, como o
        // countNgrams da referência.
        assert!(repo().get_frequency("todo") > 0);
        assert!(repo().get_frequency("a") > 1);
    }
}
