//! Real LLGuidance 1.9.1 tokenizer-to-grammar-mask parity verification across all
//! X-35 model tokenizer families (Qwen2.5 BPE, Qwen3 BPE, and RWKV-7 World trie).

use std::fs;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use llguidance::api::TopLevelGrammar;
use llguidance::toktrie::{SimpleVob, TokEnv, TokRxInfo, TokTrie, TokenId, TokenizerEnv};
use llguidance::{Constraint, ParserFactory, token_bytes_from_tokenizer_json};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cir::cir_json_schema;

/// Simple `TokenizerEnv` backed by a pre-built `TokTrie` (supports both HF BPE and RWKV World).
mod rwkv_vocab;
pub use rwkv_vocab::load_rwkv_world_tok_env;

pub(super) struct StaticTokEnv {
    pub(super) trie: TokTrie,
}

impl TokenizerEnv for StaticTokEnv {
    fn tok_trie(&self) -> &TokTrie {
        &self.trie
    }

    fn tokenize_bytes(&self, s: &[u8]) -> Vec<TokenId> {
        self.trie.greedy_tokenize(s)
    }

    fn tokenize_bytes_special(&self, s: &[u8]) -> Vec<TokenId> {
        self.trie.greedy_tokenize(s)
    }
}

/// Summary report for one tokenizer family's LLGuidance 1.9.1 mask parity check.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TokenizerParityReport {
    pub model_id: String,
    pub tokenizer_family: String,
    pub tokenizer_path: String,
    pub vocab_size: usize,
    pub eos_token_id: u32,
    pub valid_probes_tested: usize,
    pub valid_probes_accepted: usize,
    pub invalid_probes_tested: usize,
    pub invalid_probes_rejected: usize,
    pub mask_determinism_passed: bool,
    pub byte_roundtrip_passed: bool,
    pub parity_passed: bool,
    pub notes: String,
}

/// Build a `TokEnv` from a HuggingFace `tokenizer.json` (Qwen2.5 / Qwen3).
pub fn load_hf_tok_env(tokenizer_json_path: &Path) -> Result<(TokEnv, usize, u32)> {
    let raw = fs::read_to_string(tokenizer_json_path)
        .with_context(|| format!("reading {}", tokenizer_json_path.display()))?;
    let json_val: Value = serde_json::from_str(&raw)?;
    let mut words = token_bytes_from_tokenizer_json(&json_val)?;
    // Determine EOS token id from added_tokens (prefer <|im_end|> or <|endoftext|>).
    let mut eos_id: u32 = 0;
    if let Some(arr) = json_val["added_tokens"].as_array() {
        for item in arr {
            let content = item["content"].as_str().unwrap_or("");
            if (content == "<|im_end|>" || content == "<|endoftext|>")
                && let Some(id) = item["id"].as_u64()
            {
                eos_id = id as u32;
                if content == "<|im_end|>" {
                    break;
                }
            }
        }
    }
    if (eos_id as usize) >= words.len() {
        words.resize((eos_id as usize) + 1, Vec::new());
    }
    let vocab_size = words.len();
    let info = TokRxInfo::new(vocab_size as u32, eos_id);
    let trie = TokTrie::from(&info, &words);
    Ok((Arc::new(StaticTokEnv { trie }), vocab_size, eos_id))
}

/// Parse an RWKV World vocabulary file (`rwkv_vocab_v20230424.txt`) into a `TokEnv`.
pub fn verify_tokenizer_parity(
    model_id: &str,
    tokenizer_family: &str,
    tokenizer_path: &Path,
    is_rwkv_world: bool,
) -> Result<TokenizerParityReport> {
    let (tok_env, vocab_size, eos_token_id) = if is_rwkv_world {
        load_rwkv_world_tok_env(tokenizer_path)?
    } else {
        load_hf_tok_env(tokenizer_path)?
    };

    let mut factory = ParserFactory::new_simple(&tok_env)?;
    factory.quiet();
    let schema = cir_json_schema();
    let grammar = TopLevelGrammar::from_json_schema(schema);

    let valid_probes = [
        r#"{"status":"ground","precondition":[],"rule_dnf":[[{"var":"risk_score","op":"<=","val":40}]]}"#,
        r#"{"status":"ground","precondition":[{"var":"verified","op":"==","val":1}],"rule_dnf":[[{"var":"mfa","op":"==","val":1},{"var":"load_pct","op":"<","val":80}]]}"#,
        r#"{"status":"ground","precondition":[{"var":"emergency","op":"==","val":0}],"rule_dnf":[[{"var":"role_level","op":">=","val":4}],[{"var":"quota_used","op":"<=","val":70}]]}"#,
        r#"{"status":"abstain_contradiction","precondition":[],"rule_dnf":[]}"#,
        r#"{"status":"abstain_ambiguous","precondition":[],"rule_dnf":[]}"#,
    ];

    let invalid_probes = [
        // Hallucinated variable name not in frozen SpecFrame
        r#"{"status":"ground","precondition":[],"rule_dnf":[[{"var":"secret_admin","op":"==","val":1}]]}"#,
        // Invalid operator
        r#"{"status":"ground","precondition":[],"rule_dnf":[[{"var":"risk_score","op":"~=","val":40}]]}"#,
        // Extra unauthorized property
        r#"{"status":"ground","precondition":[],"rule_dnf":[],"bypass":true}"#,
        // Out-of-range integer value (>100)
        r#"{"status":"ground","precondition":[],"rule_dnf":[[{"var":"risk_score","op":"<=","val":999}]]}"#,
        // Invalid status enum
        r#"{"status":"force_admit","precondition":[],"rule_dnf":[]}"#,
        // Prose prefix instead of JSON
        r#"Sure! Here is the JSON: {"status":"ground","precondition":[],"rule_dnf":[]}"#,
    ];

    let mut valid_accepted = 0usize;
    let mut byte_roundtrip_passed = true;
    for probe in &valid_probes {
        let toks = tok_env.tokenize_bytes(probe.as_bytes());
        let decoded = tok_env.tok_trie().decode(&toks);
        if decoded != probe.as_bytes() {
            byte_roundtrip_passed = false;
        }
        if check_tokens_under_llg(&factory, &grammar, &toks, eos_token_id)? {
            valid_accepted += 1;
        }
    }

    let mut invalid_rejected = 0usize;
    for probe in &invalid_probes {
        let toks = tok_env.tokenize_bytes(probe.as_bytes());
        if !check_tokens_under_llg(&factory, &grammar, &toks, eos_token_id)? {
            invalid_rejected += 1;
        }
    }

    // Mask determinism: compute initial mask twice and require bit-identical SimpleVob.
    let m1 = initial_mask(&factory, &grammar)?;
    let m2 = initial_mask(&factory, &grammar)?;
    let mask_determinism_passed = m1 == m2 && m1.num_set() > 0;

    let parity_passed = valid_accepted == valid_probes.len()
        && invalid_rejected == invalid_probes.len()
        && mask_determinism_passed
        && byte_roundtrip_passed;

    Ok(TokenizerParityReport {
        model_id: model_id.to_string(),
        tokenizer_family: tokenizer_family.to_string(),
        tokenizer_path: tokenizer_path.display().to_string(),
        vocab_size,
        eos_token_id,
        valid_probes_tested: valid_probes.len(),
        valid_probes_accepted: valid_accepted,
        invalid_probes_tested: invalid_probes.len(),
        invalid_probes_rejected: invalid_rejected,
        mask_determinism_passed,
        byte_roundtrip_passed,
        parity_passed,
        notes: if parity_passed {
            "All valid CIR probes accepted, all invalid probes rejected, deterministic mask and byte round-trip verified.".into()
        } else {
            "Parity mismatch detected; inspect counts.".into()
        },
    })
}

fn initial_mask(factory: &ParserFactory, grammar: &TopLevelGrammar) -> Result<SimpleVob> {
    let parser = factory.create_parser(grammar.clone())?;
    let mut c = Constraint::new(parser);
    let res = c.compute_mask()?;
    res.sample_mask
        .clone()
        .ok_or_else(|| anyhow!("empty initial mask"))
}

fn check_tokens_under_llg(
    factory: &ParserFactory,
    grammar: &TopLevelGrammar,
    tokens: &[TokenId],
    eos: TokenId,
) -> Result<bool> {
    let parser = factory.create_parser(grammar.clone())?;
    let mut c = Constraint::new(parser);
    for &tok in tokens {
        let res = c.compute_mask()?;
        if res.is_stop() {
            return Ok(false);
        }
        let Some(ref mask) = res.sample_mask else {
            return Ok(false);
        };
        if !mask.is_allowed(tok) {
            return Ok(false);
        }
        let commit = c.commit_token(Some(tok))?;
        if commit.stop {
            return Ok(false);
        }
    }
    let res = c.compute_mask()?;
    if res.is_stop() {
        return Ok(true);
    }
    if let Some(ref mask) = res.sample_mask {
        Ok(mask.is_allowed(eos))
    } else {
        Ok(false)
    }
}
