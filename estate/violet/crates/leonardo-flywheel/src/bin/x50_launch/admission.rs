use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use leonardo_flywheel::sys_metrics::{sha256_bytes, sha256_file};
use serde::{Deserialize, de::DeserializeOwned};

use super::ledger::{Arm, Ledger, Stage};
use super::phase_zero::PhaseZero;
use super::promotion::{Candidate, verify_promotion};
use super::train_inputs::TrainQualification;

const MAX_MANIFEST: u64 = 1 << 20;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub path: PathBuf,
    pub sha256: String,
}

pub fn sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Pin {
    pub fn verify(&self) -> Result<()> {
        ensure!(
            self.path.is_absolute() && sha256(&self.sha256),
            "invalid artifact pin"
        );
        ensure!(
            fs::symlink_metadata(&self.path)?.is_file(),
            "artifact must be a regular file"
        );
        ensure!(
            sha256_file(&self.path)? == self.sha256,
            "artifact pin differs for {}",
            self.path.display()
        );
        Ok(())
    }

    pub fn read<T: DeserializeOwned>(&self) -> Result<T> {
        self.read_up_to(MAX_MANIFEST)
    }

    pub fn read_up_to<T: DeserializeOwned>(&self, max_bytes: u64) -> Result<T> {
        ensure!(
            self.path.is_absolute() && sha256(&self.sha256),
            "invalid JSON pin"
        );
        ensure!(
            fs::symlink_metadata(&self.path)?.is_file(),
            "manifest must be a regular file"
        );
        let mut bytes = Vec::new();
        File::open(&self.path)?
            .take(max_bytes + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= max_bytes && sha256_bytes(&bytes) == self.sha256,
            "JSON pin differs for {}",
            self.path.display()
        );
        serde_json::from_slice(&bytes).with_context(|| format!("reading {}", self.path.display()))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Gpu {
    A100HighMem,
    H100,
    G4,
    L4,
}

impl Gpu {
    pub fn rate(self) -> u64 {
        match self {
            Self::A100HighMem => 1_150,
            Self::H100 => 2_000,
            Self::G4 => 1_200,
            Self::L4 => 250,
        }
    }

    pub fn xtask_args(self) -> &'static [&'static str] {
        match self {
            Self::A100HighMem => &["--gpu", "a100", "--high-mem"],
            Self::H100 => &["--gpu", "h100"],
            Self::G4 => &["--gpu", "g4"],
            Self::L4 => &["--gpu", "l4"],
        }
    }

    fn capacity_mib(self) -> u64 {
        match self {
            Self::A100HighMem | Self::H100 => 80 * 1024,
            Self::G4 => 96 * 1024,
            Self::L4 => 24 * 1024,
        }
    }

    pub fn accelerator(self) -> &'static str {
        match self {
            Self::A100HighMem => "a100",
            Self::H100 => "h100",
            Self::G4 => "g4",
            Self::L4 => "l4",
        }
    }

    pub fn retries(self) -> &'static str {
        match self {
            Self::L4 => "4",
            _ => "1",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub schema: String,
    pub attempt_id: String,
    pub arm: Arm,
    pub stage: Stage,
    pub gpu: Gpu,
    pub binary: Pin,
    pub train_qualification: Pin,
    pub phase0: Option<Pin>,
    pub preregistration: Pin,
    pub preflight: Pin,
    pub candidates: BTreeMap<Arm, Candidate>,
    pub resume_checkpoint_sha256: Option<String>,
    pub max_minutes: u64,
    pub wall_seconds: u64,
    pub final_slice: bool,
    pub step_limit: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preflight {
    schema: String,
    arm: Arm,
    gpu: Gpu,
    required_vram_mib: u64,
    binary_sha256: String,
    train_qualification_sha256: String,
    train_shard_sha256: String,
    custody_receipt_sha256: String,
    private_storage: Pin,
    elf_abi: Pin,
}

pub fn safe_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    schema: String,
    pub repo: String,
    private: bool,
    pub revision: String,
    pub index: String,
    pub index_sha256: String,
    pub manifest_sha256: String,
    train_shard_sha256: String,
    custody_receipt_sha256: String,
    authority_sha256: String,
    brain_sha256: String,
    probe_sha256: String,
    max_steps: u64,
    arm: Arm,
    resume_sha256: Option<String>,
}

impl Job {
    pub fn reservation_ccu(&self) -> Result<u64> {
        ensure!(
            (1..=720).contains(&self.max_minutes),
            "maximum training minutes out of bounds"
        );
        ensure!(
            (self.max_minutes * 60 + 120..=43_800).contains(&self.wall_seconds),
            "end-to-end watchdog requires at least two minutes beyond the training limit"
        );
        Ok((self.wall_seconds * self.gpu.rate()).div_ceil(3600))
    }

    pub fn validate(&self, ledger: &Ledger) -> Result<(u64, Bundle)> {
        ensure!(
            self.schema == "violet-x50-colab-job-v2",
            "invalid Colab job schema"
        );
        ensure!(
            safe_filename(&self.attempt_id),
            "a safe immutable attempt ID is required"
        );
        let ceiling = self.reservation_ccu()?;
        ledger.check_budget(self.arm, self.stage, ceiling)?;
        ensure!(
            self.stage != Stage::Extension || self.final_slice,
            "continuation must be one complete tranche"
        );
        let prior_step = self
            .resume_checkpoint_sha256
            .as_deref()
            .and_then(|sha| ledger.checkpoint_step(sha))
            .unwrap_or(0);
        ensure!(
            self.step_limit > prior_step && self.step_limit < 1_000_000_000_000,
            "step limit must advance the checkpoint and fit its fixed-width name"
        );
        self.preregistration.verify()?;
        self.binary.verify()?;
        let qualification: TrainQualification = self.train_qualification.read()?;
        qualification.verify()?;
        if self.stage != Stage::Pilot {
            let phase: PhaseZero = self
                .phase0
                .as_ref()
                .context("missing local promotion evidence")?
                .read()?;
            ensure!(
                phase.train_inputs() == qualification.inputs
                    && phase.verify()? == qualification.brain_sha256,
                "local promotion evidence differs from the frozen Train qualification"
            );
        } else {
            ensure!(
                self.phase0.is_none(),
                "pilot jobs use Train qualification only"
            );
        }
        let bundle = self.validate_preflight(&qualification)?;
        verify_promotion(self, ledger, &qualification.inputs.probe_sha256, ceiling)?;
        Ok((ceiling, bundle))
    }

    fn validate_preflight(&self, train: &TrainQualification) -> Result<Bundle> {
        let inputs = &train.inputs;
        let report: Preflight = self.preflight.read()?;
        ensure!(
            report.schema == "violet-x50-colab-preflight-v2"
                && report.arm == self.arm
                && report.gpu == self.gpu
                && (1..=self.gpu.capacity_mib()).contains(&report.required_vram_mib)
                && report.binary_sha256 == self.binary.sha256
                && report.train_qualification_sha256 == self.train_qualification.sha256
                && report.train_shard_sha256 == inputs.train_shard_sha256
                && report.custody_receipt_sha256 == inputs.custody_receipt_sha256,
            "Colab preflight differs from the approved binary and custody inputs"
        );
        let elf: serde_json::Value = report.elf_abi.read()?;
        ensure!(
            elf["sha256"] == self.binary.sha256,
            "ELF proof binds another trainer"
        );
        let bundle: Bundle = report.private_storage.read()?;
        ensure!(
            bundle.schema == "barb.x50.bundle-preflight.v1"
                && matches!(
                    bundle.repo.as_str(),
                    "kmosoti/barb" | "kmosoti/barb-experiences"
                )
                && bundle.private
                && bundle.arm == self.arm
                && bundle.resume_sha256 == self.resume_checkpoint_sha256
                && bundle.revision.len() == 40
                && bundle
                    .revision
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                && bundle.index.starts_with("x50/train/")
                && valid_remote(&bundle.index)
                && sha256(&bundle.index_sha256)
                && sha256(&bundle.manifest_sha256)
                && bundle.train_shard_sha256 == inputs.train_shard_sha256
                && bundle.custody_receipt_sha256 == inputs.custody_receipt_sha256
                && bundle.authority_sha256 == inputs.authority_sha256
                && bundle.brain_sha256 == train.brain_sha256
                && bundle.probe_sha256 == inputs.probe_sha256
                && self.step_limit <= bundle.max_steps,
            "immutable private Train bundle preflight does not match this run"
        );
        Ok(bundle)
    }
}

fn valid_remote(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && value.split('/').all(safe_filename)
}

#[cfg(test)]
#[path = "admission_tests.rs"]
mod tests;
