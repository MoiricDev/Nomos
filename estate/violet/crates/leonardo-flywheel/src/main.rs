//! CLI entry point for pure-Rust Study X-37 (`leonardo-flywheel`).
#![forbid(unsafe_code)]

mod cli_x50;

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "leonardo-flywheel",
    about = "Pure-Rust Study X-37..X-45 Flywheel trainer, WSP engine, and bounded GPU slot runner"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Calibrate, freeze, run, and independently score Study X-50 Phase 0.
    #[command(subcommand)]
    X50(cli_x50::X50Cmd),
    /// Execute one preregistered GPU slot (`x45-study-*`, `x44-study-*`, `x44-screen-*`, etc.).
    RunSlot { slot: String, out_dir: PathBuf },
    /// Run pure-Rust Candle CUDA LoRA training directly on a verified train_flywheel.json.
    TrainLora {
        #[arg(long)]
        flywheel: PathBuf,
        #[arg(long)]
        expected_sha: String,
        #[arg(long)]
        merged_dir: PathBuf,
        #[arg(long)]
        receipt: PathBuf,
    },
    /// Profile weight deltas, top-8 SVD spectrum, and 32-weight Q8_0 inflation across checkpoints.
    WspProfile {
        #[arg(long)]
        base: PathBuf,
        #[arg(long)]
        tuned: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Apply deterministic pure-Rust Q8_0-aware WSP subspace/clamp operator to produce BF16 weights.
    WspApply {
        #[arg(long)]
        base: PathBuf,
        #[arg(long)]
        tuned: PathBuf,
        #[arg(long)]
        recipe: PathBuf,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Fail-closed audit of BF16 weights vs Stage-1 parent `W_stage1`, donor SHA-256, Q8_0 metrics, and reconstruction error.
    WspAudit {
        #[arg(long)]
        base_merged: PathBuf,
        #[arg(long)]
        stage1_merged: Option<PathBuf>,
        #[arg(long)]
        wsp_merged: PathBuf,
        #[arg(long)]
        base_uqff: PathBuf,
        #[arg(long)]
        wsp_uqff: PathBuf,
        #[arg(long)]
        donor_sha256: Option<String>,
        #[arg(long)]
        max_inflation: f64,
        #[arg(long)]
        min_retention: f64,
        #[arg(long)]
        out: PathBuf,
    },
    /// Execute a manifest-driven X-46 evaluation ladder (`MistralUqff`, `BarbCandleCli`, `BarbBurnNative`).
    RunEvalLadder {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        out_dir: PathBuf,
        #[arg(long)]
        only_rung: Option<String>,
        #[arg(long)]
        nomination: Option<PathBuf>,
        #[arg(long)]
        report_run: bool,
    },
    /// Score frozen X-46 ladder drafts (`direct_dnf`, `compact_sir`, `h46a`, `legacy_confirm`, `sansio_*`).
    ScoreX46Ladder {
        #[arg(long)]
        runs_dir: PathBuf,
        #[arg(long, value_enum)]
        split: leonardo_flywheel::eval_ladder_score::X46ScoreSplit,
        #[arg(long, default_value_t = 2500)]
        deadline_ms: u64,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Run 100k-trajectory Monte Carlo FWER/power calibration for Study X-47 mid-Phase-2 & P3 gates.
    SimulateX47Gates {
        #[arg(long, default_value_t = 100_000)]
        trajectories: usize,
        #[arg(
            long,
            default_value = "/data/violet/x46b-runs/gate_simulation_receipt.json"
        )]
        out: PathBuf,
    },
    /// Evaluate Study X-47 fixed-sequence gates P0 -> P1 -> P2 -> P3 -> P4 -> P5.
    ScoreX47Cascade {
        #[arg(long)]
        config: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Run custody-isolated HLE text-only candidate prediction via `barb-infer --metron-stdio`.
    HleSolve {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        barb_bin: PathBuf,
        #[arg(long, default_value = "auto")]
        backend: String,
        #[arg(long, default_value = "blade")]
        accelerator: String,
        #[arg(long)]
        modernbert_dir: Option<PathBuf>,
        #[arg(long)]
        qwen_dir: Option<PathBuf>,
        #[arg(long)]
        checkpoint: Option<PathBuf>,
        #[arg(long, default_value_t = 8)]
        deliberation_steps: usize,
        #[arg(long, default_value_t = 64)]
        max_tokens: usize,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Independently grade frozen HLE predictions against separated text-only solutions.
    HleGrade {
        #[arg(long)]
        predictions: PathBuf,
        #[arg(long)]
        solutions: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::X50(cmd) => cli_x50::execute(cmd),
        Cmd::RunSlot { slot, out_dir } => leonardo_flywheel::runner::run_slot(&slot, &out_dir),
        Cmd::TrainLora {
            flywheel,
            expected_sha,
            merged_dir,
            receipt,
        } => {
            let tr = leonardo_flywheel::train::run_train_lora(
                &flywheel,
                &expected_sha,
                &merged_dir,
                &receipt,
            )?;
            println!("{}", serde_json::to_string_pretty(&tr)?);
            Ok(())
        }
        Cmd::WspProfile { base, tuned, out } => {
            let rpt = leonardo_flywheel::wsp::profile::run_wsp_profile(&base, &tuned, &out)?;
            println!("{}", serde_json::to_string_pretty(&rpt)?);
            Ok(())
        }
        Cmd::WspApply {
            base,
            tuned,
            recipe,
            out_dir,
        } => {
            let rcpt =
                leonardo_flywheel::wsp::operator::run_wsp_apply(&base, &tuned, &recipe, &out_dir)?;
            println!("{}", serde_json::to_string_pretty(&rcpt)?);
            Ok(())
        }
        Cmd::WspAudit {
            base_merged,
            stage1_merged,
            wsp_merged,
            base_uqff,
            wsp_uqff,
            donor_sha256,
            max_inflation,
            min_retention,
            out,
        } => {
            let rpt = leonardo_flywheel::wsp::audit::run_wsp_audit_stage1(
                &base_merged,
                stage1_merged.as_deref(),
                &wsp_merged,
                &base_uqff,
                &wsp_uqff,
                donor_sha256.as_deref(),
                max_inflation,
                min_retention,
                &out,
            )?;
            println!("AUDIT_PASSED={}", rpt.passed);
            println!("{}", serde_json::to_string_pretty(&rpt)?);
            if !rpt.passed {
                bail!("wsp-audit failed: {}", rpt.reasons.join("; "));
            }
            Ok(())
        }
        Cmd::RunEvalLadder {
            manifest,
            out_dir,
            only_rung,
            nomination,
            report_run,
        } => {
            let rcpt = leonardo_flywheel::eval_ladder::run_eval_ladder(
                &manifest,
                &out_dir,
                only_rung.as_deref(),
                nomination.as_deref(),
                report_run,
            )?;
            println!("{}", serde_json::to_string_pretty(&rcpt)?);
            Ok(())
        }
        Cmd::ScoreX46Ladder {
            runs_dir,
            split,
            deadline_ms,
            out_dir,
        } => {
            let rpt = leonardo_flywheel::eval_ladder_score::score_x46_ladder(
                &runs_dir,
                split,
                deadline_ms,
                &out_dir,
            )?;
            println!("{}", serde_json::to_string_pretty(&rpt)?);
            Ok(())
        }
        Cmd::SimulateX47Gates { trajectories, out } => {
            let rec =
                leonardo_flywheel::x47_gate_sim::run_gate_simulation(trajectories, Some(&out))?;
            println!("{}", serde_json::to_string_pretty(&rec)?);
            Ok(())
        }
        Cmd::ScoreX47Cascade { config, out } => {
            let cfg: leonardo_flywheel::x47_eval_gates::X47CascadeConfig =
                serde_json::from_str(&std::fs::read_to_string(&config)?)?;
            let rep = leonardo_flywheel::x47_eval_gates::evaluate_x47_cascade(&cfg, &out)?;
            println!("{}", serde_json::to_string_pretty(&rep)?);
            Ok(())
        }
        Cmd::HleSolve {
            input,
            barb_bin,
            backend,
            accelerator,
            modernbert_dir,
            qwen_dir,
            checkpoint,
            deliberation_steps,
            max_tokens,
            limit,
            out,
        } => {
            let preds = leonardo_flywheel::hle_eval::run_hle_solve(
                &input,
                &barb_bin,
                &backend,
                &accelerator,
                modernbert_dir.as_deref(),
                qwen_dir.as_deref(),
                checkpoint.as_deref(),
                deliberation_steps,
                max_tokens,
                limit,
                &out,
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "predicted": preds.len(),
                    "out": out.display().to_string(),
                }))?
            );
            Ok(())
        }
        Cmd::HleGrade {
            predictions,
            solutions,
            out,
        } => {
            let rep = leonardo_flywheel::hle_eval::run_hle_grade(&predictions, &solutions, &out)?;
            println!("{}", serde_json::to_string_pretty(&rep)?);
            Ok(())
        }
    }
}
