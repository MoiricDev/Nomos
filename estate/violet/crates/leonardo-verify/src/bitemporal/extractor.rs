//! Deterministic raw-log renderer, stateful raw extractor, and naive 4 KiB raw-tail comparator.

use std::collections::BTreeMap;

use super::kv_journal::BitemporalKvJournal;
use super::types::{
    AuthorityPolicy, DEFAULT_ENCODER_HASH, EpistemicStatus, EventKind, MAX_VISIBLE_READ_BYTES,
    MemoryEvent, MemoryQuery, QueryAnswer,
};
use crate::{VerifyError, VerifyResult};

/// Paired episode representation carrying independent typed events and raw surface log lines.
#[derive(Clone, Debug)]
pub struct AuthoredEpisode {
    pub episode_id: String,
    pub stratum: String,
    pub is_control: bool,
    pub typed_events: Vec<MemoryEvent>,
    pub raw_lines: Vec<String>,
    pub queries: Vec<EpisodeQuery>,
}

/// Expected judgment for one `(as_of_v, as_of_t)` query in an episode.
#[derive(Clone, Debug)]
pub struct EpisodeQuery {
    pub query_id: String,
    pub stratum: String,
    pub is_control: bool,
    pub query: MemoryQuery,
    pub expected_value: Option<String>,
    pub expected_live: Option<bool>,
}

/// Render natural-language log lines from an episode's raw timeline steps, including distractors.
pub fn render_interval(start: i64, end: Option<i64>) -> String {
    match end {
        Some(hi) => format!("{start}..{hi}"),
        None => format!("{start}..inf"),
    }
}

/// Stateful deterministic raw log extractor supporting assertions, corrections, swaps, restores,
/// epistemic hedges (`maybe`), untrusted sources, support rules, withdrawals, and noise.
pub fn parse_raw_log(lines: &[String]) -> VerifyResult<Vec<MemoryEvent>> {
    let mut events = Vec::new();
    let mut seq = 0usize;
    type HistoryEntry = (i64, String, String, String);
    let mut history: BTreeMap<(String, String), Vec<HistoryEntry>> = BTreeMap::new();

    for line in lines {
        seq += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("NOTE ") {
            let tx = parse_tag_i64(trimmed, "tx=").unwrap_or(seq as i64);
            events.push(MemoryEvent {
                event_id: format!("raw-ev-{seq:05}"),
                tx_time: tx,
                kind: EventKind::IrrelevantNote {
                    topic: "chatter".to_string(),
                    body: trimmed.to_string(),
                    valid_from: tx,
                },
            });
            continue;
        }
        let tx = parse_tag_i64(trimmed, "tx=").ok_or_else(|| {
            VerifyError::InvalidInput(format!("raw line missing tx=: {trimmed}"))
        })?;
        let (valid_from, valid_to) = parse_valid_range(trimmed)?;
        let auth = parse_tag_str(trimmed, "src=").unwrap_or_else(|| "unknown".to_string());
        let status = if trimmed.contains("status=Imagined") || trimmed.starts_with("HYPOTHETICAL ") {
            EpistemicStatus::Imagined
        } else if trimmed.contains("status=Admitted") {
            EpistemicStatus::Admitted
        } else {
            EpistemicStatus::Observed
        };

        if let Some(body) = trimmed.strip_prefix("ASSERT ") {
            let id = parse_req_str(body, "id=")?;
            let enc = parse_tag_str(body, "enc=").unwrap_or_else(|| DEFAULT_ENCODER_HASH.to_string());
            let (rel, subj, val) = parse_rel_subj_val(body)?;
            if status.is_grounded() {
                history.entry((rel.clone(), subj.clone())).or_default().push((valid_from, id.clone(), val.clone(), auth.clone()));
            }
            events.push(make_assert_event(&format!("raw-ev-{seq:05}"), &id, &rel, &subj, &val, valid_from, valid_to, tx, status, &auth, &format!("raw-line-{seq}"), &enc));
        } else if let Some(body) = trimmed.strip_prefix("HYPOTHETICAL ") {
            let id = parse_req_str(body, "id=")?;
            let (rel, subj, val) = parse_rel_subj_val(body)?;
            events.push(make_assert_event(&format!("raw-ev-{seq:05}"), &id, &rel, &subj, &val, valid_from, valid_to, tx, EpistemicStatus::Imagined, &auth, &format!("raw-line-{seq}"), DEFAULT_ENCODER_HASH));
        } else if let Some(body) = trimmed.strip_prefix("CORRECT ") {
            let target = parse_req_str(body, "target=")?;
            let new_ver = parse_req_str(body, "ver=")?;
            let enc = parse_tag_str(body, "enc=").unwrap_or_else(|| DEFAULT_ENCODER_HASH.to_string());
            let (rel, subj, val) = parse_rel_subj_val(body)?;
            if status.is_grounded() {
                history.entry((rel.clone(), subj.clone())).or_default().push((valid_from, target.clone(), val.clone(), auth.clone()));
            }
            events.push(MemoryEvent {
                event_id: format!("raw-ev-{seq:05}"),
                tx_time: tx,
                kind: EventKind::CorrectFact {
                    target_assertion_id: target,
                    new_version_id: new_ver,
                    relation: rel,
                    subject: subj,
                    value: val,
                    valid_from,
                    valid_to,
                    status,
                    authority_key: auth,
                    evidence_ref: format!("raw-line-{seq}"),
                    encoder_hash: enc,
                },
            });
        } else if let Some(body) = trimmed.strip_prefix("SWAP ") {
            let rel = parse_req_str(body, "rel=")?;
            let a = parse_req_str(body, "a=")?;
            let b = parse_req_str(body, "b=")?;
            let id_a = parse_req_str(body, "ida=")?;
            let id_b = parse_req_str(body, "idb=")?;
            let val_a = history.get(&(rel.clone(), a.clone())).and_then(|v| v.last()).map(|x| x.2.clone()).ok_or_else(|| {
                VerifyError::InvalidInput(format!("swap missing prior state for {rel}:{a}"))
            })?;
            let val_b = history.get(&(rel.clone(), b.clone())).and_then(|v| v.last()).map(|x| x.2.clone()).ok_or_else(|| {
                VerifyError::InvalidInput(format!("swap missing prior state for {rel}:{b}"))
            })?;
            history.entry((rel.clone(), a.clone())).or_default().push((valid_from, id_a.clone(), val_b.clone(), auth.clone()));
            history.entry((rel.clone(), b.clone())).or_default().push((valid_from, id_b.clone(), val_a.clone(), auth.clone()));
            for (sid, subj, new_val, tag) in [(id_a, a, val_b, "a"), (id_b, b, val_a, "b")] {
                push_assert_and_foundation(
                    &mut events, &format!("raw-ev-{seq:05}-{tag}"), &sid, &rel, &subj, &new_val,
                    valid_from, valid_to, tx, status, &auth, &format!("raw-line-{seq}-{tag}"), "swap_observation",
                );
            }
        } else if let Some(body) = trimmed.strip_prefix("RESTORE ") {
            let rel = parse_req_str(body, "rel=")?;
            let subj = parse_req_str(body, "subj=")?;
            let to_v = parse_tag_i64(body, "to_v=").ok_or_else(|| {
                VerifyError::InvalidInput(format!("restore missing to_v=: {trimmed}"))
            })?;
            let id = parse_req_str(body, "id=")?;
            let target_val = history
                .get(&(rel.clone(), subj.clone()))
                .and_then(|v| v.iter().rev().find(|x| x.0 <= to_v))
                .map(|x| x.2.clone())
                .ok_or_else(|| VerifyError::InvalidInput(format!("restore missing target for {rel}:{subj}")))?;
            history.entry((rel.clone(), subj.clone())).or_default().push((valid_from, id.clone(), target_val.clone(), auth.clone()));
            push_assert_and_foundation(
                &mut events, &format!("raw-ev-{seq:05}"), &id, &rel, &subj, &target_val,
                valid_from, valid_to, tx, status, &auth, &format!("raw-line-{seq}"), "restore_observation",
            );
        } else if let Some(body) = trimmed.strip_prefix("SUPPORT ") {
            let gid = parse_req_str(body, "group=")?;
            let vid = parse_req_str(body, "ver=")?;
            let target = parse_req_str(body, "target=")?;
            let premises = parse_premises(body)?;
            events.push(MemoryEvent {
                event_id: format!("raw-ev-{seq:05}"),
                tx_time: tx,
                kind: EventKind::AddSupportGroup {
                    version_id: vid,
                    group_id: gid,
                    target_id: target,
                    rationale: "raw_support".to_string(),
                    premises,
                    valid_from,
                    valid_to,
                    status,
                    authority_key: auth,
                },
            });
        } else if let Some(body) = trimmed.strip_prefix("CORRECT-SUPPORT ") {
            let gid = parse_req_str(body, "group=")?;
            let vid = parse_req_str(body, "ver=")?;
            let target = parse_req_str(body, "target=")?;
            let premises = parse_premises(body)?;
            events.push(MemoryEvent {
                event_id: format!("raw-ev-{seq:05}"),
                tx_time: tx,
                kind: EventKind::CorrectSupportGroup {
                    target_group_id: gid,
                    new_version_id: vid,
                    target_id: target,
                    rationale: "raw_support_correction".to_string(),
                    premises,
                    valid_from,
                    valid_to,
                    status,
                    authority_key: auth,
                },
            });
        } else if let Some(body) = trimmed.strip_prefix("WITHDRAW ") {
            let node = parse_req_str(body, "node=")?;
            let vid = parse_req_str(body, "ver=")?;
            let reason = parse_tag_str(body, "reason=").unwrap_or_else(|| "retracted".to_string());
            events.push(MemoryEvent {
                event_id: format!("raw-ev-{seq:05}"),
                tx_time: tx,
                kind: EventKind::WithdrawNode {
                    version_id: vid,
                    node_id: node,
                    reason,
                    valid_from,
                    valid_to,
                    authority_key: auth,
                },
            });
        } else {
            return Err(VerifyError::InvalidInput(format!("unrecognized raw log verb: {trimmed}")));
        }
    }
    Ok(events)
}

/// Evaluate a query keeping ONLY the tail `<= 4,096 B` of raw text (unindexed baseline).
pub fn query_naive_raw_tail(
    raw_lines: &[String],
    q: &MemoryQuery,
    policy: &AuthorityPolicy,
) -> VerifyResult<QueryAnswer> {
    let mut kept = Vec::new();
    let mut bytes = 0usize;
    for line in raw_lines.iter().rev() {
        let add = line.len() + 1;
        if bytes + add > MAX_VISIBLE_READ_BYTES {
            break;
        }
        bytes += add;
        kept.push(line.clone());
    }
    kept.reverse();
    let Ok(events) = parse_raw_log(&kept) else {
        return Ok(QueryAnswer {
            value: None,
            is_live: false,
            live_assertion_ids: Vec::new(),
            visible_read_bytes: bytes,
            durable_state_bytes: bytes,
            abstained: true,
            detail: "tail_truncation_missing_context".to_string(),
        });
    };
    let journal = BitemporalKvJournal::recompute_from_log(&events, policy)?;
    let mut ans = journal.query(q)?;
    ans.visible_read_bytes = bytes;
    Ok(ans)
}

#[allow(clippy::too_many_arguments)]
fn make_assert_event(
    ev_id: &str, sid: &str, rel: &str, subj: &str, val: &str, vf: i64, vt: Option<i64>,
    tx: i64, status: EpistemicStatus, auth: &str, ev_ref: &str, enc: &str,
) -> MemoryEvent {
    MemoryEvent {
        event_id: ev_id.to_string(), tx_time: tx,
        kind: EventKind::AssertFact {
            assertion_id: sid.to_string(), relation: rel.to_string(), subject: subj.to_string(),
            value: val.to_string(), valid_from: vf, valid_to: vt, status,
            authority_key: auth.to_string(), evidence_ref: ev_ref.to_string(), encoder_hash: enc.to_string(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn push_assert_and_foundation(
    events: &mut Vec<MemoryEvent>, ev_id: &str, sid: &str, rel: &str, subj: &str, val: &str,
    vf: i64, vt: Option<i64>, tx: i64, status: EpistemicStatus, auth: &str, ev_ref: &str, rationale: &str,
) {
    events.push(make_assert_event(ev_id, sid, rel, subj, val, vf, vt, tx, status, auth, ev_ref, DEFAULT_ENCODER_HASH));
    events.push(MemoryEvent {
        event_id: format!("{ev_id}-grp"), tx_time: tx,
        kind: EventKind::AddSupportGroup {
            version_id: format!("gv-{ev_id}"), group_id: format!("raw-g-{sid}"), target_id: sid.to_string(),
            rationale: rationale.to_string(), premises: Vec::new(), valid_from: vf, valid_to: vt,
            status, authority_key: auth.to_string(),
        },
    });
}

fn parse_tag_str(line: &str, key: &str) -> Option<String> {
    line.split_whitespace().find_map(|tok| tok.strip_prefix(key)).map(str::to_string)
}

fn parse_req_str(line: &str, key: &str) -> VerifyResult<String> {
    parse_tag_str(line, key).ok_or_else(|| VerifyError::InvalidInput(format!("missing {key} in `{line}`")))
}

fn parse_tag_i64(line: &str, key: &str) -> Option<i64> {
    parse_tag_str(line, key).and_then(|s| s.parse::<i64>().ok())
}

fn parse_valid_range(line: &str) -> VerifyResult<(i64, Option<i64>)> {
    let raw = parse_req_str(line, "valid=")?;
    let (a, b) = raw.split_once("..").ok_or_else(|| VerifyError::InvalidInput(format!("bad valid=: {raw}")))?;
    let start = a.parse::<i64>().map_err(|_| VerifyError::InvalidInput(format!("bad valid start: {a}")))?;
    let end = if b == "inf" { None } else { Some(b.parse::<i64>().map_err(|_| VerifyError::InvalidInput(format!("bad valid end: {b}")))?) };
    Ok((start, end))
}

fn parse_rel_subj_val(line: &str) -> VerifyResult<(String, String, String)> {
    Ok((parse_req_str(line, "rel=")?, parse_req_str(line, "subj=")?, parse_req_str(line, "val=")?))
}

fn parse_premises(line: &str) -> VerifyResult<Vec<String>> {
    let inner = parse_req_str(line, "premises=")?.trim_matches(|c| c == '[' || c == ']').to_string();
    Ok(inner.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect())
}
