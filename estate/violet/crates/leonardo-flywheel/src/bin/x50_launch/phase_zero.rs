use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;

use super::admission::{Pin, sha256};
use super::train_inputs::{TrainInputs, verify_trajectory};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseZero {
    schema: String,
    qualified_phase0: Pin,
    gates: BTreeMap<String, Pin>,
    pub train_shard_sha256: String,
    pub custody_receipt_sha256: String,
    pub authority_sha256: String,
    pub probe_sha256: String,
    custody_not_before_unix_seconds: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Gate {
    schema: String,
    gate: String,
    passed: bool,
    evidence: Vec<Pin>,
}

impl PhaseZero {
    pub fn verify(&self) -> Result<String> {
        let required = [
            "controls_scoring",
            "session_memory",
            "trajectory_custody",
            "verification_rendering",
        ];
        ensure!(
            self.schema == "violet-x50-phase0-launch-v1"
                && [
                    &self.train_shard_sha256,
                    &self.custody_receipt_sha256,
                    &self.authority_sha256,
                    &self.probe_sha256
                ]
                .into_iter()
                .all(|digest| sha256(digest))
                && self.gates.keys().map(String::as_str).eq(required)
                && self.custody_not_before_unix_seconds > 0,
            "Phase 0 admission must contain all four passed gates and frozen inputs"
        );
        let local: Value = self.qualified_phase0.read()?;
        ensure!(
            local["schema"] == "violet-x50-phase0-local-v1"
                && local["status"] == "qualified"
                && local["cu_spent"].as_u64() == Some(0),
            "promotion requires the qualified local Phase 0 receipt"
        );

        let controls = self.evidence::<3>("controls_scoring")?;
        verify_controls(&local, controls)?;
        let [worker, output] = self.evidence::<2>("session_memory")?;
        let (metron, brain) = verify_rehearsal(&worker, &output)?;
        let [verification] = self.evidence::<1>("verification_rendering")?;
        verify_rendering(&verification, &metron)?;
        verify_trajectory(
            &self.train_inputs(),
            &brain,
            &self.evidence::<5>("trajectory_custody")?,
        )?;
        Ok(brain)
    }

    pub fn train_inputs(&self) -> TrainInputs {
        TrainInputs {
            train_shard_sha256: self.train_shard_sha256.clone(),
            custody_receipt_sha256: self.custody_receipt_sha256.clone(),
            authority_sha256: self.authority_sha256.clone(),
            probe_sha256: self.probe_sha256.clone(),
            custody_not_before_unix_seconds: self.custody_not_before_unix_seconds,
        }
    }

    fn evidence<const N: usize>(&self, kind: &str) -> Result<[Pin; N]> {
        let gate: Gate = self.gates[kind].read()?;
        ensure!(
            gate.schema == "violet-x50-phase0-gate-v1" && gate.gate == kind && gate.passed,
            "Phase 0 gate {kind} is incomplete"
        );
        gate.evidence
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid Phase 0 {kind} evidence arity"))
    }
}

fn verify_controls(local: &Value, [frozen, report, grading]: [Pin; 3]) -> Result<()> {
    let plan: Value = frozen.read()?;
    let paired: Value = report.read()?;
    let inputs: Value = grading.read()?;
    let cohort: Pin = serde_json::from_value(inputs["cohort"].clone())?;
    cohort.verify()?;
    ensure!(
        local["controls"]["frozen_sha256"] == frozen.sha256
            && plan["schema"] == "violet-x50-freeze-v1"
            && plan["candidates_sha256"] == cohort.sha256
            && plan["wall_ms"]
                .as_u64()
                .is_some_and(|ms| (1..=120_000).contains(&ms))
            && inputs["schema"] == "violet-x50-grading-inputs-v1"
            && paired["schema"] == "violet-x50-paired-report-v1"
            && paired["inputs_sha256"] == grading.sha256
            && paired["frozen_sha256"] == frozen.sha256,
        "Phase 0 controls do not bind their cohort, calibration freeze, and independent grades"
    );
    let arms = paired["arms"]
        .as_array()
        .context("missing matched control reports")?;
    let required = [
        "c0a",
        "c0b",
        "k1_search",
        "k32",
        "zero",
        "wrong_episode",
        "wrong_workspace",
        "wrong_titans",
    ];
    ensure!(
        arms.len() == required.len(),
        "expected eight matched control reports"
    );
    for (arm, expected) in arms.iter().zip(required) {
        ensure!(
            arm["arm"] == expected,
            "Phase 0 matched control missing {expected}"
        );
        let comparisons = arm["comparisons"]
            .as_array()
            .context("missing paired comparisons")?;
        let denominator = |suite, n| {
            comparisons.iter().any(|row| {
                row["suite"] == suite
                    && row["stratum"].is_null()
                    && row["n_paired"].as_u64() == Some(n)
                    && ["wins", "losses", "ties"]
                        .into_iter()
                        .try_fold(0u64, |total, field| total.checked_add(row[field].as_u64()?))
                        == Some(n)
            })
        };
        ensure!(
            denominator("dev", 32),
            "Phase 0 Dev cohort missing rows for {expected}"
        );
        if !expected.starts_with("wrong_") {
            ensure!(
                denominator("diagnostics", 22) && denominator("sans_io", 48),
                "Phase 0 diagnostic or SansIO cohort missing rows for {expected}"
            );
        }
    }
    Ok(())
}

fn verify_rehearsal(worker: &Pin, output: &Pin) -> Result<(String, String)> {
    let proof: Value = worker.read()?;
    let reply: Value = output.read_up_to(16 << 20)?;
    let gpu = &proof["gpu"];
    let bounded = |field, limit| {
        gpu[field]
            .as_u64()
            .is_some_and(|bytes| (1..=limit).contains(&bytes))
    };
    ensure!(
        proof["status"] == "passed"
            && proof["mode"] == "gpu"
            && proof["worker_exit"].as_u64() == Some(0)
            && gpu["profile"] == "x50-blade-rehearsal"
            && gpu["x50_slot"] == "qualification"
            && gpu["x50_candidate_exit"].as_u64() == Some(0)
            && gpu["x50_turns"].as_u64().is_some_and(|n| n >= 64)
            && gpu["x50_scenarios"].as_u64() == Some(1)
            && reply["scenario_count"].as_u64() == Some(1)
            && reply["total_turns"] == gpu["x50_turns"]
            && reply["error_turns"].as_u64() == Some(0)
            && reply["max_kv_growth_bytes"].as_u64() == Some(0)
            && gpu["x50_output_sha256"] == output.sha256
            && gpu["gate_sha256"].as_str().is_some_and(sha256)
            && gpu["final_bytes"].as_u64() == Some(0)
            && gpu["x50_swap_peak_bytes"].as_u64() == Some(0)
            && gpu["x50_titans_final_revision"]
                .as_u64()
                .is_some_and(|n| n > 0)
            && gpu["x50_kv_ring_bytes"].as_u64().is_some_and(|n| n > 0)
            && bounded("x50_dmem_peak_bytes", 3_072 << 20)
            && bounded("x50_child_rss_peak_bound_bytes", 3_584 << 20)
            && bounded("x50_titans_peak_bytes", 32 << 20),
        "Phase 0 rehearsal did not prove the CUDA, Titans, and memory envelope"
    );
    let metron = gpu["x50_artifact_sha256"]["metron_agent"]
        .as_str()
        .context("rehearsal verifier digest missing")?;
    let brain = gpu["x50_model_sha256"]["v5_weights"]
        .as_str()
        .context("rehearsal brain digest missing")?;
    ensure!(
        sha256(metron) && sha256(brain),
        "invalid rehearsal verifier or brain digest"
    );
    Ok((metron.into(), brain.into()))
}

fn verify_rendering(pin: &Pin, metron: &str) -> Result<()> {
    let result: Value = pin.read()?;
    ensure!(
        result["schema"] == "violet-x50-verifier-regressions-v1"
            && result["metron_sha256"] == metron
            && [
                "conflict_minimality",
                "registered_rust_repair",
                "semantic_preservation",
                "stale_receipt_refusal",
                "session_isolation",
                "verification_precedes_publication"
            ]
            .into_iter()
            .all(|name| result["checks"][name].as_bool() == Some(true)),
        "Phase 0 verifier and pre-render process regressions remain open"
    );
    Ok(())
}

#[cfg(test)]
#[path = "phase_zero_tests.rs"]
mod tests;
