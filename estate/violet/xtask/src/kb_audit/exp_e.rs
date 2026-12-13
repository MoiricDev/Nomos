//! Experiment E: Kahn oracle, counterfactual cuts, AN-X30/X32 diamonds, shards, epochs & provenance.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use leonardo_verify::kb_ablation::{
    EdgeSpec, SupportGroupSpec, ablate_premise_set, ablate_single_premises, compute_kb_closure,
};
use rusqlite::Connection;

use super::baseline_measurements::check_provenance;
use super::intents::{EPOCH_DEFINITIONS, HISTORICAL_SHARDS};
use super::report::{
    DiamondCutRow, ExperimentEReport, SliceAblationRow,
};

#[allow(clippy::too_many_arguments)]
pub fn run_experiment_e(
    base_conn: &Connection,
    conn: &Connection,
    record_kinds: &BTreeMap<String, String>,
    revoked: &BTreeSet<String>,
    collapsed: &BTreeSet<String>,
    groups: &[SupportGroupSpec],
    edges: &[EdgeSpec],
    curated_derived: &BTreeSet<String>,
    curr_decisions: &BTreeSet<String>,
) -> Result<ExperimentEReport, String> {
    let spofs = ablate_single_premises(record_kinds, revoked, collapsed, groups, edges, curated_derived, curr_decisions);
    let mut kahn_ok = kahn_closure(record_kinds, revoked, groups, edges, curated_derived) == *collapsed;
    for sp in &spofs {
        let mut r = revoked.clone();
        r.insert(sp.premise_id.clone());
        if compute_kb_closure(&r, groups, edges, curated_derived)
            != kahn_closure(record_kinds, &r, groups, edges, curated_derived)
        {
            kahn_ok = false;
            break;
        }
    }
    let idem_ok = compute_kb_closure(collapsed, groups, edges, curated_derived) == *collapsed;
    let check_live = |extra: &[&str], target: &str| {
        let mut r = revoked.clone();
        r.extend(extra.iter().map(|s| (*s).to_string()));
        !compute_kb_closure(&r, groups, edges, curated_derived).contains(target)
    };
    let mono_ok = {
        let c1 = compute_kb_closure(&add_to(revoked, &["F-169"]), groups, edges, curated_derived);
        let c2 = compute_kb_closure(&add_to(revoked, &["F-169", "F-173"]), groups, edges, curated_derived);
        c1.is_subset(&c2)
    };

    let diamond_cuts = vec![
        DiamondCutRow {
            target_id: "F-185".into(),
            description: "Existential disagreement ({F-143} OR {F-169})".into(),
            cut_a_live: check_live(&["F-143"], "F-185"),
            cut_b_live: check_live(&["F-169"], "F-185"),
            cut_both_live: check_live(&["F-143", "F-169"], "F-185"),
            shared_root_live: None,
        },
        DiamondCutRow {
            target_id: "AN-X21-SCORER-REPLAY".into(),
            description: "Public fixture verdict parity ({V-LOCAL-REPLAY} OR {V-LOCAL-REPLAY-TERRA})".into(),
            cut_a_live: check_live(&["V-LOCAL-REPLAY"], "AN-X21-SCORER-REPLAY"),
            cut_b_live: check_live(&["V-LOCAL-REPLAY-TERRA"], "AN-X21-SCORER-REPLAY"),
            cut_both_live: check_live(&["V-LOCAL-REPLAY", "V-LOCAL-REPLAY-TERRA"], "AN-X21-SCORER-REPLAY"),
            shared_root_live: None,
        },
        DiamondCutRow {
            target_id: "C-012".into(),
            description: "Vendor MPS docs ({S-T03} OR {S-T04})".into(),
            cut_a_live: check_live(&["S-T03"], "C-012"),
            cut_b_live: check_live(&["S-T04"], "C-012"),
            cut_both_live: check_live(&["S-T03", "S-T04"], "C-012"),
            shared_root_live: None,
        },
        DiamondCutRow {
            target_id: "AN-X30-LEWM-C002".into(),
            description: "Shared root V-X30-PAIR-READOUT defeats both X-30 groups".into(),
            cut_a_live: check_live(&["V-X30-ACTION-DIAGNOSTIC"], "AN-X30-LEWM-C002"),
            cut_b_live: check_live(&["V-X30-PAIR-READOUT-PINS"], "AN-X30-LEWM-C002"),
            cut_both_live: check_live(&["V-X30-ACTION-DIAGNOSTIC", "V-X30-PAIR-READOUT-PINS"], "AN-X30-LEWM-C002"),
            shared_root_live: Some(check_live(&["V-X30-PAIR-READOUT"], "AN-X30-LEWM-C002")),
        },
        DiamondCutRow {
            target_id: "AN-X36-GNN-GATE-CLOSURE".into(),
            description: "Shared root V-X34-RESULT defeats both X-34 confirm/dev premises".into(),
            cut_a_live: check_live(&["AN-X34-ORACLE-HEADROOM-CONFIRM"], "AN-X36-GNN-GATE-CLOSURE"),
            cut_b_live: check_live(&["AN-X34-ORACLE-HEADROOM-DEV"], "AN-X36-GNN-GATE-CLOSURE"),
            cut_both_live: check_live(&["AN-X34-ORACLE-HEADROOM-CONFIRM", "AN-X34-ORACLE-HEADROOM-DEV"], "AN-X36-GNN-GATE-CLOSURE"),
            shared_root_live: Some(check_live(&["V-X34-RESULT"], "AN-X36-GNN-GATE-CLOSURE")),
        },
    ];

    let lineage_ids = load_all_lineage(conn)?;
    let study_ablations = ablate_studies(conn, record_kinds, revoked, collapsed, groups, edges, curated_derived, curr_decisions, &lineage_ids)?;
    let shard_ablations = ablate_shards(conn, record_kinds, revoked, collapsed, groups, edges, curated_derived, curr_decisions, &lineage_ids)?;
    let epoch_ablations = ablate_epochs(conn, record_kinds, revoked, collapsed, groups, edges, curated_derived, curr_decisions, &lineage_ids)?;
    let provenance_completeness = check_provenance(base_conn, conn)?;

    Ok(ExperimentEReport {
        kahn_oracle_agreement_all_cuts: kahn_ok,
        monotonicity_verified: mono_ok,
        idempotence_verified: idem_ok,
        single_cuts_checked: spofs.len(),
        x32_survives_f169: check_live(&["F-169"], "AN-X32-VIDEO-TRANSFER"),
        x32_survives_f173: check_live(&["F-173"], "AN-X32-VIDEO-TRANSFER"),
        x32_survives_both_findings: check_live(&["F-169", "F-173"], "AN-X32-VIDEO-TRANSFER"),
        x32_collapses_on_v_x32_results: !check_live(&["V-X32-RESULTS"], "AN-X32-VIDEO-TRANSFER"),
        diamond_cuts,
        top_single_premise_spofs: spofs.into_iter().take(25).collect(),
        study_ablations,
        shard_ablations,
        epoch_ablations,
        provenance_completeness,
    })
}

fn kahn_closure(
    kinds: &BTreeMap<String, String>,
    revoked: &BTreeSet<String>,
    groups: &[SupportGroupSpec],
    edges: &[EdgeSpec],
    curated_derived: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut indeg: BTreeMap<&str, usize> = kinds.keys().map(|k| (k.as_str(), 0)).collect();
    let mut seen_pair: BTreeSet<(&str, &str)> = BTreeSet::new();
    for g in groups {
        for p in &g.premises {
            if seen_pair.insert((p.as_str(), g.record_id.as_str())) {
                adj.entry(p.as_str()).or_default().push(g.record_id.as_str());
                *indeg.entry(g.record_id.as_str()).or_insert(0) += 1;
            }
        }
    }
    for e in edges {
        for u in [&e.source, &e.target] {
            if seen_pair.insert((u.as_str(), e.edge_id.as_str())) {
                adj.entry(u.as_str()).or_default().push(e.edge_id.as_str());
                *indeg.entry(e.edge_id.as_str()).or_insert(0) += 1;
            }
        }
    }
    let mut by_rec: BTreeMap<&str, Vec<&SupportGroupSpec>> = BTreeMap::new();
    for g in groups {
        by_rec.entry(g.record_id.as_str()).or_default().push(g);
    }
    let by_edge: BTreeMap<&str, &EdgeSpec> = edges.iter().map(|e| (e.edge_id.as_str(), e)).collect();
    let mut q: VecDeque<&str> = indeg.iter().filter(|(_, d)| **d == 0).map(|(k, _)| *k).collect();
    let mut live: BTreeSet<String> = BTreeSet::new();
    while let Some(id) = q.pop_front() {
        let ep_ok = by_edge.get(id).is_none_or(|e| live.contains(&e.source) && live.contains(&e.target));
        let sup_ok = match by_rec.get(id) {
            None => !curated_derived.contains(id),
            Some(gs) => gs.iter().any(|g| g.premises.iter().all(|p| live.contains(p))),
        };
        if !revoked.contains(id) && ep_ok && sup_ok {
            live.insert(id.to_string());
        }
        if let Some(nxts) = adj.get(id) {
            for &dst in nxts {
                let d = indeg.get_mut(dst).expect("in map");
                *d -= 1;
                if *d == 0 {
                    q.push_back(dst);
                }
            }
        }
    }
    kinds.keys().filter(|id| !live.contains(*id)).cloned().collect()
}

fn add_to(base: &BTreeSet<String>, extra: &[&str]) -> BTreeSet<String> {
    let mut out = base.clone();
    out.extend(extra.iter().map(|s| (*s).to_string()));
    out
}

#[allow(clippy::too_many_arguments)]
fn push_slice(
    out: &mut Vec<SliceAblationRow>,
    slice: &str,
    kinds: &BTreeMap<String, String>,
    rev: &BTreeSet<String>,
    col: &BTreeSet<String>,
    seeds: &BTreeSet<String>,
    g: &[SupportGroupSpec],
    e: &[EdgeSpec],
    cur: &BTreeSet<String>,
    dec: &BTreeSet<String>,
    lineage_ids: &[String],
) {
    let r = ablate_premise_set(kinds, rev, col, seeds, g, e, cur, dec);
    let direct_loss = seeds.iter().filter(|id| !col.contains(*id)).count();
    let combined = add_to(rev, &seeds.iter().map(String::as_str).collect::<Vec<_>>());
    let after = compute_kb_closure(&combined, g, e, cur);
    let intact = lineage_ids.iter().all(|eid| col.contains(eid) || !after.contains(eid));
    out.push(SliceAblationRow {
        slice: slice.into(),
        seeds_count: seeds.len(),
        direct_loss,
        newly_collapsed_non_edge: r.newly_collapsed_non_edge.len(),
        newly_collapsed_edges: r.newly_collapsed_edges.len(),
        lost_decisions: r.lost_decisions,
        hedged_survivors: r.hedged_survivors,
        lineage_records_intact: intact,
    });
}

#[allow(clippy::too_many_arguments)]
fn ablate_studies(conn: &Connection, kinds: &BTreeMap<String, String>, rev: &BTreeSet<String>, col: &BTreeSet<String>, g: &[SupportGroupSpec], e: &[EdgeSpec], cur: &BTreeSet<String>, dec: &BTreeSet<String>, lin: &[String]) -> Result<Vec<SliceAblationRow>, String> {
    let mut out = Vec::new();
    for st in ["X-00", "X-14", "X-30", "X-32", "X-33", "X-35", "X-39", "X-40"] {
        let mut seeds: BTreeSet<String> = load_str_set(conn, "SELECT c.source_id FROM citations c JOIN sources s ON s.id=c.source_id WHERE c.record_id=? AND s.url NOT LIKE 'https://%'", st)?;
        seeds.extend(load_str_set(conn, "SELECT analysis_id FROM analyses WHERE study=?", st)?);
        push_slice(&mut out, st, kinds, rev, col, &seeds, g, e, cur, dec, lin);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn ablate_shards(conn: &Connection, kinds: &BTreeMap<String, String>, rev: &BTreeSet<String>, col: &BTreeSet<String>, g: &[SupportGroupSpec], e: &[EdgeSpec], cur: &BTreeSet<String>, dec: &BTreeSet<String>, lin: &[String]) -> Result<Vec<SliceAblationRow>, String> {
    let mut out = Vec::new();
    for sh in HISTORICAL_SHARDS {
        let seeds = load_str_set(conn, "SELECT id FROM records WHERE origin=? AND kind != 'lineage'", sh)?;
        push_slice(&mut out, sh, kinds, rev, col, &seeds, g, e, cur, dec, lin);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn ablate_epochs(conn: &Connection, kinds: &BTreeMap<String, String>, rev: &BTreeSet<String>, col: &BTreeSet<String>, g: &[SupportGroupSpec], e: &[EdgeSpec], cur: &BTreeSet<String>, dec: &BTreeSet<String>, lin: &[String]) -> Result<Vec<SliceAblationRow>, String> {
    let mut out = Vec::new();
    for (ep, sts) in EPOCH_DEFINITIONS {
        let mut seeds = BTreeSet::new();
        for st in *sts {
            seeds.extend(load_str_set(conn, "SELECT c.source_id FROM citations c JOIN sources s ON s.id=c.source_id WHERE c.record_id=? AND s.url NOT LIKE 'https://%'", st)?);
            seeds.extend(load_str_set(conn, "SELECT analysis_id FROM analyses WHERE study=?", st)?);
        }
        push_slice(&mut out, ep, kinds, rev, col, &seeds, g, e, cur, dec, lin);
    }
    Ok(out)
}

fn load_all_lineage(conn: &Connection) -> Result<Vec<String>, String> {
    conn.prepare("SELECT edge_id FROM epistemic_lineage ORDER BY seq_order")
        .map_err(|e| e.to_string())?
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

fn load_str_set(conn: &Connection, sql: &str, arg: &str) -> Result<BTreeSet<String>, String> {
    conn.prepare(sql).map_err(|e| e.to_string())?.query_map([arg], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<BTreeSet<_>, _>>().map_err(|e| e.to_string())
}
