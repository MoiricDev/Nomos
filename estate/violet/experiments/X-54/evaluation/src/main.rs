#![forbid(unsafe_code)]

mod blind;
mod contract;
mod report;

use anyhow::{Context, Result, bail, ensure};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{env, fs, io::Write, path::Path};

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, cases, runs, panel, output] if cmd == "blind" => blind::create(
            cases.as_ref(),
            runs.as_ref(),
            panel.as_ref(),
            output.as_ref(),
        ),
        [cmd, input, reviews] if cmd == "report" => {
            let result = report::generate(input.as_ref(), reviews.as_ref())?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(())
        }
        _ => bail!(
            "usage: x54-eval blind CASES.json RUNS.json MT_BENCH.jsonl NEW_DIR | report DIR REVIEWS.jsonl"
        ),
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&fs::read(path).with_context(|| path.display().to_string())?)
        .with_context(|| path.display().to_string())
}

fn lines<T: DeserializeOwned>(path: &Path) -> Result<Vec<T>> {
    fs::read_to_string(path)?
        .lines()
        .enumerate()
        .map(|(i, line)| {
            serde_json::from_str(line).with_context(|| format!("{}:{}", path.display(), i + 1))
        })
        .collect()
}

fn create(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    serde_json::to_writer(&mut f, value)?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    Ok(())
}

fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 120
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn member<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value.get(key).with_context(|| format!("missing {key}"))
}

fn finite_positive(n: f64) -> Result<()> {
    ensure!(
        n.is_finite() && n > 0.0,
        "expected finite positive measurement"
    );
    Ok(())
}
