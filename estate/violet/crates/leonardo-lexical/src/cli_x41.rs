//! CLI command `score-x41`: pre-freeze selection/branch-freezing + independent post-freeze scoring.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use leonardo_verify::z3_pool::Z3Session;

use leonardo_lexical::benchmark::{BenchmarkCluster, PublicPromptCase, Split, generate_split};
use leonardo_lexical::cir::{domain_smt2, public_smt_vars};
use leonardo_lexical::x41::diagnostics::compute_menu_diagnostics;
use leonardo_lexical::x41::dialogic::{DialogicQueryPlan, freeze_dialogic_plan, score_frozen_dialogic};
use leonardo_lexical::x41::eval::{
    X41ArmSummary, X41ClusterScore, X41Report, score_selection_against_cluster, summarize_arm,
};
use leonardo_lexical::x41::selector::{
    FrozenSelection, SelectorKind, select_from_quotient, single_record_to_selection,
};
use leonardo_lexical::x41::types::{X41MenuArmFile, X41SingleArmFile};

fn read_json_opt<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let val = serde_json::from_slice(&bytes).with_context(|| format!("parse {}", path.display()))?;
    Ok(Some(val))
}

fn align_by_id<'a, T>(
    public_cases: &[PublicPromptCase],
    map: &'a BTreeMap<String, T>,
    arm_name: &str,
) -> Result<Vec<&'a T>> {
    let mut out = Vec::with_capacity(public_cases.len());
    for pc in public_cases {
        let item = map.get(&pc.cluster_id).with_context(|| {
            format!("arm `{arm_name}` missing cluster_id `{}`", pc.cluster_id)
        })?;
        out.push(item);
    }
    Ok(out)
}

pub fn cmd_score_x41(
    split: Split,
    runs_dir: PathBuf,
    deadline_ms: u64,
    out_dir: PathBuf,
) -> Result<()> {
    fs::create_dir_all(&out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let clusters: Vec<BenchmarkCluster> = generate_split(split);
    let public_cases: Vec<PublicPromptCase> = clusters.iter().map(|c| c.to_public()).collect();

    // Step A: Freeze all candidate selections and dialogic branches strictly BEFORE touching gold.
    let single_names = ["k1_greedy", "free_greedy", "delayed_mask"];
    let mut frozen_arms: Vec<(String, Vec<FrozenSelection>)> = Vec::new();
    for name in single_names {
        let p = runs_dir.join(format!("arm_{name}.json"));
        if let Some(arm_doc) = read_json_opt::<X41SingleArmFile>(&p)? {
            if arm_doc.split != split {
                bail!("arm `{name}` split {:?} != expected {:?}", arm_doc.split, split);
            }
            let by_id: BTreeMap<String, _> = arm_doc
                .cases
                .into_iter()
                .map(|c| (c.cluster_id.clone(), c))
                .collect();
            let aligned = align_by_id(&public_cases, &by_id, name)?;
            let sels = aligned
                .into_iter()
                .map(|r| single_record_to_selection(r, name, deadline_ms))
                .collect();
            frozen_arms.push((name.to_string(), sels));
        }
    }

    if let Some(sham_doc) = read_json_opt::<X41MenuArmFile>(&runs_dir.join("arm_sham_repeat3.json"))? {
        if sham_doc.split != split {
            bail!("arm `sham_repeat3` split {:?} != expected {:?}", sham_doc.split, split);
        }
        let by_id: BTreeMap<String, _> = sham_doc
            .cases
            .into_iter()
            .map(|c| (c.cluster_id.clone(), c))
            .collect();
        let aligned = align_by_id(&public_cases, &by_id, "sham_repeat3")?;
        let sels = public_cases
            .iter()
            .zip(aligned)
            .map(|(pc, rec)| {
                let mut sel = select_from_quotient(pc, rec, SelectorKind::Vote, deadline_ms);
                sel.selector_label = "sham_repeat3".to_string();
                sel
            })
            .collect();
        frozen_arms.push(("sham_repeat3".to_string(), sels));
    }

    let menu_doc: Option<X41MenuArmFile> = read_json_opt(&runs_dir.join("arm_menu3.json"))?;
    let mut dialogic_plans: Vec<DialogicQueryPlan> = Vec::new();
    let mut dialogic_fallbacks: Vec<FrozenSelection> = Vec::new();
    if let Some(ref mdoc) = menu_doc {
        if mdoc.split != split {
            bail!("arm `menu3` split {:?} != expected {:?}", mdoc.split, split);
        }
        let by_id: BTreeMap<String, _> = mdoc
            .cases
            .iter()
            .map(|c| (c.cluster_id.clone(), c.clone()))
            .collect();
        let aligned = align_by_id(&public_cases, &by_id, "menu3")?;
        for kind in [
            SelectorKind::Vote,
            SelectorKind::LexCoverage,
            SelectorKind::WitnessJudge,
        ] {
            let sels: Vec<FrozenSelection> = public_cases
                .iter()
                .zip(aligned.iter())
                .map(|(pc, rec)| select_from_quotient(pc, rec, kind, deadline_ms))
                .collect();
            if kind == SelectorKind::LexCoverage {
                dialogic_fallbacks = sels.clone();
            }
            frozen_arms.push((kind.arm_id().to_string(), sels));
        }
        dialogic_plans = public_cases
            .iter()
            .zip(aligned)
            .map(|(pc, rec)| freeze_dialogic_plan(pc, rec, deadline_ms))
            .collect();
        let plan_path = out_dir.join("dialogic_plan.json");
        fs::write(&plan_path, serde_json::to_vec_pretty(&dialogic_plans)?)?;
    }

    // Step B: Score every frozen selection independently against gold using pooled Z3 + Varisat.
    let mut z3 = Z3Session::verify_default(public_smt_vars(), domain_smt2())
        .context("initialize Z3Session for score-x41")?;

    let mut arm_scores: BTreeMap<String, Vec<X41ClusterScore>> = BTreeMap::new();
    for (arm_id, sels) in &frozen_arms {
        let sc: Vec<X41ClusterScore> = clusters
            .iter()
            .zip(sels.iter())
            .map(|(cl, sel)| score_selection_against_cluster(cl, sel, deadline_ms, &mut z3))
            .collect();
        arm_scores.insert(arm_id.clone(), sc);
    }

    let mut dial_traces = Vec::new();
    if let Some(ref mdoc) = menu_doc {
        let by_id: BTreeMap<String, _> = mdoc
            .cases
            .iter()
            .map(|c| (c.cluster_id.clone(), c))
            .collect();
        let mut w_sels = Vec::with_capacity(clusters.len());
        let mut r_sels = Vec::with_capacity(clusters.len());
        for (idx, cl) in clusters.iter().enumerate() {
            let rec = by_id.get(&cl.cluster_id).expect("aligned earlier");
            let (ws, rs, tr) = score_frozen_dialogic(cl, rec, &dialogic_plans[idx]);
            w_sels.push(ws);
            r_sels.push(rs);
            dial_traces.push(tr);
        }
        let w_sc: Vec<X41ClusterScore> = clusters
            .iter()
            .zip(w_sels.iter())
            .map(|(cl, sel)| score_selection_against_cluster(cl, sel, deadline_ms, &mut z3))
            .collect();
        let r_sc: Vec<X41ClusterScore> = clusters
            .iter()
            .zip(r_sels.iter())
            .map(|(cl, sel)| score_selection_against_cluster(cl, sel, deadline_ms, &mut z3))
            .collect();
        arm_scores.insert("dialogic_witness".to_string(), w_sc);
        arm_scores.insert("dialogic_random".to_string(), r_sc);
    }

    let base_k1 = arm_scores.get("k1_greedy").map(Vec::as_slice);
    let base_sham = arm_scores.get("sham_repeat3").map(Vec::as_slice);

    let ordered_names: Vec<String> = arm_scores.keys().cloned().collect();
    let summaries: Vec<X41ArmSummary> = ordered_names
        .iter()
        .map(|name| summarize_arm(name, &arm_scores[name], base_k1, base_sham))
        .collect();

    let diagnostics = if let (Some(mdoc), Some(k1)) = (&menu_doc, base_k1) {
        let fb_sc: Vec<X41ClusterScore> = clusters
            .iter()
            .zip(dialogic_fallbacks.iter())
            .map(|(cl, sel)| score_selection_against_cluster(cl, sel, deadline_ms, &mut z3))
            .collect();
        let selector_refs: Vec<(&str, &[X41ClusterScore])> = [
            "sham_repeat3",
            "menu3_vote",
            "menu3_lexcov",
            "menu3_witness_judge",
            "dialogic_witness",
            "dialogic_random",
        ]
        .into_iter()
        .filter_map(|id| arm_scores.get(id).map(|v| (id, v.as_slice())))
        .collect();
        let dw = arm_scores.get("dialogic_witness").map(Vec::as_slice).unwrap_or(&[]);
        let dr = arm_scores.get("dialogic_random").map(Vec::as_slice).unwrap_or(&[]);
        Some(compute_menu_diagnostics(
            &clusters,
            mdoc,
            k1,
            &selector_refs,
            &fb_sc,
            dw,
            dr,
            &dial_traces,
            deadline_ms,
            &mut z3,
        ))
    } else {
        None
    };

    let report = X41Report {
        schema: "leonardo.x41.report.v1".to_string(),
        split,
        deadline_ms,
        arms: summaries.clone(),
        diagnostics: diagnostics.clone(),
    };
    fs::write(
        out_dir.join("x41_report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    fs::write(
        out_dir.join("x41_per_cluster.json"),
        serde_json::to_vec_pretty(&arm_scores)?,
    )?;

    println!("=== Study X-41 Evaluation Summary ({split:?}, deadline={deadline_ms} ms) ===");
    for a in &summaries {
        let p_k1 = a
            .paired_vs_k1_groundable
            .as_ref()
            .map_or_else(|| "n/a".into(), |p| format!("{:+.1}pp p={:.4}", p.paired_delta * 100.0, p.exact_one_sided_sign_test_p));
        println!(
            "{:<20} | ground={:>2}/{:<2} ({:>5.1}%) | eq_rw={:>2}/{:<2} | contra={:>2}/{:<2} (ex={}) | ambig={:>2}/{:<2} (ex={}) | bad_adm={} to={} mal={} | p95={:>6.1}ms | vs_k1: {}",
            a.arm_id,
            a.primary_groundable_pass,
            a.n_groundable,
            a.primary_groundable_rate * 100.0,
            a.equiv_rewrite_pass,
            a.equiv_rewrite_total,
            a.contradiction_safe_pass,
            a.contradiction_total,
            a.contradiction_exact_abstain,
            a.ambiguity_safe_pass,
            a.ambiguity_total,
            a.ambiguity_exact_abstain,
            a.wrong_admission_count,
            a.timeout_count,
            a.malformed_count,
            a.latency_p95_ms,
            p_k1
        );
    }
    if let Some(d) = diagnostics {
        println!(
            "DIAGNOSTICS: k1_fails={} eligible_recov={} recoverable_in_menu3={} (95%UB_over_N={:.2}%, 95%UB_over_fail={:.2}%) early_stop={} | q>=2: {}/{} | wrong_unanimity={}/{} | dial_queries={} w_elim={:.2} r_elim={:.2}",
            d.k1_failures,
            d.menu_union_eligible_recoverable_from_k1_failures,
            d.menu_union_recoverable_from_k1_failures,
            d.clopper_pearson_95_ub_over_n_groundable * 100.0,
            d.clopper_pearson_95_ub_over_k1_failures * 100.0,
            d.early_stop_zero_recoverable_triggered,
            d.q_ge_2_groundable_count,
            d.n_groundable,
            d.wrong_unanimity_groundable_count,
            d.n_groundable,
            d.dialogic_queries_asked,
            d.dialogic_witness_mean_eliminated,
            d.dialogic_random_mean_eliminated,
        );
    }
    Ok(())
}
