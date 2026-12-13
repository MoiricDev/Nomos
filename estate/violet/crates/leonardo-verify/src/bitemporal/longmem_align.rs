//! Verified 1-to-1 LongMemEval session alignment and bounded snippet windowing.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::longmem_index::parse_longmem_datetime;
use crate::{VerifyError, VerifyResult};

/// Maximum per-turn snippet byte cap enforced across both prefix and query-centered modes.
pub const MAX_SNIPPET_BYTES: usize = 260;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NormItem {
    pub question_id: String,
    pub question: String,
    pub haystack_dates: Vec<String>,
    pub haystack_sessions: Vec<Vec<RawTurn>>,
    #[serde(default)]
    pub haystack_session_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize)]
pub struct RawTurn {
    pub role: String,
    pub content: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SourceItem {
    pub question: String,
    pub question_type: String,
    pub question_date: String,
    pub answer: serde_json::Value,
    #[serde(default)]
    pub answer_session_ids: Vec<String>,
    #[serde(default)]
    pub haystack_session_ids: Vec<String>,
    #[serde(default)]
    pub haystack_dates: Vec<String>,
    #[serde(default)]
    pub haystack_sessions: Vec<Vec<RawTurn>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SnippetMode {
    PrefixClip,
    QueryCenteredWindow,
}

fn session_turns_digest(turns: &[RawTurn]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update((turns.len() as u64).to_le_bytes());
    for turn in turns {
        hasher.update((turn.role.len() as u64).to_le_bytes());
        hasher.update(turn.role.as_bytes());
        hasher.update((turn.content.len() as u64).to_le_bytes());
        hasher.update(turn.content.as_bytes());
    }
    hasher.finalize().into()
}

/// Align normalized sessions to canonical source session IDs via carried IDs or verified 1-to-1 join.
pub fn align_session_ids(item: &NormItem, src: &SourceItem) -> VerifyResult<Vec<String>> {
    if item.haystack_dates.len() != item.haystack_sessions.len() {
        return Err(VerifyError::InvalidInput(format!(
            "norm session/date length mismatch: {} vs {}",
            item.haystack_dates.len(),
            item.haystack_sessions.len()
        )));
    }
    if !item.haystack_session_ids.is_empty() {
        return verify_carried_session_ids(item, src);
    }
    if src.haystack_sessions.is_empty()
        || src.haystack_session_ids.len() != src.haystack_sessions.len()
        || src.haystack_dates.len() != src.haystack_sessions.len()
    {
        return Err(VerifyError::InvalidInput(
            "legacy alignment requires matching source session IDs, dates, and sessions".into(),
        ));
    }

    let mut seen_src_ids = BTreeSet::new();
    let mut by_key: BTreeMap<(i64, [u8; 32]), Vec<usize>> = BTreeMap::new();
    for idx in 0..src.haystack_sessions.len() {
        let sid = &src.haystack_session_ids[idx];
        if sid.is_empty() || !seen_src_ids.insert(sid.as_str()) {
            return Err(VerifyError::InvalidInput(format!("invalid or duplicate source session_id: {sid:?}")));
        }
        let ts = parse_longmem_datetime(&src.haystack_dates[idx])?;
        let digest = session_turns_digest(&src.haystack_sessions[idx]);
        by_key.entry((ts, digest)).or_default().push(idx);
    }

    let mut used_src = BTreeSet::new();
    let mut aligned = Vec::with_capacity(item.haystack_sessions.len());
    for (n_idx, (dt, sess)) in item.haystack_dates.iter().zip(&item.haystack_sessions).enumerate() {
        let ts = parse_longmem_datetime(dt)?;
        let digest = session_turns_digest(sess);
        let matches: Vec<usize> = by_key
            .get(&(ts, digest))
            .into_iter()
            .flatten()
            .copied()
            .filter(|&s_idx| src.haystack_sessions[s_idx] == *sess)
            .collect();
        match matches.as_slice() {
            [] => return Err(VerifyError::InvalidInput(format!("unmatched normalized session {n_idx} at {dt}"))),
            [only] => {
                if !used_src.insert(*only) {
                    return Err(VerifyError::InvalidInput(format!(
                        "ambiguous duplicate normalized session {n_idx} matching {}",
                        src.haystack_session_ids[*only]
                    )));
                }
                aligned.push(src.haystack_session_ids[*only].clone());
            }
            many => {
                return Err(VerifyError::InvalidInput(format!(
                    "ambiguous 1-to-1 join for normalized session {n_idx} at {dt}: {} identical source sessions",
                    many.len()
                )));
            }
        }
    }
    Ok(aligned)
}

fn verify_carried_session_ids(item: &NormItem, src: &SourceItem) -> VerifyResult<Vec<String>> {
    if item.haystack_session_ids.len() != item.haystack_sessions.len() {
        return Err(VerifyError::InvalidInput(format!(
            "carried haystack_session_ids length {} != sessions length {}",
            item.haystack_session_ids.len(),
            item.haystack_sessions.len()
        )));
    }
    let mut seen = BTreeSet::new();
    for sid in &item.haystack_session_ids {
        if sid.is_empty() || !seen.insert(sid.as_str()) {
            return Err(VerifyError::InvalidInput(format!("invalid or duplicate carried session_id: {sid:?}")));
        }
    }
    if !src.haystack_session_ids.is_empty() && !src.haystack_sessions.is_empty() {
        if src.haystack_session_ids.len() != src.haystack_sessions.len()
            || src.haystack_dates.len() != src.haystack_sessions.len()
        {
            return Err(VerifyError::InvalidInput("inconsistent source haystack arrays".into()));
        }
        let mut src_by_id: BTreeMap<&str, (i64, &[RawTurn])> = BTreeMap::new();
        for idx in 0..src.haystack_sessions.len() {
            let sid = src.haystack_session_ids[idx].as_str();
            let ts = parse_longmem_datetime(&src.haystack_dates[idx])?;
            if src_by_id.insert(sid, (ts, &src.haystack_sessions[idx])).is_some() {
                return Err(VerifyError::InvalidInput(format!("duplicate source session_id: {sid}")));
            }
        }
        for ((sid, dt), sess) in item
            .haystack_session_ids
            .iter()
            .zip(&item.haystack_dates)
            .zip(&item.haystack_sessions)
        {
            let ts = parse_longmem_datetime(dt)?;
            let Some(&(src_ts, src_turns)) = src_by_id.get(sid.as_str()) else {
                return Err(VerifyError::InvalidInput(format!("carried session_id not in source: {sid}")));
            };
            if src_ts != ts || src_turns != sess.as_slice() {
                return Err(VerifyError::InvalidInput(format!(
                    "carried session_id {sid} does not match source timestamp/turns"
                )));
            }
        }
    }
    Ok(item.haystack_session_ids.clone())
}

/// Extract a bounded `<= max_bytes` snippet via prefix clip or IDF-weighted query-centered windowing.
pub fn extract_snippet(raw_text: &str, q_weights: &BTreeMap<String, f64>, mode: SnippetMode, max_bytes: usize) -> String {
    let norm: String = raw_text.split_whitespace().collect::<Vec<_>>().join(" ");
    if norm.len() <= max_bytes {
        return norm;
    }
    if mode == SnippetMode::PrefixClip || q_weights.is_empty() {
        return norm[..norm.floor_char_boundary(max_bytes)].to_string();
    }
    let spans = collect_query_spans(&norm, q_weights);
    if spans.is_empty() {
        return norm[..norm.floor_char_boundary(max_bytes)].to_string();
    }
    let mut starts = Vec::with_capacity(spans.len() + 1);
    starts.push(0usize);
    for &(s, _, _, _) in &spans {
        let raw_ws = s.saturating_sub(max_bytes / 3).min(norm.len().saturating_sub(max_bytes));
        starts.push(norm.ceil_char_boundary(raw_ws));
    }
    let mut best = (0u64, 0u64, usize::MAX);
    let mut best_ws = 0usize;
    for ws in starts {
        let we = norm.floor_char_boundary((ws + max_bytes).min(norm.len()));
        let mut seen: BTreeMap<&str, f64> = BTreeMap::new();
        let mut total = 0.0;
        for &(s, e, tok, wt) in &spans {
            if s >= ws && e <= we {
                total += wt;
                seen.entry(tok).or_insert(wt);
            }
        }
        let dist = seen.values().sum::<f64>();
        let key = ((dist * 1_000_000.0) as u64, (total * 1_000_000.0) as u64, usize::MAX - ws);
        if key > best {
            best = key;
            best_ws = ws;
        }
    }
    let snapped_ws = if best_ws > 0 {
        norm[best_ws..].find(' ').filter(|&off| off < 16).map_or(best_ws, |off| best_ws + off + 1)
    } else {
        0
    };
    let end = norm.floor_char_boundary((snapped_ws + max_bytes).min(norm.len()));
    norm[snapped_ws..end].to_string()
}

fn collect_query_spans<'a>(norm: &str, q_weights: &'a BTreeMap<String, f64>) -> Vec<(usize, usize, &'a str, f64)> {
    let mut spans = Vec::new();
    let mut tok_start: Option<usize> = None;
    for (idx, ch) in norm.char_indices() {
        if ch.is_alphanumeric() {
            if tok_start.is_none() { tok_start = Some(idx); }
        } else if let Some(s) = tok_start.take() {
            let lower = norm[s..idx].to_lowercase();
            if let Some((k, &wt)) = q_weights.get_key_value(&lower) {
                spans.push((s, idx, k.as_str(), wt));
            }
        }
    }
    if let Some(s) = tok_start {
        let lower = norm[s..].to_lowercase();
        if let Some((k, &wt)) = q_weights.get_key_value(&lower) {
            spans.push((s, norm.len(), k.as_str(), wt));
        }
    }
    spans
}

pub fn raw_haystack_turn_bytes(item: &NormItem) -> (usize, usize) {
    let mut turns = 0usize;
    let mut bytes = 0usize;
    for sess in &item.haystack_sessions {
        for turn in sess {
            turns += 1;
            bytes += turn.content.len();
        }
    }
    (turns, bytes)
}
