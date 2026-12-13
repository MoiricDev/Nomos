#![forbid(unsafe_code)]
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
#[path = "x51-study/collect.rs"]
mod collect;
#[path = "x51-study/score.rs"]
mod score;
#[path = "x51-study/train.rs"]
mod train;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
struct Args {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Execute matched episodes, deterministic restart, replay and optional state ablations.
    Collect(collect::Collect),
    /// Generate the public, Train-only simulator scenarios into a new directory.
    Train { directory: PathBuf },
    /// Audit all three frozen splits against the public digest manifest.
    Audit { manifest: PathBuf, root: PathBuf },
    /// Score immutable native CLI output. Missing and malformed episodes count as failures.
    Score {
        manifest: PathBuf,
        root: PathBuf,
        split: String,
        traces: PathBuf,
    },
    /// Paired family-cluster bootstrap on independent per-episode verdicts.
    Compare {
        baseline: PathBuf,
        learned: PathBuf,
        reset: PathBuf,
        wrong: PathBuf,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u8,
    cases: Vec<Case>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    split: String,
    pair: String,
    family: String,
    scenario_sha256: String,
    key_sha256: Option<String>,
}
fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn checked(path: &Path, digest: &str) -> Result<Vec<u8>> {
    let bytes = fs::read(path)?;
    if sha(&bytes) != digest {
        return Err(format!("digest mismatch: {}", path.display()).into());
    }
    Ok(bytes)
}
fn load(path: &Path) -> Result<Manifest> {
    let m: Manifest = serde_json::from_slice(&fs::read(path)?)?;
    let mut ids = BTreeSet::new();
    let mut families = std::collections::BTreeMap::new();
    let mut pairs = std::collections::BTreeMap::new();
    let mut scenarios = BTreeSet::new();
    if m.version != 1 {
        return Err("unsupported manifest".into());
    }
    for c in &m.cases {
        let valid = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        if ![&c.id, &c.pair, &c.family].iter().all(|s| valid(s))
            || !matches!(c.split.as_str(), "train" | "dev" | "confirm")
            || !ids.insert(&c.id)
            || !scenarios.insert(&c.scenario_sha256)
            || (c.split == "train") != c.key_sha256.is_none()
            || families
                .insert(&c.family, &c.split)
                .is_some_and(|s| s != &c.split)
        {
            return Err(
                "invalid identity, duplicate input, key custody or overlapping families".into(),
            );
        }
        if c.split != "train" {
            *pairs.entry((&c.split, &c.family, &c.pair)).or_insert(0) += 1;
        }
    }
    if pairs.values().any(|n| *n != 2)
        || ["train", "dev", "confirm"]
            .iter()
            .any(|s| !m.cases.iter().any(|c| &c.split == s))
    {
        return Err("empty split or incomplete evaluation pair".into());
    }
    Ok(m)
}
fn inputs(root: &Path, c: &Case) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let name = format!("{}.json", c.id);
    let dir = root.join(&c.split);
    let scenario = checked(&dir.join("scenarios").join(&name), &c.scenario_sha256)?;
    let key = c
        .key_sha256
        .as_ref()
        .map(|h| checked(&dir.join("keys").join(&name), h))
        .transpose()?;
    Ok((scenario, key))
}
fn main() -> Result<()> {
    match Args::parse().command {
        Command::Collect(c) => c.run()?,
        Command::Train { directory } => train::generate(&directory)?,
        Command::Audit { manifest, root } => {
            let m = load(&manifest)?;
            for c in &m.cases {
                inputs(&root, c)?;
            }
            println!("{} frozen cases verified", m.cases.len());
        }
        Command::Score {
            manifest,
            root,
            split,
            traces,
        } => score::run(&manifest, &root, &split, &traces)?,
        Command::Compare {
            baseline,
            learned,
            reset,
            wrong,
        } => score::compare([baseline, learned, reset, wrong])?,
    }
    Ok(())
}
