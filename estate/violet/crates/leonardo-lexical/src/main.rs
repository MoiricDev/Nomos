//! CLI entry point for Study X-35 / X-37 (`leonardo-lexical`).
#![forbid(unsafe_code)]

mod cli_ops;
mod cli_x37;
mod cli_x41;
mod cli_x43;
mod cli_x44;
mod cli_x44_study;
mod cli_x45;
mod cli_x46;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use leonardo_lexical::admission::AdmissionMode;
use leonardo_lexical::benchmark::Split;

#[derive(Clone, Copy, ValueEnum)]
enum CliSplit {
    Train,
    Dev,
    Confirm,
    X41Dev,
    X41Confirm,
}

impl From<CliSplit> for Split {
    fn from(v: CliSplit) -> Self {
        match v {
            CliSplit::Train => Split::Train,
            CliSplit::Dev => Split::Dev,
            CliSplit::Confirm => Split::Confirm,
            CliSplit::X41Dev => Split::X41Dev,
            CliSplit::X41Confirm => Split::X41Confirm,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum CliAdmissionMode {
    Direct,
    Witness,
}

impl From<CliAdmissionMode> for AdmissionMode {
    fn from(v: CliAdmissionMode) -> Self {
        match v {
            CliAdmissionMode::Direct => AdmissionMode::Direct,
            CliAdmissionMode::Witness => AdmissionMode::Witness,
        }
    }
}

#[derive(Parser)]
#[command(
    name = "leonardo-lexical",
    about = "Study X-35 Source-to-CIR Grounding harness"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Export strictly public prompt payloads (NO gold keys, NO strata) plus JSON Schema for inference.
    ExportPrompts {
        #[arg(long, value_enum)]
        split: CliSplit,
        #[arg(long)]
        out: PathBuf,
    },
    /// Verify real LLGuidance 1.9.1 tokenizer-to-grammar-mask parity across all staged model manifests.
    VerifyParity {
        #[arg(long, default_value = "models/manifests")]
        manifests_dir: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Run deterministic `B0-lexical` baseline and write frozen drafts.
    RunB0 {
        #[arg(long, value_enum)]
        split: CliSplit,
        #[arg(long)]
        out: PathBuf,
    },
    /// Apply runtime admission gate (`direct` or `witness`) to frozen drafts, freeze decisions,
    /// then run independent post-freeze semantic scoring with Z3 + Varisat.
    #[command(alias = "score-drafts")]
    AdmitAndScore {
        #[arg(long, value_enum)]
        split: CliSplit,
        #[arg(long)]
        drafts: PathBuf,
        #[arg(long, value_enum)]
        mode: CliAdmissionMode,
        #[arg(long, default_value_t = 10_000)]
        deadline_ms: u64,
        #[arg(long)]
        out_admissions: PathBuf,
        #[arg(long)]
        out_eval: PathBuf,
    },
    /// Export strictly disjoint `Split::Train` (`N = 512`) Contrastive `(Accept, ViolationReport)` flywheel dataset.
    ExportTrainFlywheel {
        #[arg(long)]
        out: PathBuf,
    },
    /// Export Study X-39 paraphrase-diverse `Split::Train` v2 (`N = 1,024`) Contrastive Flywheel dataset.
    ExportTrainFlywheelV2 {
        #[arg(long)]
        out: PathBuf,
    },
    /// Export Study X-43 compositional + replay `Split::Train` v3 (`N = 1,536`) dataset.
    ExportTrainFlywheelV3 {
        #[arg(long)]
        out: PathBuf,
    },
    /// Run the live Z3 + Varisat Separating-Witness gate on one public prompt + candidate draft (or JSONL stream).
    GateCheckSingle {
        #[arg(long)]
        request_json: Option<PathBuf>,
        #[arg(long)]
        jsonl: bool,
    },
    /// Compute paired cluster-mean delta, 95% bootstrap CI, and exact one-sided sign-test p-value.
    Compare {
        #[arg(long)]
        challenger: PathBuf,
        #[arg(long)]
        baseline: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Score frozen Study X-41 single-shot, quotient-menu, and branch-frozen dialogic runs.
    ScoreX41 {
        #[arg(long, value_enum)]
        split: CliSplit,
        #[arg(long)]
        runs_dir: PathBuf,
        #[arg(long, default_value_t = 2_500)]
        deadline_ms: u64,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Score and compare Study X-43 checkpoints under strict terminal-state Z3 + Varisat evaluation.
    ScoreX43 {
        #[arg(long, value_enum)]
        split: CliSplit,
        #[arg(long = "arm")]
        arms: Vec<String>,
        #[arg(long, value_enum, default_value_t = CliAdmissionMode::Witness)]
        mode: CliAdmissionMode,
        #[arg(long, default_value_t = 10_000)]
        deadline_ms: u64,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Run `100%` `typed_obs` sanity gate and export all 5 strictly public `X-44-Screen` prompt views.
    ExportX44Screen {
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Score frozen `X-44-Screen` drafts + `menu3` runs and emit Astra's binding opening verdict.
    ScoreX44Screen {
        #[arg(long)]
        runs_dir: PathBuf,
        #[arg(long, default_value_t = 10_000)]
        deadline_ms: u64,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Export matched `Direct-DNF` vs `SurfaceIR` (`N = 1,536`) training datasets with live Z3 verification.
    ExportX44Train {
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Run `100%` `typed_obs` sanity gate and export all strictly public Study X-44 world & legacy prompts.
    ExportX44Worlds {
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Score frozen Study X-44 drafts with 6-contrast simultaneous Clopper-Pearson bounds and shadow F-185.
    ScoreX44Study {
        #[arg(long)]
        runs_dir: PathBuf,
        #[arg(long, value_enum)]
        split: cli_x44_study::CliX44ScoreSplit,
        #[arg(long, default_value_t = 2_500)]
        deadline_ms: u64,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Export matched Study X-45 training datasets (`N=1,792` + `fit128`) with Z3 & overlap audits.
    ExportX45Train {
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Run `100%` `typed_obs` + `24/24` `rustc` Sans-I/O sanity and export all 20 public Study X-45 prompt sets.
    ExportX45Eval {
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Dynamically discover and score frozen Study X-45 drafts across all 7 evaluation stages.
    ScoreX45Study {
        #[arg(long)]
        runs_dir: PathBuf,
        #[arg(long, value_enum)]
        split: cli_x45::CliX45ScoreSplit,
        #[arg(long, default_value_t = 2_500)]
        deadline_ms: u64,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Verify `48/48` `SansIO-Bench-48` gold solutions offline via `rustc` and zero overlap with X-45.
    VerifyBench48 {
        #[arg(long, default_value_t = 4_000)]
        timeout_ms: u64,
    },
    /// Harvest strictly `Split::Train`-only `X-02..X-45` + Exercism + 1-bit near-miss records.
    HarvestBarbExperiences {
        #[arg(long, default_value = "/data/violet")]
        data_root: PathBuf,
        #[arg(long, default_value = "/data/violet/barb-experiences-v0")]
        out_dir: PathBuf,
        #[arg(long, default_value_t = true)]
        require_disk: bool,
    },
    /// Partition `train_experiences_v0.jsonl` into disjoint `S1..S5` connected components (`train_lease_v1.json`).
    PartitionBarbLease {
        #[arg(
            long,
            default_value = "/data/violet/barb-experiences-v0/train_experiences_v0.jsonl"
        )]
        input_jsonl: PathBuf,
        #[arg(
            long,
            default_value = "/data/violet/barb-experiences-v0/train_lease_v1.json"
        )]
        out: PathBuf,
        #[arg(long)]
        allow_empty_strata: bool,
    },
    /// Export unified-envelope Study X-46 evaluation prompts (`direct_dnf`, `compact_sir`, `h46a`, `SansIO-Bench-48`).
    ExportX46Eval {
        #[arg(long)]
        out_dir: PathBuf,
        #[arg(long)]
        skip_rustc_gold: bool,
    },
    /// Study X-46b / X-47 custodian sealing & overlap audit commands.
    #[command(subcommand)]
    X46b(cli_x46::X46bCmd),
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::ExportPrompts { split, out } => cli_ops::cmd_export_prompts(split.into(), out),
        Cmd::VerifyParity { manifests_dir, out } => cli_ops::cmd_verify_parity(manifests_dir, out),
        Cmd::RunB0 { split, out } => cli_ops::cmd_run_b0(split.into(), out),
        Cmd::AdmitAndScore {
            split,
            drafts,
            mode,
            deadline_ms,
            out_admissions,
            out_eval,
        } => cli_ops::cmd_admit_and_score(
            split.into(),
            drafts,
            mode.into(),
            deadline_ms,
            out_admissions,
            out_eval,
        ),
        Cmd::ExportTrainFlywheel { out } => cli_x37::cmd_export_train_flywheel(out),
        Cmd::ExportTrainFlywheelV2 { out } => cli_x37::cmd_export_train_flywheel_v2(out),
        Cmd::ExportTrainFlywheelV3 { out } => cli_x37::cmd_export_train_flywheel_v3(out),
        Cmd::GateCheckSingle {
            request_json,
            jsonl,
        } => cli_x37::cmd_gate_check_single(request_json, jsonl),
        Cmd::Compare {
            challenger,
            baseline,
            out,
        } => cli_ops::cmd_compare(challenger, baseline, out),
        Cmd::ScoreX41 {
            split,
            runs_dir,
            deadline_ms,
            out_dir,
        } => cli_x41::cmd_score_x41(split.into(), runs_dir, deadline_ms, out_dir),
        Cmd::ScoreX43 {
            split,
            arms,
            mode,
            deadline_ms,
            out_dir,
        } => cli_x43::cmd_score_x43(split.into(), arms, mode.into(), deadline_ms, out_dir),
        Cmd::ExportX44Screen { out_dir } => cli_x44::cmd_export_x44_screen(out_dir),
        Cmd::ScoreX44Screen {
            runs_dir,
            deadline_ms,
            out_dir,
        } => cli_x44::cmd_score_x44_screen(runs_dir, deadline_ms, out_dir),
        Cmd::ExportX44Train { out_dir } => cli_x44_study::cmd_export_x44_train(out_dir),
        Cmd::ExportX44Worlds { out_dir } => cli_x44_study::cmd_export_x44_worlds(out_dir),
        Cmd::ScoreX44Study {
            runs_dir,
            split,
            deadline_ms,
            out_dir,
        } => cli_x44_study::cmd_score_x44_study(runs_dir, split.into(), deadline_ms, out_dir),
        Cmd::ExportX45Train { out_dir } => cli_x45::cmd_export_x45_train(out_dir),
        Cmd::ExportX45Eval { out_dir } => cli_x45::cmd_export_x45_eval(out_dir),
        Cmd::ScoreX45Study {
            runs_dir,
            split,
            deadline_ms,
            out_dir,
        } => cli_x45::cmd_score_x45_study(runs_dir, split.into(), deadline_ms, out_dir),
        Cmd::VerifyBench48 { timeout_ms } => cli_x46::cmd_verify_bench48(timeout_ms),
        Cmd::HarvestBarbExperiences {
            data_root,
            out_dir,
            require_disk,
        } => cli_x46::cmd_harvest_barb_experiences(data_root, out_dir, require_disk),
        Cmd::PartitionBarbLease {
            input_jsonl,
            out,
            allow_empty_strata,
        } => cli_x46::cmd_partition_barb_lease(input_jsonl, out, allow_empty_strata),
        Cmd::ExportX46Eval {
            out_dir,
            skip_rustc_gold,
        } => cli_x46::cmd_export_x46_eval(out_dir, skip_rustc_gold),
        Cmd::X46b(cmd) => cli_x46::cmd_x46b(cmd),
    }
}
