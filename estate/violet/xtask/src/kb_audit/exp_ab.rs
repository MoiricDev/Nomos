//! Experiments A (9-stage ablation ladder + SQL/Rust/CLI/Atlas parity) & B (exact-ID, sentinels, successors).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use leonardo_verify::kb_ablation::{EdgeSpec, SupportGroupSpec, compute_kb_closure};
use rusqlite::Connection;

use crate::atlas::kb_data::load_kb_from_conn;

use super::intents::{EXPECTED_SUCCESSORS, SECTION1_WITHDRAWALS};
use super::report::{
    ExperimentAReport, ExperimentBReport, SentinelCheckRow, StratumCountRow, StructuralStageRow,
};
use super::retrieval::quote_fts_token;

pub struct BaselineSnapshot {
    pub records: BTreeSet<String>,
    pub record_kinds: BTreeMap<String, String>,
    pub revoked: BTreeSet<String>,
    pub groups: Vec<SupportGroupSpec>,
    pub edges: Vec<EdgeSpec>,
}

fn bounded_baseline_compat(rev: &BTreeSet<String>, groups: &[SupportGroupSpec]) -> BTreeSet<String> {
    let mut by_rec: BTreeMap<&str, Vec<&SupportGroupSpec>> = BTreeMap::new();
    for g in groups {
        by_rec.entry(g.record_id.as_str()).or_default().push(g);
    }
    let mut col = rev.clone();
    for _ in 0..8 {
        let mut changed = true;
        while changed {
            changed = false;
            for (&rid, gs) in &by_rec {
                if !col.contains(rid) && gs.len() == 1 && gs[0].premises.iter().any(|p| col.contains(p)) {
                    col.insert(rid.to_string());
                    changed = true;
                }
            }
        }
        for (&rid, gs) in &by_rec {
            if !col.contains(rid) && gs.iter().all(|g| g.premises.iter().any(|p| col.contains(p))) {
                col.insert(rid.to_string());
            }
        }
    }
    col
}

/// Runs the 9-stage structural ablation ladder and SQL/Rust/CLI/Atlas parity checks.
#[allow(clippy::too_many_arguments)]
pub fn run_experiment_a(
    root: &Path,
    cur_conn: &Connection,
    cur_db_path: &Path,
    base: &BaselineSnapshot,
    cur_kinds: &BTreeMap<String, String>,
    cur_revoked: &BTreeSet<String>,
    cur_collapsed: &BTreeSet<String>,
    cur_groups: &[SupportGroupSpec],
    cur_edges: &[EdgeSpec],
    cur_derived: &BTreeSet<String>,
) -> Result<ExperimentAReport, String> {
    let orig_total = base.records.len();
    let stage1 = bounded_baseline_compat(&base.revoked, &base.groups);
    let mut rev_groups = base.groups.clone();
    rev_groups.reverse();
    let stage2 = compute_kb_closure(&base.revoked, &rev_groups, &[], &BTreeSet::new());
    let sec1_rev: BTreeSet<String> = base.revoked.iter().cloned().chain(SECTION1_WITHDRAWALS.iter().map(|s| (*s).to_string())).collect();
    let stage4 = compute_kb_closure(&base.revoked, &base.groups, &[], &BTreeSet::new());
    let base_ep = compute_kb_closure(&base.revoked, &base.groups, &base.edges, &BTreeSet::new());
    let sec1_closed = compute_kb_closure(&sec1_rev, &base.groups, &base.edges, &BTreeSet::new());
    let corr_only = compute_kb_closure(&base.revoked, cur_groups, &base.edges, cur_derived);
    // Stage 8 evaluates the full curated graph paired with raw `historical_search` bodies (before body overlays).
    let stage8_curated_raw = compute_kb_closure(cur_revoked, cur_groups, cur_edges, cur_derived);
    let overlay_diffs = cur_conn
        .query_row("SELECT count(*) FROM search s JOIN historical_search hs ON hs.id=s.id WHERE s.body != hs.body", [], |r| r.get::<_, i64>(0))
        .map_err(|e| e.to_string())? as usize;

    let stages = vec![
        make_stage("1_baseline_stored_compat", orig_total, &base.record_kinds, &stage1, &[], &stage1),
        make_stage("2_ordering_only", orig_total, &base.record_kinds, &stage2, &[], &stage1),
        make_stage("3_direct_dispositions_only", orig_total, &base.record_kinds, &sec1_rev, &[], &stage1),
        make_stage("4_exact_closure_only", orig_total, &base.record_kinds, &stage4, &[], &stage1),
        make_stage("5_endpoint_closure_only", orig_total, &base.record_kinds, &base_ep, &base.edges, &stage1),
        make_stage("6_section1_52_plus_endpoints", orig_total, &base.record_kinds, &sec1_closed, &base.edges, &stage1),
        make_stage("7_corrected_support_only", orig_total, &base.record_kinds, &corr_only, &base.edges, &stage1),
        make_stage("8_curated_graph_raw_bodies", cur_kinds.len(), cur_kinds, &stage8_curated_raw, cur_edges, &stage1),
        make_stage("9_curated_final_with_overlays", cur_kinds.len(), cur_kinds, cur_collapsed, cur_edges, &stage1),
    ];

    let strata = load_counts(cur_conn, "SELECT stratum, count(*), sum(is_live) FROM epistemic_strata GROUP BY stratum ORDER BY count(*) DESC, stratum")?;
    let taxonomy = load_counts(cur_conn, "SELECT artifact_role, count(*), sum(is_live) FROM source_taxonomy GROUP BY artifact_role ORDER BY count(*) DESC, artifact_role")?;
    let r_cnt = cur_conn.query_row("SELECT count(*) FROM records", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? as usize;
    let s_cnt = cur_conn.query_row("SELECT count(*) FROM search", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? as usize;
    let hs_cnt = cur_conn.query_row("SELECT count(*) FROM historical_search", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? as usize;
    let parity = check_cli_atlas_sql_parity(root, cur_conn, Some(cur_db_path))?;

    Ok(ExperimentAReport {
        stages,
        strata,
        taxonomy_counts: taxonomy,
        overlay_body_diffs: overlay_diffs,
        overlays_preserve_closure: stage8_curated_raw == *cur_collapsed,
        fts_count_matches_records: r_cnt == s_cnt && r_cnt == hs_cnt && overlay_diffs == 36,
        sql_rust_atlas_cli_parity: parity,
    })
}

fn make_stage(stage: &str, total: usize, kinds: &BTreeMap<String, String>, closed: &BTreeSet<String>, edges: &[EdgeSpec], base_closed: &BTreeSet<String>) -> StructuralStageRow {
    let mut live_by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for (id, k) in kinds {
        if !closed.contains(id) {
            *live_by_kind.entry(k.clone()).or_insert(0) += 1;
        }
    }
    let col_cnt = kinds.keys().filter(|id| closed.contains(*id)).count();
    let edge_cnt = edges.iter().filter(|e| closed.contains(&e.edge_id)).count();
    let delta: Vec<String> = closed.difference(base_closed).filter(|id| kinds.contains_key(*id)).cloned().collect();
    StructuralStageRow { stage: stage.into(), total_records: total, live_records: total - col_cnt, collapsed_records: col_cnt, collapsed_ordinary_edges: edge_cnt, live_by_kind, collapsed_delta_vs_baseline: delta }
}

pub const SUCCESSOR_NAV_SQL: &str = "SELECT DISTINCT el.source_id FROM epistemic_lineage el JOIN live_records lr ON lr.id = el.source_id WHERE el.target_id = ? AND el.relation IN ('supersedes','invalidates','falsifies') AND el.target_disposition IN ('superseded','falsified','invalidated_methodology','retracted') ORDER BY el.source_id";

pub struct SqlProjectionSets {
    pub all_records: BTreeSet<String>,
    pub live_records: BTreeSet<String>,
    pub needs_review: BTreeSet<(String, String)>,
}

/// Verifies SQL/Rust Atlas/CLI `atlas` duplicate-free ID-set parity and CLI `brief` count/review parity.
pub fn check_cli_atlas_sql_parity(root: &Path, conn: &Connection, db_path: Option<&Path>) -> Result<bool, String> {
    let sql_sets = load_sql_projection_sets(conn)?;
    let atlas = load_kb_from_conn(conn)?;
    let at_all: BTreeSet<String> = atlas.records.iter().map(|r| r.id.clone()).collect();
    let at_live: BTreeSet<String> = atlas.records.iter().filter(|r| r.is_live).map(|r| r.id.clone()).collect();
    let at_rev: BTreeSet<(String, String)> = atlas.needs_review.iter().map(|r| (r.record_id.clone(), r.support_status.clone())).collect();
    let mut ok = atlas.records.len() == at_all.len()
        && atlas.records.len() == sql_sets.all_records.len()
        && atlas.needs_review.len() == at_rev.len()
        && atlas.needs_review.len() == sql_sets.needs_review.len()
        && sql_sets.all_records == at_all
        && sql_sets.live_records == at_live
        && sql_sets.needs_review == at_rev;

    if let Some(p) = db_path {
        let kb_bin = root.join("workflow/kb");
        let root_str = root.display().to_string();
        let p_str = p.display().to_string();
        let brief_out = Command::new(&kb_bin).args(["--root", &root_str, "--db", &p_str, "brief", "--json"]).output().map_err(|e| format!("run kb brief: {e}"))?;
        if !brief_out.status.success() {
            return Err(format!("kb brief failed: {}", String::from_utf8_lossy(&brief_out.stderr)));
        }
        let atlas_out = Command::new(&kb_bin).args(["--root", &root_str, "--db", &p_str, "atlas", "--output", "-"]).output().map_err(|e| format!("run kb atlas: {e}"))?;
        if !atlas_out.status.success() {
            return Err(format!("kb atlas failed: {}", String::from_utf8_lossy(&atlas_out.stderr)));
        }
        let atlas_html = String::from_utf8(atlas_out.stdout).map_err(|e| format!("utf8 atlas html: {e}"))?;
        ok = ok && verify_cli_brief_and_atlas_html(&sql_sets, &brief_out.stdout, &atlas_html)?;
    }
    Ok(ok)
}

/// Loads `(all_records, live_records, needs_review)` sets from SQLite for cross-consumer comparison.
pub fn load_sql_projection_sets(conn: &Connection) -> Result<SqlProjectionSets, String> {
    let all_records = conn.prepare("SELECT id FROM records").map_err(|e| e.to_string())?.query_map([], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<BTreeSet<_>, _>>().map_err(|e| e.to_string())?;
    let live_records = conn.prepare("SELECT id FROM live_records").map_err(|e| e.to_string())?.query_map([], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<BTreeSet<_>, _>>().map_err(|e| e.to_string())?;
    let needs_review = conn.prepare("SELECT record_id, support_status FROM needs_review").map_err(|e| e.to_string())?.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<Result<BTreeSet<_>, _>>().map_err(|e| e.to_string())?;
    Ok(SqlProjectionSets { all_records, live_records, needs_review })
}

/// Parses both `kb brief --json` stdout and `kb atlas --output -` HTML JSON payload and verifies exact ID sets.
pub fn verify_cli_brief_and_atlas_html(
    sql_sets: &SqlProjectionSets,
    brief_json: &[u8],
    atlas_html: &str,
) -> Result<bool, String> {
    let bv: serde_json::Value = serde_json::from_slice(brief_json).map_err(|e| format!("parse brief json: {e}"))?;
    let brief_rev: BTreeSet<(String, String)> = bv["needs_review"]["items"].as_array().map(|a| a.iter().filter_map(|x| Some((x["record_id"].as_str()?.to_string(), x["support_status"].as_str()?.to_string()))).collect()).unwrap_or_default();
    let brief_ok = bv["counts"]["total_records"].as_u64() == Some(sql_sets.all_records.len() as u64)
        && bv["counts"]["live_records"].as_u64() == Some(sql_sets.live_records.len() as u64)
        && brief_rev == sql_sets.needs_review;

    let marker = "<script id=\"atlas-data\" type=\"application/json\">";
    let (_, after) = atlas_html.split_once(marker).ok_or("missing atlas-data script element")?;
    let (json_str, _) = after.split_once("</script>").ok_or("unterminated atlas-data script element")?;
    let av: serde_json::Value = serde_json::from_str(json_str).map_err(|e| format!("parse atlas-data json: {e}"))?;
    let rec_arr = av["records"].as_array().ok_or("atlas records not an array")?;
    let mut at_all = BTreeSet::new();
    let mut at_live = BTreeSet::new();
    for item in rec_arr {
        let id = item["id"].as_str().ok_or("atlas record missing id")?.to_string();
        if !at_all.insert(id.clone()) {
            return Ok(false);
        }
        if item["is_live"].as_i64() == Some(1) {
            at_live.insert(id);
        }
    }
    let rev_arr = av["needs_review"].as_array().ok_or("atlas needs_review not an array")?;
    let at_rev: BTreeSet<(String, String)> = rev_arr.iter().filter_map(|x| Some((x["record_id"].as_str()?.to_string(), x["support_status"].as_str()?.to_string()))).collect();
    let atlas_ok = av["counts"]["total_records"].as_u64() == Some(sql_sets.all_records.len() as u64)
        && av["counts"]["live_records"].as_u64() == Some(sql_sets.live_records.len() as u64)
        && rec_arr.len() == sql_sets.all_records.len()
        && rev_arr.len() == sql_sets.needs_review.len()
        && at_all == sql_sets.all_records
        && at_live == sql_sets.live_records
        && at_rev == sql_sets.needs_review;
    Ok(brief_ok && atlas_ok)
}

/// Runs exact-ID retrieval, non-tautological sentinel checks, and live-record successor navigation.
pub fn run_experiment_b(
    conn: &Connection,
    base: &BaselineSnapshot,
    cur_kinds: &BTreeMap<String, String>,
    cur_collapsed: &BTreeSet<String>,
) -> Result<ExperimentBReport, String> {
    let (mut hist_hits, mut live_count, mut active_hits, mut leaked) = (0usize, 0usize, 0usize, 0usize);
    let mut q_hist = conn.prepare("SELECT s.id, r.kind FROM historical_search s JOIN records r ON r.id=s.id WHERE historical_search MATCH ? ORDER BY CASE WHEN lower(s.id)=lower(?) THEN 0 ELSE 1 END, bm25(historical_search), s.id LIMIT 5").map_err(|e| e.to_string())?;
    let mut q_act = conn.prepare("SELECT s.id, r.kind FROM search s JOIN live_records lr ON lr.id = s.id JOIN records r ON r.id=s.id WHERE search MATCH ? ORDER BY CASE WHEN lower(s.id)=lower(?) THEN 0 ELSE 1 END, bm25(search), s.id LIMIT 5").map_err(|e| e.to_string())?;
    let mut q_succ = conn.prepare(SUCCESSOR_NAV_SQL).map_err(|e| e.to_string())?;
    let mut q_wdisp = conn.prepare("SELECT DISTINCT target_disposition FROM epistemic_lineage WHERE target_id = ? AND relation IN ('supersedes','invalidates','falsifies') AND target_disposition IN ('superseded','falsified','invalidated_methodology','retracted') ORDER BY target_disposition").map_err(|e| e.to_string())?;

    let sentinel_set = ["F-168", "F-169", "F-173", "C-002", "C-006", "V-D-WEIGHTS-READOUT"];
    let mut sentinels = Vec::new();
    for id in &base.records {
        let quoted = quote_fts_token(id);
        let h_pairs: Vec<(String, String)> = q_hist.query_map((&quoted, id), |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        let a_pairs: Vec<(String, String)> = q_act.query_map((&quoted, id), |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        let h_rank = h_pairs.iter().position(|(x, _)| x == id).map(|i| i + 1);
        let a_rank = a_pairs.iter().position(|(x, _)| x == id).map(|i| i + 1);
        if h_rank == Some(1) { hist_hits += 1; }
        let is_live = !cur_collapsed.contains(id);
        if is_live {
            live_count += 1;
            if a_rank == Some(1) { active_hits += 1; }
        } else if a_rank.is_some() {
            leaked += 1;
        }
        if sentinel_set.contains(&id.as_str()) {
            let rec_kind = cur_kinds.get(id).cloned().unwrap_or_default();
            let w_disps: Vec<String> = q_wdisp.query_map([id], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
            let succs: Vec<String> = q_succ.query_map([id], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
            let h_mentions: Vec<String> = h_pairs.iter().filter(|(x, _)| x != id).map(|(x, k)| format!("{x}:{k}")).collect();
            let a_mentions: Vec<String> = a_pairs.iter().filter(|(x, _)| x != id).map(|(x, k)| format!("{x}:{k}")).collect();
            let dist = verify_sentinel(id, &rec_kind, is_live, h_rank, a_rank, &w_disps, &succs, &h_mentions, &a_mentions);
            sentinels.push(SentinelCheckRow { id: id.clone(), record_kind: rec_kind, expected_live: is_live, active_hit_rank: a_rank, historical_hit_rank: h_rank, withdrawal_dispositions: w_disps, historical_mentions: h_mentions, active_mentions: a_mentions, mentioning_distinguished: dist, successor_ids: succs });
        }
    }

    let mut q_non_with = conn.prepare("SELECT DISTINCT source_id FROM epistemic_lineage WHERE target_id = ? AND source_id IN (SELECT id FROM live_records) AND NOT (relation IN ('supersedes','invalidates','falsifies') AND target_disposition IN ('superseded','falsified','invalidated_methodology','retracted'))").map_err(|e| e.to_string())?;
    let (mut nav_ok, mut scoped_leak, mut absent_or_col_leak) = (0usize, 0usize, 0usize);
    for (wid, exp_succ) in EXPECTED_SUCCESSORS {
        let succs: Vec<String> = q_succ.query_map([*wid], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        if succs.iter().any(|s| s == exp_succ) { nav_ok += 1; }
        let non_w: BTreeSet<String> = q_non_with.query_map([*wid], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        scoped_leak += succs.iter().filter(|s| non_w.contains(*s) && !w_has_edge(conn, wid, s)).count();
        absent_or_col_leak += succs.iter().filter(|s| conn.query_row("SELECT count(*) FROM live_records WHERE id=?", [*s], |r| r.get::<_, i64>(0)).unwrap_or(0) != 1).count();
    }
    Ok(ExperimentBReport { original_id_count: base.records.len(), historical_rank1_hits: hist_hits, live_original_count: live_count, active_live_rank1_hits: active_hits, withdrawn_returned_active: leaked, withdrawn_with_successor_nav: nav_ok, scoped_only_in_successor_nav: scoped_leak, nonexistent_or_collapsed_in_successor_nav: absent_or_col_leak, total_withdrawn_checked: EXPECTED_SUCCESSORS.len(), sentinels })
}

fn w_has_edge(conn: &Connection, wid: &str, succ: &str) -> bool {
    conn.query_row("SELECT count(*) FROM epistemic_lineage WHERE target_id=? AND source_id=? AND relation IN ('supersedes','invalidates','falsifies') AND target_disposition IN ('superseded','falsified','invalidated_methodology','retracted')", (wid, succ), |r| r.get::<_, i64>(0)).unwrap_or(0) > 0
}

#[allow(clippy::too_many_arguments)]
fn verify_sentinel(id: &str, kind: &str, is_live: bool, h_rank: Option<usize>, a_rank: Option<usize>, w_disps: &[String], succs: &[String], h_m: &[String], a_m: &[String]) -> bool {
    if h_rank != Some(1) || (is_live != (a_rank == Some(1))) { return false; }
    match id {
        "F-168" | "F-173" => is_live && kind == "finding" && w_disps.is_empty() && succs.is_empty() && h_m.is_empty() && a_m.is_empty(),
        "F-169" => is_live && kind == "finding" && w_disps.is_empty() && succs.is_empty() && h_m == ["F-185:finding"] && a_m == ["F-185:finding"],
        "C-002" => !is_live && kind == "node" && w_disps == ["falsified"] && succs == ["F-05"] && h_m == ["EL-018:lineage", "G-139:edge", "EL-1002:lineage", "AN-X30-LEWM-C002:analysis"] && a_m == ["EL-018:lineage", "EL-1002:lineage", "F-05:finding", "AN-X03-PLANNER:analysis", "AN-X30-LEWM-C002:analysis"],
        "C-006" => !is_live && kind == "node" && w_disps == ["falsified"] && succs == ["AN-X33-FORMAL-AND-KB"] && h_m == ["G-144:edge", "G-145:edge", "EL-1005:lineage", "EL-008:lineage"] && a_m == ["EL-1005:lineage", "EL-008:lineage", "EL-020:lineage"],
        "V-D-WEIGHTS-READOUT" => !is_live && kind == "node" && w_disps == ["superseded"] && succs == ["V-D-WEIGHTS-RETAIN-NATIVE"] && h_m == ["EL-001:lineage"] && a_m == ["EL-001:lineage"],
        _ => false,
    }
}

fn load_counts(conn: &Connection, sql: &str) -> Result<Vec<StratumCountRow>, String> {
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| Ok(StratumCountRow { stratum: r.get(0)?, total: r.get::<_, i64>(1)? as usize, live: r.get::<_, i64>(2)? as usize })).map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}
