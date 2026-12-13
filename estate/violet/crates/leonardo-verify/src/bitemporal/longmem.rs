//! Bitemporal LongMemEval public-dev evaluator enforcing verified session alignment, `question_date`, and `4 KiB / 32 KiB` caps.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use serde::Serialize;

use super::benchmark::default_authority_policy;
use super::engine::TwoClockStore;
use super::kv_journal::BitemporalKvJournal;
use super::longmem_index::{
    NormItem, SnippetMode, SourceItem, TurnCandidate, align_session_ids, answer_span_present,
    build_turn_events, content_tokens, extract_relative_shift_mins, parse_longmem_datetime,
    rank_top_turns, rank_top_turns_with_mode, raw_haystack_turn_bytes,
};
use super::persistent_index::{DEFAULT_CANDIDATE_SESSIONS, PersistentLexicalIndex};
use super::types::{
    MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES, MemoryQuery, QueryAnswer, QueryKind,
};
use crate::{VerifyError, VerifyResult};

#[derive(Clone, Debug, Serialize)]
pub struct LongMemCaseReport {
    pub question_id: String,
    pub question_type: String,
    pub question_date: String,
    pub raw_haystack_bytes: usize,
    pub legacy_scan_turns: usize,
    pub legacy_scan_bytes: usize,
    pub kv_session_hit: bool,
    pub graph_session_hit: bool,
    pub kv_all_sessions_hit: bool,
    pub graph_all_sessions_hit: bool,
    pub kv_answer_span_hit: bool,
    pub graph_answer_span_hit: bool,
    pub baseline_window_span_hit: bool,
    pub baseline_window_read_bytes: usize,
    pub relative_valid_order_preserved: Option<bool>,
    pub no_qdate_valid_order_preserved: Option<bool>,
    pub naive_4kib_tail_span_hit: bool,
    pub kv_read_bytes: usize,
    pub kv_durable_bytes: usize,
    pub graph_read_bytes: usize,
    pub graph_durable_bytes: usize,
    pub persistent_session_hit: bool,
    pub persistent_all_sessions_hit: bool,
    pub persistent_prefix_span_hit: bool,
    pub persistent_window_span_hit: bool,
    pub persistent_relative_order_preserved: Option<bool>,
    pub persistent_ingestion_bytes: usize,
    pub persistent_durable_index_bytes: usize,
    pub persistent_query_index_bytes_touched: usize,
    pub persistent_query_archive_turns_touched: usize,
    pub persistent_query_archive_bytes_touched: usize,
    pub persistent_prefix_read_bytes: usize,
    pub persistent_window_read_bytes: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct LongMemSuiteReport {
    pub total_cases: usize,
    pub total_legacy_scan_turns: usize,
    pub total_legacy_scan_bytes: usize,
    pub kv_session_hits: usize,
    pub graph_session_hits: usize,
    pub kv_all_sessions_hits: usize,
    pub graph_all_sessions_hits: usize,
    pub kv_answer_span_hits: usize,
    pub graph_answer_span_hits: usize,
    pub baseline_window_span_hits: usize,
    pub relative_order_applicable: usize,
    pub relative_order_preserved: usize,
    pub no_qdate_order_preserved: usize,
    pub naive_4kib_tail_hits: usize,
    pub max_kv_read_bytes: usize,
    pub max_kv_durable_bytes: usize,
    pub max_graph_read_bytes: usize,
    pub max_graph_durable_bytes: usize,
    pub persistent_session_hits: usize,
    pub persistent_all_sessions_hits: usize,
    pub persistent_prefix_span_hits: usize,
    pub persistent_window_span_hits: usize,
    pub persistent_relative_order_preserved: usize,
    pub max_persistent_durable_index_bytes: usize,
    pub max_persistent_query_index_bytes_touched: usize,
    pub total_persistent_archive_turns_touched: usize,
    pub total_persistent_archive_bytes_touched: usize,
    pub max_persistent_prefix_read_bytes: usize,
    pub max_persistent_window_read_bytes: usize,
    pub cases: Vec<LongMemCaseReport>,
}

pub fn run_longmem_dev(norm_path: &Path, source_path: &Path) -> VerifyResult<LongMemSuiteReport> {
    let norm_items: Vec<NormItem> = serde_json::from_reader(BufReader::new(
        File::open(norm_path).map_err(|e| VerifyError::InvalidInput(e.to_string()))?,
    ))
    .map_err(|e| VerifyError::InvalidInput(e.to_string()))?;
    let src_items: Vec<SourceItem> = serde_json::from_reader(BufReader::new(
        File::open(source_path).map_err(|e| VerifyError::InvalidInput(e.to_string()))?,
    ))
    .map_err(|e| VerifyError::InvalidInput(e.to_string()))?;

    let policy = default_authority_policy();
    let mut suite = LongMemSuiteReport::default();

    for item in &norm_items {
        let src = src_items
            .iter()
            .find(|s| s.question == item.question)
            .ok_or_else(|| VerifyError::InvalidInput(format!("unmatched question: {}", item.question)))?;
        let case = evaluate_case(item, src, &policy)?;
        accumulate_case(&mut suite, &case);
        suite.cases.push(case);
    }
    suite.total_cases = suite.cases.len();
    Ok(suite)
}

fn evaluate_case(
    item: &NormItem,
    src: &SourceItem,
    policy: &super::types::AuthorityPolicy,
) -> VerifyResult<LongMemCaseReport> {
    let aligned_sids = align_session_ids(item, src)?;
    let raw_bytes_vec = serde_json::to_vec(&item.haystack_sessions).unwrap_or_default();
    let (legacy_scan_turns, legacy_scan_bytes) = raw_haystack_turn_bytes(item);
    let q_min = parse_longmem_datetime(&src.question_date)?;
    let q_day_end = (q_min / 1440 + 1) * 1440;
    let expected = match &src.answer {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    };

    let dated = rank_top_turns(item, src, true, 12)?;
    let dated_win = rank_top_turns_with_mode(item, src, true, 12, SnippetMode::QueryCenteredWindow)?;
    let undated = rank_top_turns(item, src, false, 12)?;
    let (kv_res, kv_r, kv_d) = query_top_turns_kv(&dated, policy, q_day_end)?;
    let (gr_res, gr_r, gr_d) = query_top_turns_graph(&dated, policy, q_day_end)?;
    let (win_res, win_r, _) = query_top_turns_kv(&dated_win, policy, q_day_end)?;

    let mut p_idx = PersistentLexicalIndex::open_in_memory()?;
    p_idx.ingest_longmem_world(item, src, MAX_DURABLE_STATE_BYTES)?;
    let p_pref = p_idx.query(&item.question, Some(q_day_end), true, DEFAULT_CANDIDATE_SESSIONS, 12, SnippetMode::PrefixClip)?;
    let p_win = p_idx.query(&item.question, Some(q_day_end), true, DEFAULT_CANDIDATE_SESSIONS, 12, SnippetMode::QueryCenteredWindow)?;

    let ans_sids: BTreeSet<&str> = src.answer_session_ids.iter().map(String::as_str).collect();
    let kv_sids: BTreeSet<&str> = kv_res.iter().map(|t| t.1.as_str()).collect();
    let gr_sids: BTreeSet<&str> = gr_res.iter().map(|t| t.1.as_str()).collect();
    let p_sids: BTreeSet<&str> = p_pref.candidates.iter().map(|c| c.session_id.as_str()).collect();

    let kv_hit = kv_r <= MAX_VISIBLE_READ_BYTES && kv_d <= MAX_DURABLE_STATE_BYTES && !ans_sids.is_disjoint(&kv_sids);
    let gr_hit = gr_r <= MAX_VISIBLE_READ_BYTES && gr_d <= MAX_DURABLE_STATE_BYTES && !ans_sids.is_disjoint(&gr_sids);
    let kv_all_hit = kv_r <= MAX_VISIBLE_READ_BYTES && !ans_sids.is_empty() && ans_sids.is_subset(&kv_sids);
    let gr_all_hit = gr_r <= MAX_VISIBLE_READ_BYTES && !ans_sids.is_empty() && ans_sids.is_subset(&gr_sids);
    let p_ok = p_pref.metrics.durable_index_bytes <= MAX_DURABLE_STATE_BYTES
        && p_pref.metrics.visible_read_bytes <= MAX_VISIBLE_READ_BYTES;

    let (kv_text, gr_text, win_text) = (join_retrieved_text(&kv_res), join_retrieved_text(&gr_res), join_retrieved_text(&win_res));
    let p_pref_text = p_pref.candidates.iter().map(|c| c.snippet.as_str()).collect::<Vec<_>>().join("\n");
    let p_win_text = p_win.candidates.iter().map(|c| c.snippet.as_str()).collect::<Vec<_>>().join("\n");
    let tail_start = raw_bytes_vec.len().saturating_sub(MAX_VISIBLE_READ_BYTES);
    let tail_hit = answer_span_present(&String::from_utf8_lossy(&raw_bytes_vec[tail_start..]), &expected);

    let dated_pts: Vec<(i64, String)> = kv_res.iter().map(|(v, s, _)| (*v, s.clone())).collect();
    let undated_pts: Vec<(i64, String)> = undated.iter().map(|c| (c.valid_from, c.session_id.clone())).collect();
    let p_pts: Vec<(i64, String)> = p_pref.candidates.iter().map(|c| (c.valid_from, c.session_id.clone())).collect();
    let ord_check = check_relative_order(&src.question_type, item, &aligned_sids, &ans_sids, &dated_pts);
    let no_qd_ord = check_relative_order(&src.question_type, item, &aligned_sids, &ans_sids, &undated_pts);
    let p_ord = check_relative_order(&src.question_type, item, &aligned_sids, &ans_sids, &p_pts);

    Ok(LongMemCaseReport {
        question_id: item.question_id.clone(),
        question_type: src.question_type.clone(),
        question_date: src.question_date.clone(),
        raw_haystack_bytes: raw_bytes_vec.len(),
        legacy_scan_turns,
        legacy_scan_bytes,
        kv_session_hit: kv_hit,
        graph_session_hit: gr_hit,
        kv_all_sessions_hit: kv_all_hit,
        graph_all_sessions_hit: gr_all_hit,
        kv_answer_span_hit: kv_r <= MAX_VISIBLE_READ_BYTES && answer_span_present(&kv_text, &expected),
        graph_answer_span_hit: gr_r <= MAX_VISIBLE_READ_BYTES && answer_span_present(&gr_text, &expected),
        baseline_window_span_hit: win_r <= MAX_VISIBLE_READ_BYTES && answer_span_present(&win_text, &expected),
        baseline_window_read_bytes: win_r,
        relative_valid_order_preserved: ord_check,
        no_qdate_valid_order_preserved: no_qd_ord,
        naive_4kib_tail_span_hit: tail_hit,
        kv_read_bytes: kv_r,
        kv_durable_bytes: kv_d,
        graph_read_bytes: gr_r,
        graph_durable_bytes: gr_d,
        persistent_session_hit: p_ok && !ans_sids.is_disjoint(&p_sids),
        persistent_all_sessions_hit: p_ok && !ans_sids.is_empty() && ans_sids.is_subset(&p_sids),
        persistent_prefix_span_hit: p_ok && answer_span_present(&p_pref_text, &expected),
        persistent_window_span_hit: p_win.metrics.visible_read_bytes <= MAX_VISIBLE_READ_BYTES
            && answer_span_present(&p_win_text, &expected),
        persistent_relative_order_preserved: p_ord,
        persistent_ingestion_bytes: p_pref.metrics.ingestion_bytes,
        persistent_durable_index_bytes: p_pref.metrics.durable_index_bytes,
        persistent_query_index_bytes_touched: p_pref.metrics.query_index_bytes_touched,
        persistent_query_archive_turns_touched: p_pref.metrics.query_archive_turns_touched,
        persistent_query_archive_bytes_touched: p_pref.metrics.query_archive_bytes_touched,
        persistent_prefix_read_bytes: p_pref.metrics.visible_read_bytes,
        persistent_window_read_bytes: p_win.metrics.visible_read_bytes,
    })
}

fn accumulate_case(s: &mut LongMemSuiteReport, c: &LongMemCaseReport) {
    s.total_legacy_scan_turns += c.legacy_scan_turns;
    s.total_legacy_scan_bytes += c.legacy_scan_bytes;
    s.kv_session_hits += usize::from(c.kv_session_hit);
    s.graph_session_hits += usize::from(c.graph_session_hit);
    s.kv_all_sessions_hits += usize::from(c.kv_all_sessions_hit);
    s.graph_all_sessions_hits += usize::from(c.graph_all_sessions_hit);
    s.kv_answer_span_hits += usize::from(c.kv_answer_span_hit);
    s.graph_answer_span_hits += usize::from(c.graph_answer_span_hit);
    s.baseline_window_span_hits += usize::from(c.baseline_window_span_hit);
    if let Some(ok) = c.relative_valid_order_preserved {
        s.relative_order_applicable += 1;
        s.relative_order_preserved += usize::from(ok);
        s.no_qdate_order_preserved += usize::from(c.no_qdate_valid_order_preserved == Some(true));
        s.persistent_relative_order_preserved += usize::from(c.persistent_relative_order_preserved == Some(true));
    }
    s.naive_4kib_tail_hits += usize::from(c.naive_4kib_tail_span_hit);
    s.max_kv_read_bytes = s.max_kv_read_bytes.max(c.kv_read_bytes);
    s.max_kv_durable_bytes = s.max_kv_durable_bytes.max(c.kv_durable_bytes);
    s.max_graph_read_bytes = s.max_graph_read_bytes.max(c.graph_read_bytes);
    s.max_graph_durable_bytes = s.max_graph_durable_bytes.max(c.graph_durable_bytes);
    s.persistent_session_hits += usize::from(c.persistent_session_hit);
    s.persistent_all_sessions_hits += usize::from(c.persistent_all_sessions_hit);
    s.persistent_prefix_span_hits += usize::from(c.persistent_prefix_span_hit);
    s.persistent_window_span_hits += usize::from(c.persistent_window_span_hit);
    s.max_persistent_durable_index_bytes = s.max_persistent_durable_index_bytes.max(c.persistent_durable_index_bytes);
    s.max_persistent_query_index_bytes_touched = s.max_persistent_query_index_bytes_touched.max(c.persistent_query_index_bytes_touched);
    s.total_persistent_archive_turns_touched += c.persistent_query_archive_turns_touched;
    s.total_persistent_archive_bytes_touched += c.persistent_query_archive_bytes_touched;
    s.max_persistent_prefix_read_bytes = s.max_persistent_prefix_read_bytes.max(c.persistent_prefix_read_bytes);
    s.max_persistent_window_read_bytes = s.max_persistent_window_read_bytes.max(c.persistent_window_read_bytes);
}

type RetrievedTurn = (i64, String, String);

fn join_retrieved_text(rows: &[RetrievedTurn]) -> String {
    rows.iter().map(|x| x.2.as_str()).collect::<Vec<_>>().join("\n")
}

fn query_top_turns_kv(
    cands: &[TurnCandidate],
    policy: &super::types::AuthorityPolicy,
    qd: i64,
) -> VerifyResult<(Vec<RetrievedTurn>, usize, usize)> {
    let kv = BitemporalKvJournal::recompute_from_log(&build_turn_events(cands), policy)?;
    collect_bounded_results(cands, qd, kv.durable_state_bytes(), |q| kv.query(q))
}

fn query_top_turns_graph(
    cands: &[TurnCandidate],
    policy: &super::types::AuthorityPolicy,
    qd: i64,
) -> VerifyResult<(Vec<RetrievedTurn>, usize, usize)> {
    let gr = TwoClockStore::recompute_from_log(&build_turn_events(cands), policy)?;
    let d_bytes = gr.durable_state_bytes()?;
    collect_bounded_results(cands, qd, d_bytes, |q| gr.query(q))
}

fn collect_bounded_results<F>(
    cands: &[TurnCandidate],
    qd: i64,
    durable_bytes: usize,
    exec: F,
) -> VerifyResult<(Vec<RetrievedTurn>, usize, usize)>
where
    F: Fn(&MemoryQuery) -> VerifyResult<QueryAnswer>,
{
    let mut kept = Vec::new();
    let mut total_read_bytes = 2usize;
    for c in cands {
        let q = MemoryQuery {
            kind: QueryKind::AsOfValue, relation: "mem_turn".into(), subject: c.subject.clone(),
            target_id: None, as_of_v: qd, as_of_t: qd, include_imagined: false, question_date: Some(qd),
        };
        if let Some(val) = exec(&q)?.value {
            let add_bytes = c.snippet.len() + c.session_id.len() + 24;
            if total_read_bytes + add_bytes > MAX_VISIBLE_READ_BYTES { break; }
            total_read_bytes += add_bytes;
            kept.push((c.valid_from, c.session_id.clone(), val));
        }
    }
    Ok((kept, total_read_bytes, durable_bytes))
}

/// Verify retrieved `(valid_from, session_id)` timestamps match an independently labeled chronological order.
pub fn check_relative_order_against_expected(expected_order: &[&str], retrieved: &[(i64, String)]) -> bool {
    if expected_order.len() < 2 {
        return false;
    }
    let expected_set: BTreeSet<&str> = expected_order.iter().copied().collect();
    let mut pred_min_ts: BTreeMap<&str, i64> = BTreeMap::new();
    for (vf, sid) in retrieved {
        if expected_set.contains(sid.as_str()) {
            pred_min_ts.entry(sid.as_str()).and_modify(|m| *m = (*m).min(*vf)).or_insert(*vf);
        }
    }
    if pred_min_ts.len() < expected_order.len() {
        return false;
    }
    let mut pred_seq: Vec<(&str, i64)> = pred_min_ts.into_iter().collect();
    pred_seq.sort_by_key(|x| x.1);
    let pred_ids: Vec<&str> = pred_seq.into_iter().map(|x| x.0).collect();
    pred_ids == expected_order
}

fn check_relative_order(
    qtype: &str,
    item: &NormItem,
    aligned_sids: &[String],
    ans_sids: &BTreeSet<&str>,
    retrieved: &[(i64, String)],
) -> Option<bool> {
    if !(qtype == "temporal-reasoning" || qtype == "knowledge-update") || ans_sids.len() < 2 {
        return None;
    }
    let mut gold_min_ts: BTreeMap<&str, i64> = BTreeMap::new();
    let q_toks = content_tokens(&item.question);
    for (s_idx, (dt, sess)) in item.haystack_dates.iter().zip(&item.haystack_sessions).enumerate() {
        let Some(sid) = aligned_sids.get(s_idx).map(String::as_str) else { continue; };
        if !ans_sids.contains(sid) { continue; }
        let Ok(sess_min) = parse_longmem_datetime(dt) else { continue; };
        for (t_idx, turn) in sess.iter().enumerate() {
            if q_toks.is_disjoint(&content_tokens(&turn.content)) { continue; }
            let shift = extract_relative_shift_mins(&turn.content.to_lowercase(), sess_min / 1440);
            let ts = sess_min + shift + (t_idx as i64);
            gold_min_ts.entry(sid).and_modify(|m| *m = (*m).min(ts)).or_insert(ts);
        }
    }
    let mut gold_seq: Vec<(&str, i64)> = gold_min_ts.into_iter().collect();
    gold_seq.sort_by_key(|x| x.1);
    let gold_ids: Vec<&str> = gold_seq.into_iter().map(|x| x.0).collect();
    Some(check_relative_order_against_expected(&gold_ids, retrieved))
}
