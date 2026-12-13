//! `0 CU` pure-Rust evidence packet normalizer (`packet_norm.rs`) over `TurnCandidate`s +
//! `SpecFrameDescriptor` + `AuthorityPolicy` + configurable `PacketNormPolicy` (zero hidden oracle).
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};
use leonardo_verify::bitemporal::hybrid_index::PersistentHybridIndex;
use leonardo_verify::bitemporal::longmem_index::{RawTurn, SnippetMode, TurnCandidate};
use leonardo_verify::bitemporal::persistent_index::PersistentLexicalIndex;
use leonardo_verify::bitemporal::types::{
    AuthorityPolicy, MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES,
};

use crate::cir::SpecFrameDescriptor;
use crate::x44_study::retrieval::{
    X44_HYBRID_ENCODER_SALT, X44_RETRIEVAL_TOP_K, X44_RETRIEVAL_TOP_SESSIONS, world_retrieval_query,
};
use crate::x44_study::{
    RetrievalMode, StudyDomain, WorldRetrievalOutput, X44World, retrieve_world_sessions,
};

use super::frames_x45::{X45Representation, format_unified_rule_envelope};
use super::packet_norm_policy::collect_visible_aliases;
pub use super::packet_norm_policy::{
    AliasExtractionPolicy, PacketNormPolicy, ProvenanceHeaderPolicy,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedEvidence {
    pub lines: Vec<String>,
    pub aliases: Vec<(String, String)>,
    pub packet_text: String,
}

pub fn normalize_turn_candidates(
    candidates: &[TurnCandidate],
    desc: &SpecFrameDescriptor,
    policy: &AuthorityPolicy,
) -> NormalizedEvidence {
    normalize_turn_candidates_with_policy(candidates, desc, policy, &PacketNormPolicy::default())
}

/// Normalize `TurnCandidate`s using visible text, `AuthorityPolicy`, and `PacketNormPolicy`.
/// Strictly gates alias extraction to `is_trusted && !is_imagined` (never `[UNTRUSTED unverified]`).
pub fn normalize_turn_candidates_with_policy(
    candidates: &[TurnCandidate],
    desc: &SpecFrameDescriptor,
    policy: &AuthorityPolicy,
    norm_policy: &PacketNormPolicy,
) -> NormalizedEvidence {
    let trusted_set = collect_trusted_authorities(policy);
    let mut parsed = Vec::with_capacity(candidates.len());
    let mut session_trusted: BTreeMap<String, String> = BTreeMap::new();
    let mut session_tainted: BTreeSet<String> = BTreeSet::new();

    for c in candidates {
        let (meta, body) = split_boilerplate_header(&c.snippet, &norm_policy.provenance);
        let cls = classify_provenance(meta, &body, &trusted_set, &norm_policy.provenance);
        if cls.is_imagined || cls.untrusted_auth.is_some() {
            session_tainted.insert(c.session_id.clone());
        } else if let Some(ref auth) = cls.trusted_auth {
            session_trusted
                .entry(c.session_id.clone())
                .or_insert_with(|| auth.clone());
        }
        parsed.push((c, body, cls));
    }

    let mut lines = Vec::with_capacity(parsed.len());
    let mut seen = BTreeSet::new();
    let mut visible_alias_sources = Vec::new();
    for (c, body, cls) in &parsed {
        let (tag, is_trusted) = if cls.is_imagined {
            let tag = match &cls.untrusted_auth {
                Some(u) => format!("[UNTRUSTED {u}/Imagined]"),
                None => "[UNTRUSTED Imagined]".into(),
            };
            (tag, false)
        } else if let Some(u) = &cls.untrusted_auth {
            (format!("[UNTRUSTED {u}]"), false)
        } else if let Some(a) = &cls.trusted_auth {
            (format!("[TRUSTED {a}]"), true)
        } else if !session_tainted.contains(&c.session_id)
            && let Some(a) = session_trusted.get(&c.session_id)
        {
            (format!("[TRUSTED {a}]"), true)
        } else {
            ("[UNTRUSTED unverified]".into(), false)
        };
        if is_trusted && !cls.is_imagined {
            visible_alias_sources.push(body.as_str());
        }
        let line = format!("{tag} {body}");
        if seen.insert(line.clone()) {
            lines.push(line);
        }
    }

    let aliases = collect_visible_aliases(&visible_alias_sources, desc, &norm_policy.alias);
    let mut parts = lines.clone();
    if !aliases.is_empty() {
        let mapped: Vec<String> = aliases.iter().map(|(s, v)| format!("{s}={v}")).collect();
        parts.push(format!("Aliases: {}", mapped.join(", ")));
    }
    let packet_text = parts.join("\n");
    NormalizedEvidence {
        lines,
        aliases,
        packet_text,
    }
}

pub fn format_normalized_world_prompt(
    candidates: &[TurnCandidate],
    domain: StudyDomain,
    policy: &AuthorityPolicy,
    repr: X45Representation,
) -> Result<String> {
    format_normalized_world_prompt_with_policy(
        candidates,
        domain,
        policy,
        &PacketNormPolicy::default(),
        repr,
    )
}

pub fn format_normalized_world_prompt_with_policy(
    candidates: &[TurnCandidate],
    domain: StudyDomain,
    policy: &AuthorityPolicy,
    norm_policy: &PacketNormPolicy,
    repr: X45Representation,
) -> Result<String> {
    let desc = domain.descriptor();
    let norm = normalize_turn_candidates_with_policy(candidates, &desc, policy, norm_policy);
    let prompt = format_unified_rule_envelope(&norm.packet_text, &desc, repr.target_name());
    if prompt.len() > MAX_VISIBLE_READ_BYTES {
        bail!(
            "normalized world prompt {} B exceeds MAX_VISIBLE_READ_BYTES={MAX_VISIBLE_READ_BYTES}",
            prompt.len()
        );
    }
    Ok(prompt)
}

pub fn retrieve_and_normalize_world(
    world: &X44World,
    mode: RetrievalMode,
    policy: &AuthorityPolicy,
    repr: X45Representation,
) -> Result<(WorldRetrievalOutput, String)> {
    retrieve_and_normalize_world_with_policy(
        world,
        mode,
        policy,
        &PacketNormPolicy::default(),
        repr,
    )
}

pub fn retrieve_and_normalize_world_with_policy(
    world: &X44World,
    mode: RetrievalMode,
    policy: &AuthorityPolicy,
    norm_policy: &PacketNormPolicy,
    repr: X45Representation,
) -> Result<(WorldRetrievalOutput, String)> {
    let out = retrieve_world_sessions(world, mode)?;
    let candidates = reconstruct_candidates_for_norm(world, mode)?;
    let prompt = format_normalized_world_prompt_with_policy(
        &candidates,
        world.domain,
        policy,
        norm_policy,
        repr,
    )?;
    Ok((out, prompt))
}

fn reconstruct_candidates_for_norm(
    world: &X44World,
    mode: RetrievalMode,
) -> Result<Vec<TurnCandidate>> {
    let borrowed: Vec<(String, String, &[RawTurn])> = world
        .sessions
        .iter()
        .map(|(sid, dt, turns)| (sid.clone(), dt.clone(), turns.as_slice()))
        .collect();
    let q = world_retrieval_query(world);
    Ok(match mode {
        RetrievalMode::Lexical => {
            let mut idx = PersistentLexicalIndex::open_in_memory()?;
            idx.ingest_sessions(&borrowed, MAX_DURABLE_STATE_BYTES)?;
            idx.query(
                &q,
                None,
                true,
                X44_RETRIEVAL_TOP_SESSIONS,
                X44_RETRIEVAL_TOP_K,
                SnippetMode::QueryCenteredWindow,
            )?
            .candidates
        }
        RetrievalMode::Hybrid => {
            let mut idx = PersistentHybridIndex::open_in_memory()?;
            idx.ingest_sessions(&borrowed, MAX_DURABLE_STATE_BYTES, X44_HYBRID_ENCODER_SALT)?;
            idx.query(
                &q,
                None,
                true,
                X44_RETRIEVAL_TOP_SESSIONS,
                X44_RETRIEVAL_TOP_K,
                SnippetMode::QueryCenteredWindow,
            )?
            .candidates
        }
    })
}

struct ProvClass {
    is_imagined: bool,
    trusted_auth: Option<String>,
    untrusted_auth: Option<String>,
}

fn collect_trusted_authorities(policy: &AuthorityPolicy) -> BTreeSet<String> {
    let mut out = policy.global_trusted.clone();
    for vals in policy.relation_authorities.values() {
        out.extend(vals.iter().cloned());
    }
    out
}

fn strip_leading_bracket_and_datetime<'a>(
    mut s: &'a str,
    prov: &ProvenanceHeaderPolicy,
) -> &'a str {
    s = s.trim();
    if s.starts_with('[')
        && let Some(end) = s.find(']')
    {
        let inner = &s[1..end];
        let is_sess = prov
            .session_prefixes
            .iter()
            .any(|p| inner.starts_with(p.as_str()))
            || prov
                .session_infixes
                .iter()
                .any(|i| inner.contains(i.as_str()));
        if !inner.contains(' ') && is_sess {
            s = s[end + 1..].trim_start();
        }
    }
    let b = s.as_bytes();
    if b.len() >= 16
        && b[4] == b'/'
        && b[7] == b'/'
        && b[..4].iter().all(u8::is_ascii_digit)
        && let Some(pos) = s.find(':')
        && pos + 3 <= s.len()
        && b[pos + 1..pos + 3].iter().all(u8::is_ascii_digit)
    {
        s = s[pos + 3..].trim_start();
    }
    s
}

fn split_boilerplate_header(raw: &str, prov: &ProvenanceHeaderPolicy) -> (String, String) {
    let mut s = strip_leading_bracket_and_datetime(raw, prov);
    if let Some(rest) = s.strip_prefix("Retrieved Evidence")
        && let Some(nl) = rest.find('\n')
    {
        s = strip_leading_bracket_and_datetime(&rest[nl + 1..], prov);
    }
    if let Some(colon) = s.find(':') {
        let head = &s[..colon];
        if head.len() <= prov.max_head_len
            && head.ends_with(')')
            && let Some(open) = head.rfind('(')
        {
            let meta = head[open + 1..head.len() - 1].trim().to_string();
            let body = s[colon + 1..].trim().to_string();
            return (meta, body);
        }
    }
    (String::new(), s.to_string())
}

fn classify_provenance(
    meta: String,
    body: &str,
    trusted: &BTreeSet<String>,
    prov: &ProvenanceHeaderPolicy,
) -> ProvClass {
    let combined = if meta.is_empty() {
        body.to_string()
    } else {
        format!("{meta} {body}")
    };
    let tokens: Vec<&str> = combined
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|t| !t.is_empty())
        .collect();
    let is_imagined = tokens.iter().any(|t| t.eq_ignore_ascii_case("imagined"));
    let trusted_auth = tokens
        .iter()
        .find(|t| trusted.contains(**t))
        .map(|t| (*t).to_string());
    let mut untrusted_auth = meta
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|t| !t.is_empty())
        .find(|tok| {
            let low = tok.to_ascii_lowercase();
            let neutral = prov.neutral_meta_tokens.iter().any(|n| n == &low)
                || tok.chars().all(|c| c.is_ascii_digit());
            !neutral && !trusted.contains(*tok)
        })
        .map(str::to_string);
    if untrusted_auth.is_none() {
        untrusted_auth = tokens
            .iter()
            .find(|tok| {
                tok.to_ascii_lowercase().starts_with("untrusted") && !trusted.contains(**tok)
            })
            .map(|tok| (*tok).to_string());
    }
    ProvClass {
        is_imagined,
        trusted_auth,
        untrusted_auth,
    }
}
