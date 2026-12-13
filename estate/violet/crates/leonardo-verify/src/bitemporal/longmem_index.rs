//! Question-agnostic date parser, English relative-time resolver, and TF-IDF turn indexer for LongMemEval.

use std::collections::{BTreeMap, BTreeSet};

pub use super::longmem_align::{
    MAX_SNIPPET_BYTES, NormItem, RawTurn, SnippetMode, SourceItem, align_session_ids,
    extract_snippet, raw_haystack_turn_bytes,
};
use super::types::{DEFAULT_ENCODER_HASH, EpistemicStatus, EventKind, MemoryEvent};
use crate::{VerifyError, VerifyResult};

#[derive(Clone, Debug)]
pub struct TurnCandidate {
    pub subject: String,
    pub session_id: String,
    pub valid_from: i64,
    pub tx_time: i64,
    pub role: String,
    pub snippet: String,
    pub score: f64,
}

pub fn parse_longmem_datetime(raw: &str) -> VerifyResult<i64> {
    let mut parts = raw.split_whitespace();
    let date_part = parts.next().ok_or_else(|| VerifyError::InvalidInput(format!("bad date: {raw}")))?;
    let _dow = parts.next();
    let time_part = parts.next().unwrap_or("00:00");
    let ymd: Vec<i64> = date_part.split('/').filter_map(|s| s.parse::<i64>().ok()).collect();
    let hm: Vec<i64> = time_part.split(':').filter_map(|s| s.parse::<i64>().ok()).collect();
    if ymd.len() != 3 || hm.len() != 2 {
        return Err(VerifyError::InvalidInput(format!("unparseable datetime: {raw}")));
    }
    Ok(days_from_civil(ymd[0], ymd[1], ymd[2]) * 1440 + hm[0] * 60 + hm[1])
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn content_tokens(text: &str) -> BTreeSet<String> {
    const STOP: &[&str] = &[
        "the", "and", "for", "that", "with", "from", "this", "was", "were", "are", "you", "your",
        "have", "has", "had", "did", "does", "can", "could", "would", "should", "what", "which",
        "when", "where", "how", "who", "been", "into", "than", "then", "also", "just", "some",
        "any", "not", "but", "out", "all", "its", "might", "there", "about", "they", "their",
    ];
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| !w.is_empty() && !STOP.contains(&w.as_str()) && (w.len() >= 3 || w.chars().any(|c| c.is_ascii_digit())))
        .collect()
}

pub fn extract_relative_shift_mins(lower_txt: &str, sess_days: i64) -> i64 {
    if lower_txt.contains("yesterday") {
        return -1440;
    }
    let words: Vec<&str> = lower_txt.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).collect();
    for win in words.windows(3) {
        if win[2] == "ago" && let Some(n) = parse_small_num(win[0]) {
            let unit_days = if win[1].starts_with("day") { 1 } else if win[1].starts_with("week") { 7 } else if win[1].starts_with("month") { 30 } else { 0 };
            if unit_days > 0 { return -n * unit_days * 1440; }
        }
    }
    for win in words.windows(2) {
        if win[0] == "last"
            && let Some(target_wd) = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].iter().position(|&d| d == win[1]) {
            let cur_wd = (sess_days + 3).rem_euclid(7);
            let mut delta = (cur_wd - (target_wd as i64)).rem_euclid(7);
            if delta == 0 { delta = 7; }
            return -delta * 1440;
        }
    }
    0
}

fn parse_small_num(tok: &str) -> Option<i64> {
    match tok {
        "one" | "a" | "an" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        other => other.parse::<i64>().ok(),
    }
}

pub fn rank_top_turns(item: &NormItem, src: &SourceItem, use_dates: bool, top_k: usize) -> VerifyResult<Vec<TurnCandidate>> {
    rank_top_turns_with_mode(item, src, use_dates, top_k, SnippetMode::PrefixClip)
}

pub fn rank_top_turns_with_mode(
    item: &NormItem,
    src: &SourceItem,
    use_dates: bool,
    top_k: usize,
    mode: SnippetMode,
) -> VerifyResult<Vec<TurnCandidate>> {
    let aligned_sids = align_session_ids(item, src)?;
    let q_toks = content_tokens(&item.question);
    let mut df: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_turns = 0usize;
    let mut parsed_turns = Vec::new();

    for (s_idx, (dt, sess)) in item.haystack_dates.iter().zip(&item.haystack_sessions).enumerate() {
        let sess_min = parse_longmem_datetime(dt)?;
        let sid = aligned_sids[s_idx].clone();
        for (t_idx, turn) in sess.iter().enumerate() {
            total_turns += 1;
            let t_toks = content_tokens(&turn.content);
            for qt in &q_toks {
                if t_toks.contains(qt) { *df.entry(qt.clone()).or_insert(0) += 1; }
            }
            parsed_turns.push((s_idx, t_idx, sid.clone(), sess_min, turn, t_toks));
        }
    }

    let n_docs = (total_turns + 1) as f64;
    let q_weights: BTreeMap<String, f64> = q_toks
        .iter()
        .map(|qt| (qt.clone(), (n_docs / ((*df.get(qt).unwrap_or(&0) + 1) as f64)).ln() + 1.0))
        .collect();
    let mut scored: Vec<TurnCandidate> = parsed_turns
        .into_iter()
        .filter_map(|(s_idx, t_idx, sid, sess_min, turn, t_toks)| {
            let score: f64 = q_weights.iter().filter(|(qt, _)| t_toks.contains(*qt)).map(|(_, &w)| w).sum();
            if score <= 0.0 { return None; }
            let tx = if use_dates { sess_min + (t_idx as i64) } else { (s_idx as i64) * 100 + (t_idx as i64) };
            let shift = if use_dates { extract_relative_shift_mins(&turn.content.to_lowercase(), sess_min / 1440) } else { 0 };
            let snippet = extract_snippet(&turn.content, &q_weights, mode, MAX_SNIPPET_BYTES);
            Some(TurnCandidate {
                subject: format!("t_{s_idx:02}_{t_idx:02}"), session_id: sid, valid_from: tx + shift,
                tx_time: tx, role: turn.role.clone(), snippet, score,
            })
        })
        .collect();
    scored.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.valid_from.cmp(&b.valid_from)));
    scored.truncate(top_k);
    scored.sort_by_key(|c| (c.valid_from, c.tx_time));
    Ok(scored)
}

pub fn build_turn_events(cands: &[TurnCandidate]) -> Vec<MemoryEvent> {
    let mut events = Vec::with_capacity(cands.len() * 2);
    for (idx, c) in cands.iter().enumerate() {
        let aid = format!("lm_a_{idx}");
        let eid = format!("lm_e_{idx}");
        events.push(MemoryEvent {
            event_id: eid.clone(), tx_time: c.tx_time,
            kind: EventKind::AssertFact {
                assertion_id: aid.clone(), relation: "mem_turn".into(), subject: c.subject.clone(),
                value: c.snippet.clone(), valid_from: c.valid_from, valid_to: None,
                status: EpistemicStatus::Observed, authority_key: c.role.clone(),
                evidence_ref: c.session_id.clone(), encoder_hash: DEFAULT_ENCODER_HASH.into(),
            },
        });
        events.push(MemoryEvent {
            event_id: format!("{eid}_g"), tx_time: c.tx_time,
            kind: EventKind::AddSupportGroup {
                version_id: format!("lm_vg_{idx}"), group_id: format!("lm_g_{idx}"), target_id: aid,
                rationale: "turn".into(), premises: Vec::new(), valid_from: c.valid_from, valid_to: None,
                status: EpistemicStatus::Observed, authority_key: c.role.clone(),
            },
        });
    }
    events
}

pub fn answer_span_present(haystack: &str, expected: &str) -> bool {
    let low = haystack.to_lowercase();
    let toks = content_tokens(expected);
    if toks.is_empty() { return false; }
    let hits = toks.iter().filter(|t| low.contains(t.as_str())).count();
    if toks.len() <= 5 { hits == toks.len() } else { hits * 2 >= toks.len() }
}
