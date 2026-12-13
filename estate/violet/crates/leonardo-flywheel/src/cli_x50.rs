use std::path::PathBuf;

use anyhow::Result;
use clap::Subcommand;

use leonardo_flywheel::x50::{
    Arm, calibrate, freeze, public_probe, run, score, stage, translator_run, translator_score,
};

#[derive(Subcommand)]
pub enum X50Cmd {
    /// Probe exact overlap with public candidate references.
    PublicProbe {
        #[arg(long)]
        train: PathBuf,
        #[arg(long)]
        candidates: PathBuf,
        #[arg(long)]
        staging: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Export the pinned diagnostic and SansIO prompts and the X-50 Dev fixtures.
    Stage {
        #[arg(long)]
        chat: PathBuf,
        #[arg(long)]
        sansio: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        calibration_out: PathBuf,
    },
    /// Measure a warm k=32 runner on the disjoint calibration cohort.
    Calibrate {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Bind candidate inputs and the calibrated p95 turn budget before inference.
    Freeze {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        calibration: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Produce immutable candidate outputs for one preregistered arm.
    Run {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        frozen: PathBuf,
        #[arg(long)]
        expected_sha: String,
        #[arg(long, value_enum)]
        arm: Arm,
        #[arg(long)]
        out: PathBuf,
    },
    /// Run one registered translator and state variant under the Phase 0 compute envelope.
    TranslatorRun {
        #[arg(long)]
        registration: PathBuf,
        #[arg(long)]
        registration_sha: String,
        #[arg(long, value_enum)]
        arm: Arm,
        #[arg(long)]
        out: PathBuf,
    },
    /// Evaluate the preregistered Colab funding screen on independently graded Blade outputs.
    TranslatorScore {
        #[arg(long)]
        inputs: PathBuf,
        #[arg(long)]
        expected_sha: String,
        #[arg(long)]
        out: PathBuf,
    },
    /// Join independent grades to frozen outputs and summarize paired effects.
    Score {
        #[arg(long)]
        inputs: PathBuf,
        #[arg(long)]
        expected_sha: String,
        #[arg(long)]
        out: PathBuf,
    },
}

pub fn execute(cmd: X50Cmd) -> Result<()> {
    match cmd {
        X50Cmd::PublicProbe {
            train,
            candidates,
            staging,
            out,
        } => public_probe(&train, &candidates, &staging, &out),
        X50Cmd::Stage {
            chat,
            sansio,
            out,
            calibration_out,
        } => stage(&chat, &sansio, &out, &calibration_out),
        X50Cmd::Calibrate { manifest, out } => calibrate(&manifest, &out),
        X50Cmd::Freeze {
            manifest,
            calibration,
            out,
        } => freeze(&manifest, &calibration, &out),
        X50Cmd::Run {
            manifest,
            frozen,
            expected_sha,
            arm,
            out,
        } => run(&manifest, &frozen, &expected_sha, arm, &out),
        X50Cmd::TranslatorRun {
            registration,
            registration_sha,
            arm,
            out,
        } => translator_run(&registration, &registration_sha, arm, &out),
        X50Cmd::TranslatorScore {
            inputs,
            expected_sha,
            out,
        } => translator_score(&inputs, &expected_sha, &out),
        X50Cmd::Score {
            inputs,
            expected_sha,
            out,
        } => score(&inputs, &expected_sha, &out),
    }
}
