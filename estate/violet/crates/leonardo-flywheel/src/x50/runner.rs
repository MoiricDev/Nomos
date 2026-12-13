use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::cohort::{Cohort, Suite, turn_request};
use super::types::{Arm, MAX_WALL_MS, Manifest, publish, read, verify_sha};
use super::worker::WorkerPool;
use crate::sys_metrics::{sha256_bytes, sha256_file};

#[derive(Debug, Deserialize, Serialize)]
pub struct Frozen {
    pub(super) schema: String,
    pub(super) manifest_sha256: String,
    pub(super) calibration_sha256: String,
    pub(super) candidates_sha256: String,
    pub(super) wall_ms: u64,
}

#[derive(Debug, Deserialize, Serialize)]
struct Calibration {
    schema: String,
    manifest_sha256: String,
    calibration_sha256: String,
    elapsed_us: Vec<u64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub episode: String,
    pub suite: Suite,
    pub stratum: String,
    pub turn: usize,
    pub input_sha256: String,
    pub elapsed_us: u64,
    pub error: Option<String>,
    pub response: Option<Value>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Predictions {
    pub schema: String,
    pub arm: Arm,
    pub frozen_sha256: String,
    pub manifest_sha256: String,
    pub candidates_sha256: String,
    pub rows: Vec<Row>,
}

pub fn calibrate(manifest: &Path, out: &Path) -> Result<()> {
    ensure!(!out.exists(), "calibration output already exists");
    let m = load_manifest(manifest)?;
    m.verify_engine(Arm::K32)?;
    let cohort: Cohort = m.calibration.read()?;
    cohort.validate(true)?;
    let mut worker = WorkerPool::new();

    let mut elapsed_us = Vec::new();
    for ep in &cohort.episodes {
        worker.prepare(Arm::K32, ep, &m, out, &cohort.episodes[0], MAX_WALL_MS)?;
        for index in 0..ep.turns.len() {
            let start = Instant::now();
            let request = turn_request(Arm::K32, ep, index, &m, MAX_WALL_MS);
            let response = worker.turn(&request, start + Duration::from_millis(MAX_WALL_MS))?;
            validate_reply(&response, index, &m)?;
            elapsed_us.push(micros(start));
        }
    }
    publish(
        out,
        &Calibration {
            schema: "violet-x50-calibration-v1".into(),
            manifest_sha256: sha256_file(manifest)?,
            calibration_sha256: m.calibration.sha256,
            elapsed_us,
        },
    )?;
    Ok(())
}

pub fn freeze(manifest: &Path, calibration: &Path, out: &Path) -> Result<()> {
    let m = load_manifest(manifest)?;
    let cal: Calibration = read(calibration)?;
    let manifest_sha256 = sha256_file(manifest)?;
    ensure!(
        cal.schema == "violet-x50-calibration-v1"
            && cal.manifest_sha256 == manifest_sha256
            && cal.calibration_sha256 == m.calibration.sha256,
        "calibration receipt was produced for different frozen inputs"
    );
    let calibration_cohort: Cohort = m.calibration.read()?;
    calibration_cohort.validate(true)?;
    let candidates: Cohort = m.candidates.read()?;
    candidates.validate(false)?;
    calibration_cohort.disjoint_from(&candidates)?;
    let expected: usize = calibration_cohort
        .episodes
        .iter()
        .map(|ep| ep.turns.len())
        .sum();
    ensure!(
        cal.elapsed_us.len() == expected
            && cal
                .elapsed_us
                .iter()
                .all(|&us| (1..=MAX_WALL_MS * 1_000).contains(&us)),
        "invalid calibrated turn measurements"
    );
    for arm in Arm::ENGINES {
        m.verify_engine(arm)?;
    }
    let mut samples = cal.elapsed_us;
    samples.sort_unstable();
    let index = (samples.len() * 95).div_ceil(100) - 1;
    let wall_ms = samples[index].div_ceil(1000);
    let hash = publish(
        out,
        &Frozen {
            schema: "violet-x50-freeze-v1".into(),
            manifest_sha256,
            calibration_sha256: sha256_file(calibration)?,
            candidates_sha256: m.candidates.sha256,
            wall_ms,
        },
    )?;
    println!("frozen_sha256={hash} wall_ms={wall_ms}");
    Ok(())
}

pub fn run(manifest: &Path, frozen: &Path, expected_sha: &str, arm: Arm, out: &Path) -> Result<()> {
    ensure!(
        Arm::ALL.contains(&arm),
        "use translator-run for a trained arm"
    );
    let f = load_frozen(manifest, frozen, expected_sha)?;
    let m = load_manifest(manifest)?;
    predict(&m, &f, expected_sha, &f.manifest_sha256, arm, out)
}

pub(super) fn load_frozen(manifest: &Path, frozen: &Path, expected_sha: &str) -> Result<Frozen> {
    verify_sha(frozen, expected_sha)?;
    let f: Frozen = read(frozen)?;
    verify_sha(manifest, &f.manifest_sha256)?;
    ensure!(
        f.schema == "violet-x50-freeze-v1" && (1..=MAX_WALL_MS).contains(&f.wall_ms),
        "invalid frozen budget receipt"
    );
    Ok(f)
}

pub(super) const PREDICTIONS_SCHEMA: &str = "violet-x50-predictions-v1";
pub(super) const TRANSLATOR_PREDICTIONS_SCHEMA: &str = "violet-x50-translator-predictions-v1";

pub(super) fn predict(
    m: &Manifest,
    f: &Frozen,
    expected_sha: &str,
    manifest_sha256: &str,
    arm: Arm,
    out: &Path,
) -> Result<()> {
    ensure!(!out.exists(), "prediction output already exists");
    ensure!(
        f.candidates_sha256 == m.candidates.sha256,
        "candidate cohort differs from frozen budget"
    );
    let cohort: Cohort = m.candidates.read()?;
    cohort.validate(false)?;
    m.verify_engine(arm)?;
    let calibration: Cohort = m.calibration.read()?;
    calibration.validate(true)?;
    let warm = &calibration.episodes[0];
    let mut worker = WorkerPool::new();
    let mut rows = Vec::new();
    for ep in &cohort.episodes {
        if arm.wrong_episode() && ep.wrong_episode.is_none() {
            continue;
        }
        let mut episode_error = worker
            .prepare(arm, ep, m, out, warm, f.wall_ms)
            .err()
            .map(|e| e.to_string());
        for (index, turn) in ep.turns.iter().enumerate() {
            let input_sha256 = sha256_bytes(&serde_json::to_vec(&(
                ep.id.as_str(),
                ep.system.as_str(),
                ep.domain.as_str(),
                index,
                turn,
            ))?);
            let start = Instant::now();
            let max_duration = Duration::from_millis(f.wall_ms);
            let request = turn_request(arm, ep, index, m, f.wall_ms);
            let mut response = None;
            let error = if let Some(error) = &episode_error {
                Some(error.clone())
            } else {
                let result = worker
                    .turn(&request, start + max_duration)
                    .and_then(|reply| {
                        validate_reply(&reply, index, m)?;
                        ensure!(start.elapsed() <= max_duration, "turn deadline exceeded");
                        Ok(reply)
                    });
                match result {
                    Ok(reply) => {
                        response = Some(reply);
                        None
                    }
                    Err(error) => {
                        episode_error = Some(error.to_string());
                        episode_error.clone()
                    }
                }
            };
            rows.push(Row {
                episode: ep.id.clone(),
                suite: ep.suite,
                stratum: ep.stratum.clone(),
                turn: index,
                input_sha256,
                elapsed_us: micros(start),
                error,
                response,
            });
        }
    }
    let hash = publish(
        out,
        &Predictions {
            schema: if Arm::ALL.contains(&arm) {
                PREDICTIONS_SCHEMA
            } else {
                TRANSLATOR_PREDICTIONS_SCHEMA
            }
            .into(),
            arm,
            frozen_sha256: expected_sha.into(),
            manifest_sha256: manifest_sha256.into(),
            candidates_sha256: f.candidates_sha256.clone(),
            rows,
        },
    )?;
    println!("predictions_sha256={hash}");
    Ok(())
}

pub(super) fn load_manifest(path: &Path) -> Result<Manifest> {
    super::types::candidate_path(path)?;
    let meta = fs::metadata(path)?;
    ensure!(meta.len() <= 1 << 20, "X-50 manifest exceeds 1 MiB");
    let m: Manifest = read(path)?;
    m.validate()?;
    Ok(m)
}

pub fn validate_reply(response: &Value, index: usize, m: &Manifest) -> Result<()> {
    ensure!(
        response["type"] == "turn" && response["revision"].as_u64() == Some(index as u64 + 1),
        "missing or mismatched turn output: {response}"
    );
    ensure!(
        response["reply"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty()),
        "empty output"
    );
    let tokens = response["telemetry"]["completion_tokens"]
        .as_u64()
        .or_else(|| {
            response["telemetry"]["generated_tokens"]
                .as_array()
                .map(|a| a.len() as u64)
        });
    let calls = response["trace"]["tool_calls"].as_u64();
    ensure!(
        tokens.is_some_and(|n| n <= u64::from(m.tokens)),
        "missing or over-budget tokens"
    );
    ensure!(
        calls.is_some_and(|n| n <= m.tool_calls as u64),
        "missing or over-budget tool calls"
    );
    Ok(())
}

fn micros(start: Instant) -> u64 {
    start.elapsed().as_micros().min(u64::MAX.into()) as u64
}
