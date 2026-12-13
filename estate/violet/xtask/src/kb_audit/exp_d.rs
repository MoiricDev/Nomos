//! Experiment D: Full-curation vs fixed-corpus body-overlay 2x2 factorial, stress >200 filter, & overlay parity.

use std::collections::BTreeSet;

use rusqlite::Connection;

use super::intents::INTENTS;
use super::report::{ExperimentDReport, FactorialCellRow};
use super::retrieval::{format_fts_query, query_fts, quote_fts_token, score_hits};

/// Runs full-curation and controlled fixed-corpus body-overlay 2x2 factorials plus overlay/stress checks.
pub fn run_experiment_d(base_conn: &Connection, cur_conn: &Connection) -> Result<ExperimentDReport, String> {
    let full_arms = [
        ("baseline_after_limit200", base_conn, "search", "mem.live_ids", false, false),
        ("baseline_before_limit", base_conn, "search", "mem.live_ids", true, false),
        ("curated_after_limit200", cur_conn, "search", "live_records", false, true),
        ("curated_before_limit", cur_conn, "search", "live_records", true, true),
    ];
    let ctrl_arms = [
        ("curated_raw_bodies_after_limit200", cur_conn, "historical_search", "live_records", false, false),
        ("curated_raw_bodies_before_limit", cur_conn, "historical_search", "live_records", true, false),
        ("curated_effective_bodies_after_limit200", cur_conn, "search", "live_records", false, true),
        ("curated_effective_bodies_before_limit", cur_conn, "search", "live_records", true, true),
    ];
    let cells = eval_factorial_arms(&full_arms, true)?;
    let conj_cells = eval_factorial_arms(&full_arms, false)?;
    let controlled_body_cells = eval_factorial_arms(&ctrl_arms, true)?;
    let conjunctive_controlled_body_cells = eval_factorial_arms(&ctrl_arms, false)?;

    let base_live = load_live_set(base_conn, "mem.live_ids")?;
    let cur_live = load_live_set(cur_conn, "live_records")?;
    let shared_active = base_live.intersection(&cur_live).count();
    let removed_active = base_live.difference(&cur_live).count();
    let added_active = cur_live.difference(&base_live).count();
    let changed_bodies = cur_conn
        .query_row("SELECT count(*) FROM search s JOIN historical_search hs ON hs.id=s.id WHERE s.body != hs.body", [], |r| r.get::<_, i64>(0))
        .map_err(|e| e.to_string())? as usize;

    let mem = Connection::open_in_memory().map_err(|e| e.to_string())?;
    mem.execute_batch("CREATE TABLE docs(id TEXT PRIMARY KEY, is_live INTEGER); CREATE VIRTUAL TABLE s USING fts5(id UNINDEXED, body);").map_err(|e| e.to_string())?;
    for i in 0..250 {
        let id = format!("WD-{i:03}");
        mem.execute("INSERT INTO docs VALUES (?, 0)", [&id]).map_err(|e| e.to_string())?;
        mem.execute("INSERT INTO s VALUES (?, 'quota limit quota limit quota limit obsolete')", [&id]).map_err(|e| e.to_string())?;
    }
    mem.execute("INSERT INTO docs VALUES ('LIVE-LOW', 1)", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO s VALUES ('LIVE-LOW', 'quota limit current effective boundary')", []).map_err(|e| e.to_string())?;
    let active: Vec<String> = mem.prepare("SELECT s.id FROM s JOIN docs d ON d.id = s.id WHERE s MATCH 'quota AND limit' AND d.is_live = 1 ORDER BY bm25(s) LIMIT 5")
        .map_err(|e| e.to_string())?.query_map([], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let suppressed = mem.query_row("SELECT COUNT(*) FROM s JOIN docs d ON d.id = s.id WHERE s MATCH 'quota AND limit' AND d.is_live = 0", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? as usize;

    let x28_body: String = cur_conn.query_row("SELECT body FROM search WHERE id = 'AN-X28-CHARTER'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let x04_body: String = cur_conn.query_row("SELECT body FROM search WHERE id = 'AN-X04-MASKED'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let x21_body: String = cur_conn.query_row("SELECT body FROM search WHERE id = 'AN-X21-SCORER-REPLAY'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let x21_delta_null: bool = cur_conn.query_row("SELECT point_delta IS NULL FROM effective_analyses WHERE analysis_id = 'AN-X21-PUBLIC-RUN-TIMING'", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? == 1;
    let x17_ctrl: String = cur_conn.query_row("SELECT control_arm FROM effective_analyses WHERE analysis_id = 'AN-X17-JEPA-NEARMISS'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let x30_ctrl: String = cur_conn.query_row("SELECT control_arm FROM effective_analyses WHERE analysis_id = 'AN-X30-LEWM-C002'", [], |r| r.get(0)).map_err(|e| e.to_string())?;

    let c002_conf = query_fts(cur_conn, "search", "live_records", "\"C-002 confirmed\"", true, 20, false)?.len();
    let hist_c002 = query_fts(cur_conn, "historical_search", "live_records", "\"C-002 confirmed\"", false, 10, false)?.contains(&"AN-X30-LEWM-C002".to_string());
    let obs_set: BTreeSet<&str> = ["HW-BUDGET", "F-20", "V-POLICY", "D-004", "R-NO-CODE", "W-10"].into_iter().collect();
    let h4096 = query_fts(cur_conn, "search", "live_records", "4096 MiB", true, 10, true)?.iter().filter(|id| obs_set.contains(id.as_str())).count();
    let hno = query_fts(cur_conn, "search", "live_records", "No implementation", true, 10, true)?.iter().filter(|id| obs_set.contains(id.as_str())).count();

    let (full_docs, full_avg) = corpus_stats(cur_conn, None)?;
    let (act_docs, act_avg) = corpus_stats(cur_conn, Some("live_records"))?;
    let (base_act_docs, base_act_avg) = corpus_stats(base_conn, Some("mem.live_ids"))?;
    Ok(ExperimentDReport {
        factorial_cells: cells,
        conjunctive_factorial_cells: conj_cells,
        controlled_body_cells,
        conjunctive_controlled_body_cells,
        shared_active_ids: shared_active,
        removed_baseline_active_ids: removed_active,
        added_curated_active_ids: added_active,
        changed_overlay_bodies: changed_bodies,
        synthetic_250_suppressed_live_found: active == vec!["LIVE-LOW"],
        synthetic_250_suppressed_count: suppressed,
        an_x28_null_rendered_na: x28_body.contains("delta=n/a CI95=[n/a,n/a] p=n/a"),
        an_x04_ci_cleared_na: x04_body.contains("CI95=[n/a,n/a]"),
        c002_confirmed_live_hits: c002_conf,
        historical_c002_preserved: hist_c002 && c002_conf == 0,
        an_x17_control_arm: x17_ctrl,
        an_x30_control_arm: x30_ctrl,
        an_x21_parity_free_of_2116: !x21_body.contains("2.116") && x21_delta_null,
        query_4096_mib_live_obsolete_hits: h4096,
        query_no_impl_live_obsolete_hits: hno,
        full_corpus_docs: full_docs,
        active_corpus_docs: act_docs,
        baseline_active_corpus_docs: base_act_docs,
        full_corpus_avg_tokens: full_avg,
        active_corpus_avg_tokens: act_avg,
        baseline_active_corpus_avg_tokens: base_act_avg,
    })
}

fn eval_factorial_arms(arms: &[(&str, &Connection, &str, &str, bool, bool)], use_or: bool) -> Result<Vec<FactorialCellRow>, String> {
    let mut cells = Vec::with_capacity(arms.len());
    for &(name, c, fts_tbl, live_rel, bef, cur_body) in arms {
        let (mut s_sum, mut obs_sum) = (0.0, 0usize);
        for spec in INTENTS {
            for q in spec.queries {
                let hits = if bef { query_fts(c, fts_tbl, live_rel, q, true, 10, use_or)? } else { query_after_limit200(c, fts_tbl, live_rel, q, 10, use_or)? };
                let sc = score_hits(&hits, spec);
                s_sum += sc.2;
                obs_sum += sc.3;
            }
        }
        cells.push(FactorialCellRow { arm: name.into(), filter_before_limit: bef, uses_curated_bodies: cur_body, mean_suff_recall5: s_sum / ((INTENTS.len() * 3) as f64), obsolete_hits5: obs_sum });
    }
    Ok(cells)
}

fn query_after_limit200(conn: &Connection, fts_tbl: &str, live_rel: &str, raw: &str, limit: usize, use_or: bool) -> Result<Vec<String>, String> {
    let expr = format_fts_query(raw);
    let sql = format!("SELECT s.id, lr.id IS NOT NULL FROM {fts_tbl} s LEFT JOIN {live_rel} lr ON lr.id = s.id WHERE {fts_tbl} MATCH ? ORDER BY CASE WHEN lower(s.id)=lower(?) THEN 0 ELSE 1 END, bm25({fts_tbl}), s.id LIMIT 200");
    let mut rows: Vec<(String, bool)> = conn.prepare(&sql).map_err(|e| e.to_string())?.query_map((&expr, raw), |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0))).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    let raw_toks: Vec<&str> = raw.split_whitespace().filter(|t| !t.is_empty()).collect();
    let has_op = raw_toks.iter().any(|t| matches!(*t, "AND" | "OR" | "NOT") || t.starts_with('"'));
    if use_or && rows.len() < 200 && raw_toks.len() >= 2 && !has_op {
        let or_expr = raw_toks.iter().map(|t| quote_fts_token(t)).collect::<Vec<_>>().join(" OR ");
        let extra: Vec<(String, bool)> = conn.prepare(&sql).map_err(|e| e.to_string())?.query_map((&or_expr, raw), |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0))).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        for (id, live) in extra {
            if !rows.iter().any(|(x, _)| x == &id) && rows.len() < 200 { rows.push((id, live)); }
        }
    }
    Ok(rows.into_iter().filter(|(_, live)| *live).take(limit).map(|(id, _)| id).collect())
}

fn load_live_set(conn: &Connection, rel: &str) -> Result<BTreeSet<String>, String> {
    conn.prepare(&format!("SELECT id FROM {rel}")).map_err(|e| e.to_string())?.query_map([], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<BTreeSet<_>, _>>().map_err(|e| e.to_string())
}

fn corpus_stats(conn: &Connection, live_rel: Option<&str>) -> Result<(usize, f64), String> {
    let sql = live_rel.map_or_else(|| "SELECT body FROM search".into(), |r| format!("SELECT s.body FROM search s JOIN {r} lr ON lr.id = s.id"));
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let (mut docs, mut toks) = (0usize, 0usize);
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    while let Some(r) = rows.next().map_err(|e| e.to_string())? {
        docs += 1;
        toks += r.get::<_, String>(0).map_err(|e| e.to_string())?.split_whitespace().count();
    }
    Ok((docs, if docs == 0 { 0.0 } else { (toks as f64) / (docs as f64) }))
}
