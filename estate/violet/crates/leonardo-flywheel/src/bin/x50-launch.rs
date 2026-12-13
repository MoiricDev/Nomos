#![forbid(unsafe_code)]
//! X-50 serial Colab dispatch and durable CU accounting.

#[path = "x50_launch/admission.rs"]
mod admission;
#[path = "x50_launch/colab.rs"]
mod colab;
#[path = "x50_launch/ledger.rs"]
mod ledger;
#[cfg(test)]
#[path = "x50_launch/ledger_tests.rs"]
mod ledger_tests;
#[path = "x50_launch/phase_zero.rs"]
mod phase_zero;
#[path = "x50_launch/promotion.rs"]
mod promotion;
#[path = "x50_launch/storage.rs"]
mod storage;

use std::fs::{self, File};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use admission::{Job, Pin};
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use colab::Colab;
use ledger::{Arm, Reservation, Stage, now_epoch};
use storage::Archive;

const ROOT: &str = "/data/violet/x50-runs/colab-launch";

#[derive(Parser)]
#[command(name = "x50-launch")]
struct Cli {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Read the private campaign ledger without contacting Colab.
    Status,
    /// Validate a job and calculate the maximum payable reservation without contacting Colab.
    Check {
        #[arg(long)]
        job: PathBuf,
        #[arg(long)]
        sha256: String,
    },
    /// Preflight a pinned job and launch one owned, bounded Colab session.
    Run {
        #[arg(long)]
        job: PathBuf,
        #[arg(long)]
        sha256: String,
    },
    /// Reconcile a crashed attempt after its watchdog window has elapsed.
    Reconcile,
    /// Close an attempted stage that cannot reach its planned final slice.
    CloseStage {
        #[arg(long, value_enum)]
        arm: ArmChoice,
        #[arg(long, value_enum)]
        stage: ClosingStage,
        #[arg(long)]
        reason: String,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ArmChoice {
    T1,
    T2,
}

#[derive(Clone, Copy, ValueEnum)]
enum ClosingStage {
    Pilot,
    Full,
}

#[path = "x50_launch/train_inputs.rs"]
mod train_inputs;

fn main() -> Result<()> {
    let cli = Cli::parse();
    let archive = Archive::open(Path::new(ROOT))?;
    ensure!(
        archive.root == Path::new(ROOT),
        "campaign archive has an unexpected canonical path"
    );
    match cli.action {
        Action::Status => println!("{}", serde_json::to_string_pretty(&archive.read()?)?),
        Action::Check { job, sha256 } => {
            let pin = Pin { path: job, sha256 };
            let job: Job = pin.read()?;
            let (ceiling, _) = job.validate(&archive.read()?)?;
            println!(
                "Maximum X-50 reservation: {}.{:02} CU",
                ceiling / 100,
                ceiling % 100
            );
        }
        Action::Run { job, sha256 } => run(&archive, Pin { path: job, sha256 })?,
        Action::Reconcile => reconcile(&archive)?,
        Action::CloseStage { arm, stage, reason } => {
            let arm = match arm {
                ArmChoice::T1 => Arm::T1,
                ArmChoice::T2 => Arm::T2,
            };
            let stage = match stage {
                ClosingStage::Pilot => Stage::Pilot,
                ClosingStage::Full => Stage::Full,
            };
            let mut ledger = archive.read()?;
            ledger.close_stage(arm, stage, reason)?;
            archive.write(&ledger)?;
        }
    }
    Ok(())
}

fn run(archive: &Archive, job_pin: Pin) -> Result<()> {
    let mut ledger = archive.read()?;
    let mut job: Job = job_pin.read()?;
    let (ceiling, bundle) = job.validate(&ledger)?;
    let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let session = format!("x50-{:x}-{:x}", id, std::process::id());
    let output = archive.root.join(&session);
    fs::DirBuilder::new().mode(0o700).create(&output)?;
    // Freeze the validated job and binary before consulting account telemetry.
    let job_path = output.join("job.json");
    fs::copy(&job_pin.path, &job_path)?;
    Pin {
        path: job_path,
        sha256: job_pin.sha256.clone(),
    }
    .verify()?;
    let binary_path = output.join("barb-train");
    fs::copy(&job.binary.path, &binary_path)?;
    job.binary.path = binary_path;
    job.binary.verify()?;
    File::open(&output)?.sync_all()?;

    let colab = Colab::new(&archive.root);
    let before = colab.idle()?;
    let step_floor = job
        .resume_checkpoint_sha256
        .as_deref()
        .and_then(|sha| ledger.checkpoint_step(sha))
        .unwrap_or(0);
    ledger.reserve(
        Reservation {
            session: session.clone(),
            job_sha256: job_pin.sha256,
            arm: job.arm,
            stage: job.stage,
            ceiling,
            step_limit: job.step_limit,
            step_floor,
            run_manifest_sha256: bundle.manifest_sha256.clone(),
            balance_before: before.balance,
            reconcile_after_epoch: now_epoch()? + job.wall_seconds + 30,
            final_slice: job.final_slice,
        },
        &job.preregistration.sha256,
        &job.train_qualification.sha256,
        job.phase0.as_ref().map(|pin| pin.sha256.as_str()),
    )?;
    archive.write(&ledger)?;

    let outcome = colab.launch(&job, &bundle, &session, &output, &before, ceiling);
    if outcome.is_err() {
        colab
            .stop_owned(&session)
            .context("scoped Colab stop failed; allocation remains pending")?;
        // An interrupted assignment request may settle after its client exits.
        std::thread::sleep(std::time::Duration::from_secs(30));
        colab
            .stop_owned(&session)
            .context("delayed Colab assignment remains unresolved")?;
    }
    let balance = colab
        .settled_balance()
        .context("usage unsettled; allocation remains pending")?;

    let artifact = colab::checkpoint(
        ledger
            .pending
            .as_ref()
            .context("missing campaign reservation")?,
        &output,
    );
    let valid = outcome.is_ok()
        && artifact
            .as_ref()
            .is_ok_and(|entry| entry.step == job.step_limit);
    ledger.settle(balance, artifact.as_ref().ok().cloned(), !valid)?;
    archive.write(&ledger)?;

    if let Err(error) = outcome {
        bail!(
            "Colab attempt failed. Accounting retained in {}: {error:#}",
            output.display()
        );
    }
    let artifact = artifact?;
    ensure!(
        artifact.step == job.step_limit,
        "planned step was not reached; verified step {} retained in {}",
        artifact.step,
        output.display()
    );
    println!(
        "Verified checkpoint {} at step {} in {}",
        artifact.sha256,
        artifact.step,
        output.display()
    );
    Ok(())
}

fn reconcile(archive: &Archive) -> Result<()> {
    let mut ledger = archive.read()?;
    let pending = ledger
        .pending
        .as_ref()
        .context("no unresolved Colab allocation")?;
    ensure!(
        now_epoch()? >= pending.reconcile_after_epoch,
        "the prior launcher may still be active inside its watchdog window"
    );
    let colab = Colab::new(&archive.root);
    colab.stop_owned(&pending.session)?;
    let balance = colab.settled_balance()?;
    let checkpoint = colab::checkpoint(pending, &archive.root.join(&pending.session)).ok();
    ledger.settle(balance, checkpoint, true)?;
    archive.write(&ledger)?;
    println!("Reconciled crashed attempt conservatively");
    Ok(())
}
