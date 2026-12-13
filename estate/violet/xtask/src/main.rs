//! Workspace boundary verifier, host hardware probe, KB/storage pass-throughs, and Study X-34 runner.

mod atlas;
mod boundaries;
mod colab_build;
mod kb_audit;
mod probe;
mod x34_arms;
mod x34_eval;
mod x34_gen;
mod x34_learn;
mod x34_report;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(name = "xtask", about = "Leonardo & Violet workspace automation")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum HostTarget {
    All,
    Blade,
    G15,
}

#[derive(Subcommand)]
enum Cmd {
    /// Verify leonardo-core tree purity, <=350 LOC/file limits, and offline historical Cargo.tomls.
    VerifyBoundaries,
    /// Run non-blocking (<2s) dual-host hardware probe on blade and/or g15-01.
    #[command(alias = "hardware-probe")]
    Probe {
        #[arg(long, value_enum, default_value_t = HostTarget::All)]
        host: HostTarget,
        #[arg(long)]
        json: bool,
    },
    /// Build (and optionally serve) the Violet + Obsidian Knowledge HTML Atlas in pure Rust.
    Atlas {
        #[arg(long, default_value = "knowledge/violet.sqlite3")]
        db: PathBuf,
        #[arg(long, default_value = "../knowledge")]
        vault: PathBuf,
        #[arg(long, default_value = "/data/violet/atlas/index.html")]
        output: PathBuf,
        #[arg(long)]
        serve: bool,
        #[arg(long, default_value_t = 8742)]
        port: u16,
    },
    /// Pass through commands to ./workflow/kb.
    Kb {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Pass through commands to ./workflow/storage.
    Storage {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Run Study X-34 CPU Oracle Search-Headroom Screen.
    X34 {
        #[arg(long, default_value = "experiments/X-34")]
        out_dir: PathBuf,
        #[arg(long, default_value = "/data/violet/x34-runs")]
        runs_dir: PathBuf,
        #[arg(long)]
        smoke: bool,
    },
    /// Cross-build a Colab Ubuntu 24.04 CUDA 13.0 binary locally via rootless `youki` (0 CU) + ELF ABI gate.
    ColabBuild {
        #[arg(long, default_value = "leonardo-colab-train")]
        package: String,
        #[arg(long, default_value = "cuda")]
        features: String,
        #[arg(long, default_value = "89")]
        compute_cap: String,
        #[arg(long)]
        bundle: Option<PathBuf>,
        #[arg(
            long,
            default_value = "/data/violet/x39-runs/bin/leonardo-colab-train-sm89"
        )]
        out: PathBuf,
        #[arg(long)]
        jobs: Option<usize>,
    },
    /// Run pure-Rust KB epistemic audit, structural/counterfactual ablations, & contract replay.
    KbAudit {
        #[arg(long, default_value = "knowledge/violet.sqlite3")]
        db: PathBuf,
        #[arg(
            long,
            default_value = "/data/violet/audit-fixtures/violet-baseline-442bd025.sqlite3"
        )]
        baseline_db: PathBuf,
        #[arg(long, default_value = "experiments/X-40/kb-ablation-audit.md")]
        md_out: PathBuf,
        #[arg(long, default_value = "experiments/X-40/kb-ablation-audit.json")]
        json_out: PathBuf,
        #[arg(long)]
        check: bool,
        #[arg(long)]
        seal_provenance: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let res = match cli.cmd {
        Cmd::VerifyBoundaries => boundaries::run(),
        Cmd::Probe { host, json } => {
            let target = match host {
                HostTarget::All => "all",
                HostTarget::Blade => "blade",
                HostTarget::G15 => "g15",
            };
            probe::run(target, json)
        }
        Cmd::Atlas {
            db,
            vault,
            output,
            serve,
            port,
        } => atlas::run(&db, &vault, &output, serve, port),
        Cmd::Kb { args } => passthrough("workflow/kb", &args),
        Cmd::Storage { args } => passthrough("workflow/storage", &args),
        Cmd::X34 {
            out_dir,
            runs_dir,
            smoke,
        } => x34_eval::run(&out_dir, &runs_dir, smoke),
        Cmd::ColabBuild {
            package,
            features,
            compute_cap,
            bundle,
            out,
            jobs,
        } => colab_build::run(
            &package,
            &features,
            &compute_cap,
            bundle.as_deref(),
            &out,
            jobs,
        ),
        Cmd::KbAudit {
            db,
            baseline_db,
            md_out,
            json_out,
            check,
            seal_provenance,
        } => kb_audit::run(
            &db,
            &baseline_db,
            &md_out,
            &json_out,
            check,
            seal_provenance,
        ),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("xtask error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn passthrough(rel: &str, args: &[String]) -> Result<(), String> {
    let script = boundaries::repo_root()?.join(rel);
    if !script.is_file() {
        return Err(format!(
            "workflow helper '{}' does not exist yet on disk",
            script.display()
        ));
    }
    let status = Command::new(&script)
        .args(args)
        .status()
        .map_err(|e| format!("failed to execute {}: {e}", script.display()))?;
    if !status.success() {
        return Err(format!("{} exited with {status}", script.display()));
    }
    Ok(())
}
