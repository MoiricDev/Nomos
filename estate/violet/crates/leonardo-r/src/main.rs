//! Study X-38 staged CLI runner (`train` -> `eval-dev` -> `eval-confirm` -> `report`).
#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use leonardo_r::dataset::{
    X38Cluster, cohort_digest_hex, generate_confirm_cohort, generate_dev_cohort,
    generate_train_cohort,
};
use leonardo_r::eval::{CURVE_DEADLINES_MS, CohortSummary, PRIMARY_DEADLINES_MS, evaluate_cohort};
use leonardo_r::models::{GnnMlpRanker, LinearRanker};
use leonardo_r::report::{
    ConfirmNomination, X38Report, evaluate_gate, inspect_receipt, render_markdown, select_dev_nominee,
};
use leonardo_r::sha256::sha256_hex;
use leonardo_r::stats::utc_now_iso8601;
use leonardo_r::train::{
    TRAIN_LABEL_CUTOFF_MS, TrainLabelSummary, collect_train_examples, fit_gnn_mlp_ranker,
    fit_linear_ranker,
};

const SHAM_SEED_DEV: u64 = 0x54A3_3801;
const SHAM_SEED_CONFIRM: u64 = 0x54A3_3802;
const GNN_INIT_SEED: u64 = 0x38A1_0016;

fn main() {
    if let Err(err) = run_cli() {
        eprintln!("leonardo-r error: {err}");
        std::process::exit(1);
    }
}

fn run_cli() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        return Err("usage: leonardo-r <train|eval-dev|eval-confirm|report> [--runs-dir DIR] [--out-dir DIR] [--smoke]".into());
    }
    let cmd = args[1].as_str();
    let mut runs_dir = PathBuf::from("/data/violet/x38-runs");
    let mut out_dir = PathBuf::from("experiments/X-38");
    let mut smoke = false;

    let mut i = 2usize;
    while i < args.len() {
        match args[i].as_str() {
            "--runs-dir" => {
                i += 1;
                runs_dir = PathBuf::from(args.get(i).ok_or("missing --runs-dir value")?);
            }
            "--out-dir" => {
                i += 1;
                out_dir = PathBuf::from(args.get(i).ok_or("missing --out-dir value")?);
            }
            "--smoke" => smoke = true,
            other => return Err(format!("unknown argument: {other}")),
        }
        i += 1;
    }

    fs::create_dir_all(&runs_dir).map_err(|e| format!("create runs_dir: {e}"))?;
    match cmd {
        "train" => cmd_train(&runs_dir, smoke),
        "eval-dev" => cmd_eval_dev(&runs_dir, smoke),
        "eval-confirm" => cmd_eval_confirm(&runs_dir, smoke),
        "report" => cmd_report(&runs_dir, &out_dir),
        other => Err(format!("unknown subcommand: {other}")),
    }
}

fn maybe_smoke(clusters: Vec<X38Cluster>, smoke: bool) -> Vec<X38Cluster> {
    if !smoke {
        return clusters;
    }
    clusters.into_iter().filter(|c| (c.cluster_id % 16) < 4).collect()
}

fn write_json<T: serde::Serialize>(path: &Path, val: &T) -> Result<String, String> {
    let bytes = serde_json::to_vec_pretty(val).map_err(|e| e.to_string())?;
    fs::write(path, &bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(sha256_hex(&bytes))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<(T, String), String> {
    let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let sha = sha256_hex(&bytes);
    let val = serde_json::from_slice(&bytes).map_err(|e| format!("parse {}: {e}", path.display()))?;
    Ok((val, sha))
}

fn cmd_train(runs_dir: &Path, smoke: bool) -> Result<(), String> {
    let train = maybe_smoke(generate_train_cohort(), smoke);
    let train_sha = cohort_digest_hex(&train);
    let (examples, summary) = collect_train_examples(&train, TRAIN_LABEL_CUTOFF_MS);
    let linear = fit_linear_ranker(&examples, 1e-2, 0.05, 400);
    let gnn = fit_gnn_mlp_ranker(&examples, 1e-2, 0.03, 500, GNN_INIT_SEED);

    let lin_sha = write_json(&runs_dir.join("r_linear_weights.json"), &linear)?;
    let gnn_sha = write_json(&runs_dir.join("r_gnn_mlp_weights.json"), &gnn)?;
    write_json(&runs_dir.join("train_examples.json"), &examples)?;
    write_json(&runs_dir.join("train_summary.json"), &summary)?;
    fs::write(runs_dir.join("train_cohort.sha256"), format!("{train_sha}\n"))
        .map_err(|e| e.to_string())?;

    println!(
        "X-38 train complete: n={} pairs={} regressions={} lin_loss={:.4} gnn_loss={:.4} lin_sha={lin_sha} gnn_sha={gnn_sha}",
        summary.n_clusters, summary.total_pairs, summary.soundness_regressions,
        linear.train_loss_final, gnn.train_loss_final
    );
    Ok(())
}

fn cmd_eval_dev(runs_dir: &Path, smoke: bool) -> Result<(), String> {
    let lin_path = runs_dir.join("r_linear_weights.json");
    let gnn_path = runs_dir.join("r_gnn_mlp_weights.json");
    let (linear, lin_sha): (LinearRanker, String) = read_json(&lin_path)?;
    let (gnn, gnn_sha): (GnnMlpRanker, String) = read_json(&gnn_path)?;
    let train_sha = fs::read_to_string(runs_dir.join("train_cohort.sha256"))
        .map_err(|e| format!("read train_cohort.sha256: {e}"))?
        .trim()
        .to_string();

    let dev = maybe_smoke(generate_dev_cohort(), smoke);
    let (summary, raw) = evaluate_cohort(&dev, &linear, &gnn, true, SHAM_SEED_DEV);
    write_json(&runs_dir.join("dev_summary.json"), &summary)?;
    write_json(&runs_dir.join("dev_raw_trials.json"), &raw)?;

    let (nom_arm, runner_up) = select_dev_nominee(&summary);
    let (nom_path, nom_sha) = if nom_arm == "R-gnn-mlp" {
        (gnn_path.display().to_string(), gnn_sha.clone())
    } else {
        (lin_path.display().to_string(), lin_sha.clone())
    };
    let nomination = ConfirmNomination {
        study: "X-38".into(),
        frozen_at_utc: utc_now_iso8601(),
        rule: "dev 250ms primary -> 500ms tiebreak -> lower p95 overhead -> R-gnn-mlp".into(),
        nominated_arm: nom_arm.into(),
        nominated_weights_path: nom_path,
        nominated_weights_sha256: nom_sha,
        r_linear_weights_sha256: lin_sha,
        r_gnn_mlp_weights_sha256: gnn_sha,
        train_cohort_sha256: train_sha,
        dev_cohort_sha256: summary.cohort_sha256.clone(),
        dev_250_rate: summary.curve_rates[&250][nom_arm],
        dev_500_rate: summary.curve_rates[&500][nom_arm],
        dev_p95_overhead_ms: summary.overhead_by_arm[nom_arm].p95_ms,
        runner_up_arm: runner_up.into(),
        runner_up_250_rate: summary.curve_rates[&250][runner_up],
        runner_up_500_rate: summary.curve_rates[&500][runner_up],
    };
    let nom_file_sha = write_json(&runs_dir.join("confirm_nomination.json"), &nomination)?;
    println!(
        "X-38 dev complete: nominated={nom_arm} (250ms={:.4}, 500ms={:.4}, p95={:.4}ms), H-bcp=({:.4}/{:.4}), confirm_nomination.json sha256={nom_file_sha}",
        nomination.dev_250_rate, nomination.dev_500_rate, nomination.dev_p95_overhead_ms,
        summary.curve_rates[&250]["H-bcp"], summary.curve_rates[&500]["H-bcp"]
    );
    Ok(())
}

fn cmd_eval_confirm(runs_dir: &Path, smoke: bool) -> Result<(), String> {
    let (nomination, _): (ConfirmNomination, String) =
        read_json(&runs_dir.join("confirm_nomination.json"))?;
    let (linear, lin_sha): (LinearRanker, String) =
        read_json(&runs_dir.join("r_linear_weights.json"))?;
    let (gnn, gnn_sha): (GnnMlpRanker, String) =
        read_json(&runs_dir.join("r_gnn_mlp_weights.json"))?;

    if lin_sha != nomination.r_linear_weights_sha256 {
        return Err("r_linear_weights.json SHA-256 disagrees with confirm_nomination.json".into());
    }
    if gnn_sha != nomination.r_gnn_mlp_weights_sha256 {
        return Err("r_gnn_mlp_weights.json SHA-256 disagrees with confirm_nomination.json".into());
    }
    let sham_uses_gnn = nomination.nominated_arm == "R-gnn-mlp";
    let confirm = maybe_smoke(generate_confirm_cohort(), smoke);
    let (summary, raw) = evaluate_cohort(&confirm, &linear, &gnn, sham_uses_gnn, SHAM_SEED_CONFIRM);
    let sum_sha = write_json(&runs_dir.join("confirm_summary.json"), &summary)?;
    write_json(&runs_dir.join("confirm_raw_trials.json"), &raw)?;

    let verdict = evaluate_gate(&nomination, &summary);
    println!(
        "X-38 confirm complete: nominated={} (250ms={:.4}, 500ms={:.4}), H-bcp=({:.4}/{:.4}), decision={} (confirm_summary sha256={sum_sha})",
        nomination.nominated_arm,
        summary.curve_rates[&250][&nomination.nominated_arm],
        summary.curve_rates[&500][&nomination.nominated_arm],
        summary.curve_rates[&250]["H-bcp"],
        summary.curve_rates[&500]["H-bcp"],
        verdict.decision
    );
    Ok(())
}

fn cmd_report(runs_dir: &Path, out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create out_dir: {e}"))?;
    let (train_summary, _): (TrainLabelSummary, String) =
        read_json(&runs_dir.join("train_summary.json"))?;
    let (nomination, _): (ConfirmNomination, String) =
        read_json(&runs_dir.join("confirm_nomination.json"))?;
    let (dev, _): (CohortSummary, String) = read_json(&runs_dir.join("dev_summary.json"))?;
    let (confirm, _): (CohortSummary, String) = read_json(&runs_dir.join("confirm_summary.json"))?;
    let verdict = evaluate_gate(&nomination, &confirm);

    let mut receipts = Vec::new();
    for (stage, fname) in [
        ("train", "x38-train-worker.json"),
        ("eval-dev", "x38-dev-worker.json"),
        ("eval-confirm", "x38-confirm-worker.json"),
    ] {
        let p = runs_dir.join(fname);
        if p.exists() {
            receipts.push(inspect_receipt(stage, &p)?);
        }
    }

    let report = X38Report {
        study: "X-38".into(),
        git_head: read_git_head(),
        primary_deadlines_ms: PRIMARY_DEADLINES_MS,
        curve_deadlines_ms: CURVE_DEADLINES_MS,
        train_summary,
        nomination,
        dev,
        confirm,
        verdict,
        receipts,
    };

    let json_path = out_dir.join("result.json");
    let json_sha = write_json(&json_path, &report)?;
    let md = render_markdown(&report, &json_sha);
    fs::write(out_dir.join("result.md"), md).map_err(|e| format!("write result.md: {e}"))?;
    println!("X-38 report written: decision={} result.json sha256={json_sha}", report.verdict.decision);
    Ok(())
}

fn read_git_head() -> String {
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}
