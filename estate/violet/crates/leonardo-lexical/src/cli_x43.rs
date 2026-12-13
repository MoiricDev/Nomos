//! CLI command `score-x43`: strict terminal-state evaluation and paired comparison across
//! Study X-43 checkpoints (`theta0`, `arm1-verifier-sft`, `arm2-rloo`, and incumbent `x39-15b-full`)
//! using pooled Z3 4.16.0 + Varisat 0.2.2 (`Witness` and `Direct` ablation).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};

use leonardo_lexical::admission::{AdmissionMode, AdmissionStatus, admit_draft_session};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::{BenchmarkCluster, PublicPromptCase, Split, generate_split};
use leonardo_lexical::cir::{domain_smt2, public_smt_vars};
use leonardo_lexical::eval::{PairedComparison, paired_compare};
use leonardo_lexical::x41::eval::{
    X41ArmSummary, X41ClusterScore, score_selection_against_cluster, summarize_arm,
};
use leonardo_lexical::x41::selector::FrozenSelection;
use leonardo_lexical::x41::types::X41SingleArmFile;

#[derive(Deserialize)]
struct DraftsDoc {
    drafts: Vec<FrozenDraft>,
}

#[derive(Serialize)]
struct X43PairEntry {
    challenger: String,
    baseline: String,
    groundable: PairedComparison,
    overall: PairedComparison,
}

#[derive(Serialize)]
struct X43Report {
    schema: String,
    split: Split,
    admission_mode: AdmissionMode,
    deadline_ms: u64,
    arms: Vec<X41ArmSummary>,
    paired_comparisons: Vec<X43PairEntry>,
}

fn load_drafts_any(path: &Path) -> Result<Vec<FrozenDraft>> {
    let raw = fs::read(path).with_context(|| format!("read drafts {}", path.display()))?;
    if let Ok(doc) = serde_json::from_slice::<DraftsDoc>(&raw) {
        return Ok(doc.drafts);
    }
    if let Ok(x41) = serde_json::from_slice::<X41SingleArmFile>(&raw) {
        return Ok(x41
            .cases
            .into_iter()
            .map(|c| FrozenDraft {
                cluster_id: c.cluster_id,
                model_id: x41.model_id.clone(),
                decoding_mode: "constrained".into(),
                raw_output: c.draft.raw_output,
                latency_ms: c.draft.latency_ms,
                prompt_tokens: c.draft.prompt_tokens,
                completion_tokens: c.draft.completion_tokens,
                error: c.draft.error,
                ticks: None,
            })
            .collect());
    }
    bail!("unsupported drafts JSON format in {}", path.display());
}

fn pair_metric(
    ch_name: &str,
    ba_name: &str,
    ch: &[X41ClusterScore],
    ba: &[X41ClusterScore],
) -> X43PairEntry {
    let (mut cg, mut bg, mut ca, mut ba_all) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (c, b) in ch.iter().zip(ba.iter()) {
        assert_eq!(c.cluster_id, b.cluster_id);
        let cv = if c.verified_success { 1.0 } else { 0.0 };
        let bv = if b.verified_success { 1.0 } else { 0.0 };
        ca.push(cv);
        ba_all.push(bv);
        if c.stratum.is_groundable() {
            cg.push(cv);
            bg.push(bv);
        }
    }
    X43PairEntry {
        challenger: ch_name.to_string(),
        baseline: ba_name.to_string(),
        groundable: paired_compare(ch_name, ba_name, "primary_groundable_success", &cg, &bg),
        overall: paired_compare(ch_name, ba_name, "overall_verified_success", &ca, &ba_all),
    }
}

pub fn cmd_score_x43(
    split: Split,
    arm_specs: Vec<String>,
    mode: AdmissionMode,
    deadline_ms: u64,
    out_dir: PathBuf,
) -> Result<()> {
    if arm_specs.is_empty() {
        bail!("provide at least one --arm name=path");
    }
    fs::create_dir_all(&out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let clusters: Vec<BenchmarkCluster> = generate_split(split);
    let public_cases: Vec<PublicPromptCase> = clusters.iter().map(|c| c.to_public()).collect();

    let mut z3 = Z3Session::verify_default(public_smt_vars(), domain_smt2())
        .context("spawning pooled Z3Session for X-43 scoring")?;

    let mut parsed_arms: Vec<(String, PathBuf)> = Vec::new();
    for spec in &arm_specs {
        let (name, path) = spec
            .split_once('=')
            .with_context(|| format!("invalid --arm `{spec}` (expected name=path)"))?;
        parsed_arms.push((name.to_string(), PathBuf::from(path)));
    }

    // Step 1: Admit & freeze selections strictly from PublicPromptCase (before reading gold).
    let mut frozen: Vec<(String, Vec<FrozenSelection>)> = Vec::new();
    for (name, path) in &parsed_arms {
        let drafts = load_drafts_any(path)?;
        let by_id: BTreeMap<String, FrozenDraft> = drafts
            .into_iter()
            .map(|d| (d.cluster_id.clone(), d))
            .collect();
        let mut sels = Vec::with_capacity(public_cases.len());
        for pc in &public_cases {
            let d = by_id
                .get(&pc.cluster_id)
                .with_context(|| format!("arm `{name}` missing cluster_id `{}`", pc.cluster_id))?;
            let adm = admit_draft_session(pc, d, mode, &mut z3);
            let timed_out = adm.status == AdmissionStatus::RejectedTimeoutOrError
                || adm.total_latency_ms > deadline_ms as f64;
            sels.push(FrozenSelection {
                cluster_id: pc.cluster_id.clone(),
                selector_label: name.clone(),
                syntax_valid: adm.syntax_valid,
                admitted: adm.admitted && !timed_out,
                status: adm.status,
                proposal: adm.parsed_proposal,
                selected_class_id: None,
                timed_out,
                total_latency_ms: adm.total_latency_ms,
                detail: adm.detail,
            });
        }
        let fpath = out_dir.join(format!("frozen_{name}_{}.json", mode.as_str()));
        fs::write(&fpath, serde_json::to_string_pretty(&sels)? + "\n")?;
        frozen.push((name.clone(), sels));
    }

    // Step 2: Independent post-freeze scoring against sealed gold via pooled Z3 + Varisat.
    let mut all_scores: Vec<(String, Vec<X41ClusterScore>)> = Vec::new();
    for (name, sels) in &frozen {
        let sc: Vec<X41ClusterScore> = clusters
            .iter()
            .zip(sels.iter())
            .map(|(cl, sel)| score_selection_against_cluster(cl, sel, deadline_ms, &mut z3))
            .collect();
        let spath = out_dir.join(format!("scores_{name}_{}.json", mode.as_str()));
        fs::write(&spath, serde_json::to_string_pretty(&sc)? + "\n")?;
        all_scores.push((name.clone(), sc));
    }

    let base_scores = all_scores.first().map(|(_, s)| s.as_slice());
    let arms: Vec<X41ArmSummary> = all_scores
        .iter()
        .enumerate()
        .map(|(i, (name, sc))| {
            summarize_arm(name, sc, if i == 0 { None } else { base_scores }, None)
        })
        .collect();

    let mut paired_comparisons = Vec::new();
    for i in 0..all_scores.len() {
        for j in 0..all_scores.len() {
            if i == j {
                continue;
            }
            paired_comparisons.push(pair_metric(
                &all_scores[i].0,
                &all_scores[j].0,
                &all_scores[i].1,
                &all_scores[j].1,
            ));
        }
    }

    let report = X43Report {
        schema: "violet-x43-eval-report-v1".into(),
        split,
        admission_mode: mode,
        deadline_ms,
        arms,
        paired_comparisons,
    };
    let raw = serde_json::to_string_pretty(&report)? + "\n";
    let rpath = out_dir.join(format!("x43_report_{}.json", mode.as_str()));
    fs::write(&rpath, &raw)?;
    println!("{raw}");
    Ok(())
}
