use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::sys_metrics::{sha256_bytes, sha256_file};

pub const SCHEMA: &str = "violet-x50-run-v1";
pub const MAX_WALL_MS: u64 = 120_000;

#[derive(
    Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize, clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    C0a,
    C0b,
    K1Search,
    K32,
    Zero,
    WrongEpisode,
    WrongWorkspace,
    WrongTitans,
    T1,
    T1WrongEpisode,
    T1Zero,
    T2,
    T2WrongEpisode,
    T2Zero,
}

impl Arm {
    pub const ENGINES: [Self; 4] = [Self::C0a, Self::C0b, Self::K1Search, Self::K32];
    pub const ALL: [Self; 8] = [
        Self::C0a,
        Self::C0b,
        Self::K1Search,
        Self::K32,
        Self::Zero,
        Self::WrongEpisode,
        Self::WrongWorkspace,
        Self::WrongTitans,
    ];

    pub fn engine_arm(self) -> Self {
        match self {
            Self::Zero | Self::WrongEpisode | Self::WrongWorkspace | Self::WrongTitans => Self::K32,
            Self::T1WrongEpisode | Self::T1Zero => Self::T1,
            Self::T2WrongEpisode | Self::T2Zero => Self::T2,
            arm => arm,
        }
    }

    pub fn wrong_episode(self) -> bool {
        matches!(
            self,
            Self::WrongEpisode
                | Self::WrongWorkspace
                | Self::WrongTitans
                | Self::T1WrongEpisode
                | Self::T2WrongEpisode
        )
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub path: PathBuf,
    pub sha256: String,
}

impl Pin {
    pub fn verify(&self) -> Result<()> {
        ensure!(self.path.is_absolute(), "pin path must be absolute");
        verify_sha(&self.path, &self.sha256)
    }

    pub fn read<T: DeserializeOwned>(&self) -> Result<T> {
        self.verify()?;
        read(&self.path)
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Engine {
    pub binary: Pin,
    pub arguments: Vec<String>,
    pub weights: Pin,
    pub tokenizer: Pin,
    #[serde(default)]
    pub auxiliary_files: Vec<Pin>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: String,
    pub revisions: BTreeMap<String, String>,
    pub engines: BTreeMap<Arm, Engine>,
    pub c0b_context_tokens: usize,
    pub verifier: Pin,
    pub calibration: Pin,
    pub candidates: Pin,
    pub tokens: u32,
    pub tool_calls: usize,
    pub seed: u64,
}

impl Manifest {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.schema == SCHEMA, "incorrect X-50 manifest schema");
        ensure!(
            ["barb", "metron", "violet"].into_iter().all(|repo| self
                .revisions
                .get(repo)
                .is_some_and(|rev| hex_digest(rev, 40))),
            "full source revisions are required"
        );
        ensure!(
            self.engines.keys().copied().eq(Arm::ENGINES),
            "missing X-50 arm"
        );
        ensure!((1..=1024).contains(&self.tokens), "invalid token envelope");
        ensure!(
            (1..=8).contains(&self.tool_calls),
            "invalid tool-call envelope"
        );
        ensure!(
            (256..=32768).contains(&self.c0b_context_tokens),
            "invalid C0b context"
        );
        ensure!(
            self.engines[&Arm::C0a].weights.sha256
                == "802b7555eb05af2f28f2e8aba390d520867447c888815c5360db04ec2aed24c1",
            "C0a must use the pinned X-47 v5 weights"
        );
        let c0b = &self.engines[&Arm::C0b];
        ensure!(
            c0b.weights.sha256
                == "cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046"
                && c0b.binary.sha256
                    == "9452703109416f422c1bf99bf7ae3d51200445f868801ec8c5b59e5cadd34172"
                && c0b.tokenizer.sha256
                    == "c0382117ea329cdf097041132f6d735924b697924d6f6fc3945713e96ce87539",
            "C0b must use the staged Qwen2.5-Coder-1.5B Q4_K_M"
        );
        ensure!(c0b.arguments.is_empty(), "C0b engine arguments are fixed");
        let k1 = &self.engines[&Arm::K1Search];
        let k32 = &self.engines[&Arm::K32];
        ensure!(
            k1.binary.sha256 == k32.binary.sha256
                && k1.arguments == k32.arguments
                && k1.weights.sha256 == k32.weights.sha256
                && k1.tokenizer.sha256 == k32.tokenizer.sha256
                && k1
                    .auxiliary_files
                    .iter()
                    .map(|pin| &pin.sha256)
                    .eq(k32.auxiliary_files.iter().map(|pin| &pin.sha256)),
            "k=1 search and k=32 must use identical runtime and model artifacts"
        );
        candidate_path(&self.calibration.path)?;
        candidate_path(&self.candidates.path)?;
        ensure!(
            self.calibration.sha256 != self.candidates.sha256,
            "calibration/eval reuse"
        );
        self.verifier.verify()
    }

    pub fn verify_engine(&self, arm: Arm) -> Result<()> {
        let engine = &self.engines[&arm.engine_arm()];
        if arm == Arm::C0b {
            self.engines[&Arm::K32].binary.verify()?;
        }
        for pin in [&engine.binary, &engine.weights, &engine.tokenizer]
            .into_iter()
            .chain(&engine.auxiliary_files)
        {
            pin.verify()?;
        }
        Ok(())
    }
}

pub fn candidate_path(path: &Path) -> Result<()> {
    let canonical = path.canonicalize()?;
    let lower = canonical.to_string_lossy().to_ascii_lowercase();
    ensure!(
        [
            "custodian",
            "confirm",
            "grader",
            "aporia/evaluation",
            "answer_key"
        ]
        .iter()
        .all(|needle| !lower.contains(needle)),
        "path is outside candidate custody"
    );
    Ok(())
}

pub fn hex_digest(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn verify_sha(path: &Path, expected: &str) -> Result<()> {
    ensure!(
        hex_digest(expected, 64) && sha256_file(path)? == expected,
        "SHA-256 mismatch for {}",
        path.display()
    );
    Ok(())
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&fs::read(path)?).with_context(|| format!("parsing {}", path.display()))
}

/// Publish an artifact using create-new so an earlier frozen run cannot be replaced.
pub fn publish<T: Serialize>(path: &Path, value: &T) -> Result<String> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    let mut permissions = file.metadata()?.permissions();
    permissions.set_readonly(true);
    file.set_permissions(permissions)?;
    Ok(sha256_bytes(&bytes))
}
