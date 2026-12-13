//! Configurable provenance header and alias extraction policies for `packet_norm.rs`.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use leonardo_verify::bitemporal::hybrid_proj::{concept_aliases, extract_concept_ids};
use serde::{Deserialize, Serialize};

use crate::cir::SpecFrameDescriptor;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AliasExtractionPolicy {
    pub scrub_phrases: Vec<String>,
    pub excluded_concept_ids: Vec<String>,
    pub min_inflection_len: usize,
    pub min_silent_e_len: usize,
}

impl Default for AliasExtractionPolicy {
    fn default() -> Self {
        Self {
            scrub_phrases: vec!["interlock release".into(), "feeder dispatch".into()],
            excluded_concept_ids: vec!["bitemporal".into()],
            min_inflection_len: 4,
            min_silent_e_len: 5,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProvenanceHeaderPolicy {
    pub session_prefixes: Vec<String>,
    pub session_infixes: Vec<String>,
    pub neutral_meta_tokens: Vec<String>,
    pub max_head_len: usize,
}

impl Default for ProvenanceHeaderPolicy {
    fn default() -> Self {
        Self {
            session_prefixes: vec!["sess_".into()],
            session_infixes: vec!["_s".into()],
            neutral_meta_tokens: vec!["imagined".into(), "valid".into(), "tx".into()],
            max_head_len: 72,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PacketNormPolicy {
    pub alias: AliasExtractionPolicy,
    pub provenance: ProvenanceHeaderPolicy,
}

pub(super) fn collect_visible_aliases(
    texts: &[&str],
    desc: &SpecFrameDescriptor,
    policy: &AliasExtractionPolicy,
) -> Vec<(String, String)> {
    let mut cid_to_var: BTreeMap<&'static str, &str> = BTreeMap::new();
    for v in &desc.variables {
        for cid in extract_concept_ids(&v.name) {
            if !policy.excluded_concept_ids.iter().any(|ex| ex == cid) {
                cid_to_var.entry(cid).or_insert(v.name.as_str());
            }
        }
    }
    let mut found = BTreeSet::new();
    for raw in texts {
        let mut scrubbed = raw.to_ascii_lowercase();
        for phrase in &policy.scrub_phrases {
            scrubbed = scrubbed.replace(phrase.as_str(), " ");
        }
        let cids = extract_concept_ids(&scrubbed);
        let words: Vec<&str> = scrubbed
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|w| !w.is_empty())
            .collect();
        for cid in cids {
            let Some(&var_name) = cid_to_var.get(cid) else {
                continue;
            };
            for &alias in concept_aliases(cid) {
                if alias == var_name {
                    continue;
                }
                let matched = words.iter().any(|w| alias_token_matches(w, alias, policy))
                    || words
                        .windows(2)
                        .any(|win| format!("{}_{}", win[0], win[1]) == alias);
                if matched {
                    found.insert((alias.to_string(), var_name.to_string()));
                }
            }
        }
    }
    found.into_iter().collect()
}

fn alias_token_matches(tok: &str, alias: &str, policy: &AliasExtractionPolicy) -> bool {
    if tok == alias {
        return true;
    }
    if alias.len() < policy.min_inflection_len {
        return false;
    }
    if let Some(rem) = tok.strip_prefix(alias)
        && matches!(rem, "s" | "es" | "ed" | "d" | "ing" | "er" | "ers" | "ment")
    {
        return true;
    }
    if alias.len() >= policy.min_silent_e_len
        && let Some(stem) = alias.strip_suffix('e')
        && let Some(rem) = tok.strip_prefix(stem)
        && matches!(rem, "ed" | "ing" | "es" | "er")
    {
        return true;
    }
    false
}
