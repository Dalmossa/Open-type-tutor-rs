//! Hasher de token — port de `Sha256TokenHasher.ts` da referência.
//!
//! SHA-256 **determinístico** (sem sal): o repositório busca tokens por
//! `find_by_token_hash`, então o mesmo token precisa sempre gerar o mesmo
//! digest. O digest é de tamanho fixo (64 chars hex minúsculas), o que também
//! evita armazenar token de comprimento variável no banco.
//!
//! O golden vector do teste da referência (`hash("token-de-referencia")`)
//! trava o algoritmo: trocar sha256 por bcrypt (salgado) quebraria a busca.

use application::ports::TokenHasher;
use sha2::{Digest, Sha256};

pub struct Sha256TokenHasher;

impl TokenHasher for Sha256TokenHasher {
    fn hash(&self, token: &str) -> String {
        let digest = Sha256::digest(token.as_bytes());
        // Hex minúsculas, largura fixa de 2 por byte (paridade do
        // `digest("hex")` do node:crypto).
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rn16_hash_nao_devolve_token_em_claro() {
        let hasher = Sha256TokenHasher;
        let token = "9f8b1c22-0a3e-4a1b-9c7d-2e6f5a4b3c2d";
        assert_ne!(hasher.hash(token), token);
    }

    #[test]
    fn rn16_hash_e_deterministico() {
        let hasher = Sha256TokenHasher;
        let token = "9f8b1c22-0a3e-4a1b-9c7d-2e6f5a4b3c2d";
        assert_eq!(hasher.hash(token), hasher.hash(token));
    }

    #[test]
    fn rn16_tokens_diferentes_geram_hashes_diferentes() {
        let hasher = Sha256TokenHasher;
        assert_ne!(hasher.hash("token-a"), hasher.hash("token-b"));
    }

    #[test]
    fn rn16_produz_64_caracteres_hex_minusculas() {
        let hasher = Sha256TokenHasher;
        let hash = hasher.hash("9f8b1c22-0a3e-4a1b-9c7d-2e6f5a4b3c2d");
        assert_eq!(hash.len(), 64);
        assert!(
            hash.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
    }

    #[test]
    fn rn16_bate_com_o_sha256_do_node_da_referencia() {
        // Golden vector do `Sha256TokenHasher.test.ts` da referência — trava o
        // algoritmo (sha256 sem sal, hex minúsculas). Trocar por bcrypt
        // (salgado) quebraria a busca por token no repositório.
        let hasher = Sha256TokenHasher;
        let esperado = "ee168b0283e303b0a8ab6a4aeb96b821366e7eb10de33ead3f0d3cb0f5667cdf";
        assert_eq!(hasher.hash("token-de-referencia"), esperado);
    }

    #[test]
    fn rn16_token_vazio_nao_estoura() {
        let hasher = Sha256TokenHasher;
        // Vetor público do sha256("") — o hash é do vazio, não um erro.
        assert_eq!(
            hasher.hash(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn rn16_hash_nao_contem_token_como_substring() {
        // Regressão de "o token vaza em claro dentro do próprio hash".
        let hasher = Sha256TokenHasher;
        let token = "segredo-de-alta-entropia";
        assert!(!hasher.hash(token).contains(token));
    }
}
