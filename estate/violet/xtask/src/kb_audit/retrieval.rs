//! Experiment C: 36-query retrieval ablation over real pinned baseline DB vs curated DB.

use rusqlite::Connection;

use super::intents::{INTENTS, IntentSpec};
use super::report::{
    BootstrapCiRow, ExperimentCReport, QueryTraceRow, RetrievalAggregateRow,
    RetrievalIntentDeltaRow,
};

#[derive(Clone, Copy)]
struct QueryScore {
    ndcg5: f64,
    mrr: f64,
    suff5: f64,
    obs5: usize,
    neg5: Option<f64>,
}

pub fn format_fts_query(raw: &str) -> String {
    raw.split_whitespace()
        .filter(|t| !t.is_empty())
        .map(quote_fts_token)
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn quote_fts_token(tok: &str) -> String {
    if matches!(tok, "AND" | "OR" | "NOT") || tok.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        tok.to_string()
    } else {
        format!("\"{}\"", tok.replace('"', "\"\""))
    }
}

/// Symmetric search helper matching `workflow/kb` `cmd_search`:
/// exact-ID priority + conjunctive FTS first, backfilled with disjunctive OR BM25 when `< limit`.
pub fn query_fts(
    conn: &Connection,
    fts_table: &str,
    live_rel: &str,
    query: &str,
    active_only: bool,
    limit: usize,
    use_or_fallback: bool,
) -> Result<Vec<String>, String> {
    let expr = format_fts_query(query);
    let sql = if active_only {
        format!(
            "SELECT s.id FROM {fts_table} s JOIN {live_rel} lr ON lr.id = s.id \
             WHERE {fts_table} MATCH ? \
             ORDER BY CASE WHEN lower(s.id) = lower(?) THEN 0 ELSE 1 END, bm25({fts_table}), s.id LIMIT ?"
        )
    } else {
        format!(
            "SELECT s.id FROM {fts_table} s WHERE {fts_table} MATCH ? \
             ORDER BY CASE WHEN lower(s.id) = lower(?) THEN 0 ELSE 1 END, bm25({fts_table}), s.id LIMIT ?"
        )
    };
    let mut hits: Vec<String> = conn
        .prepare(&sql)
        .map_err(|e| e.to_string())?
        .query_map((&expr, query, limit as i64), |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let raw_tokens: Vec<&str> = query.split_whitespace().filter(|t| !t.is_empty()).collect();
    let has_op = raw_tokens.iter().any(|t| matches!(*t, "AND" | "OR" | "NOT") || t.starts_with('"'));
    if use_or_fallback && hits.len() < limit && raw_tokens.len() >= 2 && !has_op {
        let or_expr = raw_tokens.iter().map(|t| quote_fts_token(t)).collect::<Vec<_>>().join(" OR ");
        let extra: Vec<String> = conn
            .prepare(&sql)
            .map_err(|e| e.to_string())?
            .query_map((&or_expr, query, (limit + hits.len()) as i64), |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        for id in extra {
            if !hits.contains(&id) && hits.len() < limit {
                hits.push(id);
            }
        }
    }
    Ok(hits)
}

pub fn score_hits(hits: &[String], spec: &IntentSpec) -> (f64, f64, f64, usize, Option<f64>) {
    let top5: Vec<&str> = hits.iter().take(5).map(String::as_str).collect();
    let mut dcg = 0.0;
    for (idx, id) in top5.iter().enumerate() {
        if spec.sufficient.contains(id) {
            dcg += 1.0 / ((idx as f64) + 2.0).log2();
        }
    }
    let ideal_k = spec.sufficient.len().min(5);
    let idcg: f64 = (0..ideal_k).map(|i| 1.0 / ((i as f64) + 2.0).log2()).sum();
    let ndcg5 = if idcg > 0.0 { dcg / idcg } else { 0.0 };
    let mrr = hits
        .iter()
        .position(|id| spec.sufficient.contains(&id.as_str()))
        .map_or(0.0, |i| 1.0 / ((i + 1) as f64));
    let suff5 = if top5.iter().any(|id| spec.sufficient.contains(id)) { 1.0 } else { 0.0 };
    let obs5 = top5.iter().filter(|id| spec.obsolete.contains(id)).count();
    let neg5 = spec.scoped_negatives.map(|negs| {
        if top5.iter().any(|id| negs.contains(id)) { 1.0 } else { 0.0 }
    });
    (ndcg5, mrr, suff5, obs5, neg5)
}

pub fn run_experiment_c(base_conn: &Connection, cur_conn: &Connection) -> Result<ExperimentCReport, String> {
    let mut s_ba = Vec::new();
    let mut s_bh = Vec::new();
    let mut s_ca = Vec::new();
    let mut s_ch = Vec::new();
    let mut per_intent = Vec::with_capacity(INTENTS.len());
    let mut query_traces = Vec::with_capacity(INTENTS.len() * 3);

    for spec in INTENTS {
        let mut ba_rows = Vec::new();
        let mut ca_rows = Vec::new();
        for q in spec.queries {
            let h_ba = query_fts(base_conn, "search", "mem.live_ids", q, true, 10, true)?;
            let h_bh = query_fts(base_conn, "search", "mem.live_ids", q, false, 10, true)?;
            let h_ca = query_fts(cur_conn, "search", "live_records", q, true, 10, true)?;
            let h_ch = query_fts(cur_conn, "historical_search", "live_records", q, false, 10, true)?;

            let q_ba = to_qs(score_hits(&h_ba, spec));
            let q_bh = to_qs(score_hits(&h_bh, spec));
            let q_ca = to_qs(score_hits(&h_ca, spec));
            let q_ch = to_qs(score_hits(&h_ch, spec));

            s_ba.push(q_ba);
            s_bh.push(q_bh);
            s_ca.push(q_ca);
            s_ch.push(q_ch);
            ba_rows.push(q_ba);
            ca_rows.push(q_ca);

            let matched_suff: Vec<String> = h_ca.iter().take(5).filter(|id| spec.sufficient.contains(&id.as_str())).cloned().collect();
            let matched_neg: Vec<String> = spec.scoped_negatives.map_or_else(Vec::new, |negs| {
                h_ca.iter().take(5).filter(|id| negs.contains(&id.as_str())).cloned().collect()
            });
            query_traces.push(QueryTraceRow {
                intent: spec.name.into(),
                query: q.into(),
                baseline_active_top10: h_ba,
                baseline_historical_top10: h_bh,
                curated_active_top10: h_ca,
                curated_historical_top10: h_ch,
                matched_suff_active: matched_suff,
                matched_neg_active: matched_neg,
            });
        }
        let d = ba_rows.len() as f64;
        let b_neg = spec.scoped_negatives.map(|_| ba_rows.iter().filter_map(|r| r.neg5).sum::<f64>() / d);
        let c_neg = spec.scoped_negatives.map(|_| ca_rows.iter().filter_map(|r| r.neg5).sum::<f64>() / d);
        per_intent.push(RetrievalIntentDeltaRow {
            intent: spec.name.into(),
            baseline_obsolete_hits5: ba_rows.iter().map(|r| r.obs5).sum(),
            curated_obsolete_hits5: ca_rows.iter().map(|r| r.obs5).sum(),
            baseline_ndcg5: ba_rows.iter().map(|r| r.ndcg5).sum::<f64>() / d,
            curated_ndcg5: ca_rows.iter().map(|r| r.ndcg5).sum::<f64>() / d,
            baseline_suff_recall5: ba_rows.iter().map(|r| r.suff5).sum::<f64>() / d,
            curated_suff_recall5: ca_rows.iter().map(|r| r.suff5).sum::<f64>() / d,
            baseline_neg_recall5: b_neg,
            curated_neg_recall5: c_neg,
        });
    }

    let arm_ba = agg("baseline_active", &s_ba);
    let arm_bh = agg("baseline_historical", &s_bh);
    let arm_ca = agg("curated_active", &s_ca);
    let arm_ch = agg("curated_historical", &s_ch);

    let neg_total = per_intent.iter().filter(|r| r.curated_neg_recall5.is_some()).count();
    let neg_pass = per_intent.iter().filter(|r| r.curated_neg_recall5.is_some_and(|v| v > 0.0)).count();
    let gate_passed = arm_ca.total_obsolete_hits5 == 0
        && arm_ca.total_obsolete_hits5 < arm_ba.total_obsolete_hits5
        && arm_ca.mean_sufficient_recall5 >= arm_ba.mean_sufficient_recall5
        && arm_ca.mean_scoped_negative_recall5 > arm_ba.mean_scoped_negative_recall5
        && neg_pass == neg_total;

    let bootstrap_2000_ci = compute_cluster_bootstrap(&per_intent);
    Ok(ExperimentCReport {
        arms: vec![arm_ba, arm_bh, arm_ca, arm_ch],
        negative_intents_passing: neg_pass,
        negative_intents_total: neg_total,
        gate_passed,
        bootstrap_2000_ci,
        per_intent,
        query_traces,
    })
}

fn to_qs(t: (f64, f64, f64, usize, Option<f64>)) -> QueryScore {
    QueryScore { ndcg5: t.0, mrr: t.1, suff5: t.2, obs5: t.3, neg5: t.4 }
}

fn agg(arm: &str, rows: &[QueryScore]) -> RetrievalAggregateRow {
    let n = rows.len() as f64;
    let neg_vals: Vec<f64> = rows.iter().filter_map(|r| r.neg5).collect();
    let n_neg = neg_vals.len();
    RetrievalAggregateRow {
        arm: arm.into(),
        n_queries: rows.len(),
        n_neg_queries: n_neg,
        mean_ndcg5: rows.iter().map(|r| r.ndcg5).sum::<f64>() / n,
        mean_mrr: rows.iter().map(|r| r.mrr).sum::<f64>() / n,
        mean_sufficient_recall5: rows.iter().map(|r| r.suff5).sum::<f64>() / n,
        total_obsolete_hits5: rows.iter().map(|r| r.obs5).sum(),
        mean_scoped_negative_recall5: if n_neg == 0 { 0.0 } else { neg_vals.iter().sum::<f64>() / (n_neg as f64) },
    }
}

fn compute_cluster_bootstrap(per_intent: &[RetrievalIntentDeltaRow]) -> Vec<BootstrapCiRow> {
    let neg_rows: Vec<&RetrievalIntentDeltaRow> = per_intent.iter().filter(|r| r.curated_neg_recall5.is_some()).collect();
    vec![
        boot_ci("ndcg5_delta", per_intent, |r| r.curated_ndcg5 - r.baseline_ndcg5, 40_001),
        boot_ci("suff_recall5_delta", per_intent, |r| r.curated_suff_recall5 - r.baseline_suff_recall5, 40_002),
        boot_ci("obsolete_hits5_delta", per_intent, |r| (r.curated_obsolete_hits5 as f64) - (r.baseline_obsolete_hits5 as f64), 40_003),
        boot_ci("scoped_neg_recall5_delta", &neg_rows, |r| r.curated_neg_recall5.unwrap_or(0.0) - r.baseline_neg_recall5.unwrap_or(0.0), 40_004),
    ]
}

fn boot_ci<T, F: Fn(&T) -> f64>(metric: &str, items: &[T], delta_fn: F, mut state: u64) -> BootstrapCiRow {
    let k = items.len();
    let mean = items.iter().map(&delta_fn).sum::<f64>() / (k as f64);
    let mut samples = Vec::with_capacity(2000);
    for _ in 0..2000 {
        let mut sum = 0.0;
        for _ in 0..k {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let idx = (z as usize) % k;
            sum += delta_fn(&items[idx]);
        }
        samples.push(sum / (k as f64));
    }
    samples.sort_by(f64::total_cmp);
    BootstrapCiRow {
        metric: metric.into(),
        delta_mean: mean,
        ci95_low: samples[50],
        ci95_high: samples[1949],
    }
}
