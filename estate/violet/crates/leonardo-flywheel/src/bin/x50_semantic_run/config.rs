use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use leonardo_flywheel::sys_metrics::sha256_file;
use serde::{Deserialize, Serialize};

const ENCODER_FILES: [&str; 3] = ["config.json", "model.safetensors", "tokenizer.json"];
const DECODER_FILES: [&str; 4] = [
    "config.json",
    "generation_config.json",
    "model.safetensors",
    "tokenizer.json",
];
const CHECKPOINT_FILES: [&str; 2] = ["manifest.json", "model.safetensors"];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema: String,
    pub revisions: Revisions,
    pub backend: Backend,
    pub fixture: FixturePin,
    pub engine: FilePin,
    pub verifier: FilePin,
    pub rustc: FilePin,
    pub bwrap: FilePin,
    pub modernbert: DirectoryPin,
    pub qwen: DirectoryPin,
    pub checkpoint: DirectoryPin,
    pub wall_ms: u64,
    pub max_tokens: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Revisions {
    pub barb: String,
    pub metron: String,
    pub violet: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FixturePin {
    pub cohort: Cohort,
    pub source_revision: String,
    pub candidates_sha256: String,
    pub expectations_sha256: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cohort {
    Train48,
    ProtocolSmoke,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Cpu,
    Cuda,
}

impl Backend {
    pub fn telemetry_name(self) -> &'static str {
        match self {
            Self::Cpu => "cpu_flex",
            Self::Cuda => "fedora_blade",
        }
    }

    fn flags(self) -> [&'static str; 4] {
        match self {
            Self::Cpu => ["--backend", "cpu", "--accelerator", "cpu"],
            Self::Cuda => ["--backend", "cuda", "--accelerator", "blade"],
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FilePin {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DirectoryPin {
    pub path: PathBuf,
    pub files: BTreeMap<String, String>,
}

impl Config {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == "x50-semantic-config-v1",
            "invalid config schema"
        );
        for revision in [
            &self.revisions.barb,
            &self.revisions.metron,
            &self.revisions.violet,
        ] {
            ensure!(
                hex_digest(revision, 40),
                "invalid source revision {revision}"
            );
        }
        self.fixture.validate()?;
        ensure!(
            (1..=600_000).contains(&self.wall_ms) && (1..=1024).contains(&self.max_tokens),
            "BARB turn budget outside the session bounds"
        );
        self.engine.validate()?;
        self.verifier.validate()?;
        ensure!(
            std::env::var_os("METRON_TURN_RUSTC").as_deref() == Some(self.rustc.path.as_os_str())
                && self.bwrap.path == Path::new("/usr/bin/bwrap"),
            "Rust verifier compiler or sandbox differs from the pinned executable"
        );
        self.rustc.validate()?;
        self.bwrap.validate()?;
        self.modernbert.validate(&ENCODER_FILES)?;
        self.qwen.validate(&DECODER_FILES)?;
        self.checkpoint.validate(&CHECKPOINT_FILES)
    }

    pub fn arguments(&self) -> Result<Vec<String>> {
        let mut args = self.backend.flags().map(str::to_owned).to_vec();
        args.extend([
            "--session-stdio".into(),
            "--prefix-mode".into(),
            "real".into(),
        ]);
        for (arg, path) in [
            ("--metron-verifier", &self.verifier.path),
            ("--modernbert-dir", &self.modernbert.path),
            ("--qwen-dir", &self.qwen.path),
            ("--checkpoint", &self.checkpoint.path),
        ] {
            args.push(arg.into());
            args.push(
                path.to_str()
                    .context("non-UTF-8 model or executable path")?
                    .into(),
            );
        }
        Ok(args)
    }
}

impl FixturePin {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            hex_digest(&self.source_revision, 40)
                && hex_digest(&self.candidates_sha256, 64)
                && hex_digest(&self.expectations_sha256, 64),
            "invalid frozen fixture identity"
        );
        Ok(())
    }
}

impl FilePin {
    fn validate(&self) -> Result<()> {
        ensure!(self.path.is_absolute(), "artifact path must be absolute");
        ensure!(
            hex_digest(&self.sha256, 64)
                && fs::metadata(&self.path)?.is_file()
                && sha256_file(&self.path)? == self.sha256,
            "artifact hash mismatch for {}",
            self.path.display()
        );
        Ok(())
    }
}

impl DirectoryPin {
    fn validate(&self, required: &[&str]) -> Result<()> {
        ensure!(
            self.path.is_absolute()
                && self.files.len() == required.len()
                && required.iter().all(|name| self.files.contains_key(*name)),
            "artifact inventory differs from required files at {}",
            self.path.display()
        );
        for (name, sha256) in &self.files {
            FilePin {
                path: self.path.join(name),
                sha256: sha256.clone(),
            }
            .validate()?;
        }
        Ok(())
    }
}

fn hex_digest(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

pub fn cpu_affinity() -> Result<String> {
    let status = fs::read_to_string(Path::new("/proc/self/status"))?;
    status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .map(|value| value.trim().to_owned())
        .context("CPU affinity unavailable")
}
