use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;

use super::admission::{Pin, sha256};
use super::ledger::now_epoch;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TrainInputs {
    pub train_shard_sha256: String,
    pub custody_receipt_sha256: String,
    pub authority_sha256: String,
    pub probe_sha256: String,
    pub custody_not_before_unix_seconds: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrainQualification {
    schema: String,
    pub inputs: TrainInputs,
    pub brain_sha256: String,
    evidence: [Pin; 5],
}

impl TrainQualification {
    pub fn verify(&self) -> Result<()> {
        ensure!(
            self.schema == "violet-x50-train-qualification-v1" && sha256(&self.brain_sha256),
            "invalid Train qualification schema or frozen brain digest"
        );
        verify_trajectory(&self.inputs, &self.brain_sha256, &self.evidence)
    }
}

pub fn verify_trajectory(
    inputs: &TrainInputs,
    brain: &str,
    [custody, authority, limits, stability, invariants]: &[Pin; 5],
) -> Result<()> {
    ensure!(
        custody.sha256 == inputs.custody_receipt_sha256
            && authority.sha256 == inputs.authority_sha256
            && inputs.custody_not_before_unix_seconds > 0
            && sha256(&inputs.train_shard_sha256)
            && sha256(&inputs.probe_sha256),
        "invalid Train input digests, custody timestamp, or authority pin"
    );
    authority.verify()?;
    let audit: Value = custody.read()?;
    let now = now_epoch()?;
    ensure!(
        audit["schema"] == "x50-custody-v1"
            && audit["shard_sha256"] == inputs.train_shard_sha256
            && audit["overlap_audit"].as_u64() == Some(0)
            && audit["audited_at_unix_seconds"]
                .as_u64()
                .is_some_and(|time| {
                    time > inputs.custody_not_before_unix_seconds && time <= now
                }),
        "stale or nonzero-overlap X-50 production custody receipt"
    );
    let references = audit["references"]
        .as_object()
        .context("missing audit references")?;
    for (name, min) in [
        ("real_conversations", 22),
        ("stateful_multi_turn_dev", 32),
        ("stateful_multi_turn_confirm", 64),
        ("sansio_48", 48),
        ("x17_held_families", 384),
        ("arc_agi_1", 396),
        ("arc_agi_2", 116),
        ("hle", 2158),
        ("custodian1024", 1024),
    ] {
        let group = references
            .get(name)
            .context("incomplete production custody references")?;
        ensure!(
            group["records_checked"].as_u64().is_some_and(|n| n >= min),
            "inadequate production custody coverage for {name}"
        );
    }
    ensure!(
        references
            .values()
            .all(|group| group["overlap"].as_u64() == Some(0)
                && group["records_checked"].as_u64().is_some_and(|n| n > 0)
                && group["sha256"].as_str().is_some_and(sha256)),
        "invalid production custody reference"
    );
    verify_stability(limits, stability, brain, &inputs.train_shard_sha256)?;
    let result: Value = invariants.read()?;
    ensure!(
        result["schema"] == "violet-x50-train-invariants-v1"
            && result["train_shard_sha256"] == inputs.train_shard_sha256
            && result["probe_sha256"] == inputs.probe_sha256
            && [
                "gradient_reach",
                "outcome_isolation",
                "matched_reconstruction",
                "held_family_separation"
            ]
            .into_iter()
            .all(|name| result["checks"][name].as_bool() == Some(true)),
        "Train trajectory and held-family checks remain open"
    );
    Ok(())
}

fn verify_stability(limits: &Pin, stability: &Pin, brain: &str, train: &str) -> Result<()> {
    let policy: Value = limits.read()?;
    let report: Value = stability.read()?;
    let below = |measurement: &Value, bound: &Value| {
        measurement
            .as_f64()
            .zip(bound.as_f64())
            .is_some_and(|(value, max)| value >= 0.0 && max > 0.0 && value <= max)
    };
    let depths = report["by_depth"]
        .as_array()
        .context("missing recurrence stability report")?;
    ensure!(
        policy["schema_version"].as_u64() == Some(1)
            && report["brain_sha256"] == brain
            && report["train_shard_sha256"] == train
            && report["policy_sha256"] == limits.sha256
            && below(
                &report["maximum_weight_spectral_bound"],
                &policy["maximum_linear_spectral_bound"]
            )
            && depths.len() == 32,
        "recurrent stability evidence differs from the frozen policy"
    );
    let minimum = policy["minimum_participation_ratio"]
        .as_f64()
        .filter(|&value| value > 1.0)
        .context("invalid participation ratio floor")?;
    for (i, reading) in depths.iter().enumerate() {
        ensure!(
            reading["depth"].as_u64() == Some(i as u64 + 1)
                && below(
                    &reading["workspace_max_abs"],
                    &policy["maximum_workspace_abs"]
                )
                && below(&reading["thought_max_abs"], &policy["maximum_thought_abs"])
                && below(
                    &reading["measured_amplification"],
                    &policy["maximum_rollout_amplification"]
                )
                && reading["participation_ratio"]
                    .as_f64()
                    .is_some_and(|value| value >= minimum),
            "recurrent limits failed at depth {}",
            i + 1
        );
    }
    Ok(())
}
