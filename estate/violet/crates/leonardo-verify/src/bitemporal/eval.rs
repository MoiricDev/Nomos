//! End-to-end X-42 evaluator running `KvJournal`, `TwoClockStore`, SQL/restart/recompute parity,
//! `12`-barrier temporal checks, per-query read latency telemetry, and `NaiveRawTail4KiB`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

use serde::Serialize;

use super::benchmark::{
    CohortSplit, default_authority_policy, exact_sign_test_p, generate_direct_cohort,
};
use super::benchmark_dag::{generate_support_cohort, verify_12_barrier_and_foundation_parity};
use super::engine::TwoClockStore;
use super::extractor::{AuthoredEpisode, parse_raw_log, query_naive_raw_tail};
use super::kv_journal::BitemporalKvJournal;
use super::types::{
    AdmissionOutcome, MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES, QueryAnswer,
};
use crate::{VerifyError, VerifyResult};

#[derive(Clone, Debug, Serialize)]
pub struct EndpointStreamMetrics {
    pub endpoint: String,
    pub stream: String,
    pub episodes: usize,
    pub primary_n: usize,
    pub control_n: usize,
    pub kv_primary_correct: usize,
    pub graph_primary_correct: usize,
    pub kv_control_correct: usize,
    pub graph_control_correct: usize,
    pub naive_tail_primary_correct: Option<usize>,
    pub naive_tail_control_correct: Option<usize>,
    pub graph_only_wins_primary: usize,
    pub kv_only_wins_primary: usize,
    pub primary_ties: usize,
    pub primary_delta_pp: f64,
    pub primary_sign_test_p: f64,
    pub kv_max_read_bytes: usize,
    pub kv_max_durable_bytes: usize,
    pub graph_max_read_bytes: usize,
    pub graph_max_durable_bytes: usize,
    pub kv_read_p50_us: u64,
    pub kv_read_p95_us: u64,
    pub kv_read_max_us: u64,
    pub graph_read_p50_us: u64,
    pub graph_read_p95_us: u64,
    pub graph_read_max_us: u64,
    pub budget_violations: usize,
    pub parity_failures: usize,
    pub quarantine_events_total: usize,
    pub per_stratum: Vec<StratumSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StratumSummary {
    pub stratum: String,
    pub is_control: bool,
    pub total: usize,
    pub kv_correct: usize,
    pub graph_correct: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct SplitEvalReport {
    pub split: String,
    pub elapsed_ms: f64,
    pub barrier12_sql_parity_ok: bool,
    pub empty_vs_zero_group_parity_ok: bool,
    pub endpoints: Vec<EndpointStreamMetrics>,
}

pub fn evaluate_split(split: CohortSplit, scratch_dir: &Path) -> VerifyResult<SplitEvalReport> {
    let t0 = Instant::now();
    std::fs::create_dir_all(scratch_dir).map_err(|e| VerifyError::InvalidInput(e.to_string()))?;
    let direct = generate_direct_cohort(split);
    let support = generate_support_cohort(split);

    let (barrier12_ok, foundation_ok) = verify_12_barrier_and_foundation_parity()?;
    let mut endpoints = Vec::new();
    for (ep_name, eps) in [("direct_one_relation", &direct), ("support_dependency_dag", &support)] {
        endpoints.push(eval_stream(ep_name, "typed", eps, scratch_dir, false)?);
        endpoints.push(eval_stream(ep_name, "raw", eps, scratch_dir, true)?);
    }

    Ok(SplitEvalReport {
        split: split.as_str().to_string(),
        elapsed_ms: t0.elapsed().as_secs_f64() * 1_000.0,
        barrier12_sql_parity_ok: barrier12_ok,
        empty_vs_zero_group_parity_ok: foundation_ok,
        endpoints,
    })
}

fn eval_stream(
    endpoint: &str,
    stream: &str,
    episodes: &[AuthoredEpisode],
    scratch_dir: &Path,
    use_raw: bool,
) -> VerifyResult<EndpointStreamMetrics> {
    let policy = default_authority_policy();
    let (mut primary_n, mut control_n) = (0usize, 0usize);
    let (mut kv_p, mut gr_p, mut kv_c, mut gr_c) = (0usize, 0usize, 0usize, 0usize);
    let (mut tail_p, mut tail_c) = (0usize, 0usize);
    let (mut g_wins, mut k_wins, mut ties) = (0usize, 0usize, 0usize);
    let (mut kv_mr, mut kv_md, mut gr_mr, mut gr_md) = (0usize, 0usize, 0usize, 0usize);
    let (mut budget_v, mut parity_v, mut quarantines) = (0usize, 0usize, 0usize);
    let (mut kv_us, mut gr_us) = (Vec::new(), Vec::new());
    let mut strata: BTreeMap<(String, bool), (usize, usize, usize)> = BTreeMap::new();

    for (ep_idx, ep) in episodes.iter().enumerate() {
        let events = if use_raw { parse_raw_log(&ep.raw_lines)? } else { ep.typed_events.clone() };
        let db_path = scratch_dir.join(format!("{endpoint}_{stream}_{ep_idx}.sqlite3"));
        let _ = std::fs::remove_file(&db_path);

        let mut store = TwoClockStore::open(&db_path)?;
        let mut kv = BitemporalKvJournal::new();
        for ev in &events {
            store.apply_event(ev, &policy)?;
            kv.apply_event(ev, &policy)?;
        }
        quarantines += store.quarantine_count()?;

        let orig_snap = store.snapshot()?;
        for ev in &events {
            if store.apply_event(ev, &policy)? != AdmissionOutcome::DuplicateIgnored { parity_v += 1; }
            if kv.apply_event(ev, &policy)? != AdmissionOutcome::DuplicateIgnored { parity_v += 1; }
        }
        if TwoClockStore::recompute_from_log(&events, &policy)?.snapshot()? != orig_snap { parity_v += 1; }
        if BitemporalKvJournal::recompute_from_log(&events, &policy)?.durable_state_bytes()
            != kv.durable_state_bytes()
        {
            parity_v += 1;
        }
        drop(store);
        let reopened = TwoClockStore::open(&db_path)?;
        if reopened.snapshot()? != orig_snap { parity_v += 1; }
        let _ = std::fs::remove_file(&db_path);
        let _ = std::fs::remove_file(db_path.with_extension("sqlite3-wal"));
        let _ = std::fs::remove_file(db_path.with_extension("sqlite3-shm"));

        let mut checked_snaps = BTreeSet::new();
        for eq in &ep.queries {
            let eff_t = eq.query.question_date.map_or(eq.query.as_of_t, |qd| eq.query.as_of_t.min(qd));
            let eff_v = eq.query.question_date.map_or(eq.query.as_of_v, |qd| eq.query.as_of_v.min(qd));
            if checked_snaps.insert((eff_v, eff_t))
                && reopened.live_ids_as_of(eff_v, eff_t)? != reopened.sql_live_ids_as_of(eff_v, eff_t)?
            {
                parity_v += 1;
            }

            let t_k = Instant::now();
            let ans_kv = kv.query(&eq.query)?;
            kv_us.push(t_k.elapsed().as_micros() as u64);

            let t_g = Instant::now();
            let ans_gr = reopened.query(&eq.query)?;
            gr_us.push(t_g.elapsed().as_micros() as u64);

            kv_mr = kv_mr.max(ans_kv.visible_read_bytes);
            kv_md = kv_md.max(ans_kv.durable_state_bytes);
            gr_mr = gr_mr.max(ans_gr.visible_read_bytes);
            gr_md = gr_md.max(ans_gr.durable_state_bytes);
            if ans_kv.visible_read_bytes > MAX_VISIBLE_READ_BYTES
                || ans_gr.visible_read_bytes > MAX_VISIBLE_READ_BYTES
                || ans_kv.durable_state_bytes > MAX_DURABLE_STATE_BYTES
                || ans_gr.durable_state_bytes > MAX_DURABLE_STATE_BYTES
            {
                budget_v += 1;
            }

            let ok_kv = check_match(eq, &ans_kv);
            let ok_gr = check_match(eq, &ans_gr);
            if use_raw {
                let ans_tail = query_naive_raw_tail(&ep.raw_lines, &eq.query, &policy)?;
                let ok_tail = check_match(eq, &ans_tail);
                if eq.is_control && ok_tail { tail_c += 1; }
                if !eq.is_control && ok_tail { tail_p += 1; }
            }

            let st = strata.entry((eq.stratum.clone(), eq.is_control)).or_insert((0, 0, 0));
            st.0 += 1;
            if ok_kv { st.1 += 1; }
            if ok_gr { st.2 += 1; }

            if eq.is_control {
                control_n += 1;
                if ok_kv { kv_c += 1; }
                if ok_gr { gr_c += 1; }
            } else {
                primary_n += 1;
                if ok_kv { kv_p += 1; }
                if ok_gr { gr_p += 1; }
                match (ok_gr, ok_kv) {
                    (true, false) => g_wins += 1,
                    (false, true) => k_wins += 1,
                    _ => ties += 1,
                }
            }
        }
    }

    let delta_pp = if primary_n > 0 { 100.0 * ((gr_p as f64) - (kv_p as f64)) / (primary_n as f64) } else { 0.0 };
    let (kv_p50, kv_p95, kv_max) = latency_stats(&mut kv_us);
    let (gr_p50, gr_p95, gr_max) = latency_stats(&mut gr_us);
    let per_stratum = strata
        .into_iter()
        .map(|((stratum, is_control), (total, kv_correct, graph_correct))| StratumSummary {
            stratum, is_control, total, kv_correct, graph_correct,
        })
        .collect();

    Ok(EndpointStreamMetrics {
        endpoint: endpoint.to_string(),
        stream: stream.to_string(),
        episodes: episodes.len(),
        primary_n,
        control_n,
        kv_primary_correct: kv_p,
        graph_primary_correct: gr_p,
        kv_control_correct: kv_c,
        graph_control_correct: gr_c,
        naive_tail_primary_correct: use_raw.then_some(tail_p),
        naive_tail_control_correct: use_raw.then_some(tail_c),
        graph_only_wins_primary: g_wins,
        kv_only_wins_primary: k_wins,
        primary_ties: ties,
        primary_delta_pp: delta_pp,
        primary_sign_test_p: exact_sign_test_p(g_wins, k_wins),
        kv_max_read_bytes: kv_mr,
        kv_max_durable_bytes: kv_md,
        graph_max_read_bytes: gr_mr,
        graph_max_durable_bytes: gr_md,
        kv_read_p50_us: kv_p50,
        kv_read_p95_us: kv_p95,
        kv_read_max_us: kv_max,
        graph_read_p50_us: gr_p50,
        graph_read_p95_us: gr_p95,
        graph_read_max_us: gr_max,
        budget_violations: budget_v,
        parity_failures: parity_v,
        quarantine_events_total: quarantines,
        per_stratum,
    })
}

fn check_match(eq: &super::extractor::EpisodeQuery, ans: &QueryAnswer) -> bool {
    let val_ok = eq.expected_value.as_ref().is_none_or(|e| ans.value.as_deref() == Some(e.as_str()));
    let live_ok = eq.expected_live.is_none_or(|e| ans.is_live == e);
    val_ok && live_ok && !ans.abstained
}

fn latency_stats(samples: &mut [u64]) -> (u64, u64, u64) {
    if samples.is_empty() {
        return (0, 0, 0);
    }
    samples.sort_unstable();
    let n = samples.len();
    let p50 = samples[n / 2];
    let p95 = samples[((n * 95) / 100).min(n - 1)];
    let max = samples[n - 1];
    (p50, p95, max)
}
