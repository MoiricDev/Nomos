use std::collections::BTreeSet;

use anyhow::{Context, Result, ensure};
use serde_json::Value;

use super::super::cohort::Suite;
use super::super::runner::Predictions;
use super::super::translator::Registration;
use super::super::types::{Pin, hex_digest};

const MIB: u64 = 1 << 20;
const T2_CUTOFF_US: u64 = 2_500_000;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Blade {
    device: String,
    driver: String,
    toolkit: String,
}

pub(super) fn verify_worker(
    worker: &Pin,
    prediction: &Pin,
    arm: &str,
    p: &Predictions,
    registration: Option<&Registration>,
) -> Result<Blade> {
    ensure!(
        worker.path.metadata()?.len() <= 256 << 10,
        "worker receipt exceeds 256 KiB"
    );
    let worker: Value = worker.read()?;
    let gpu = &worker["gpu"];
    let peak = gpu["x50_dmem_peak_bytes"].as_u64();
    let rss = gpu["x50_child_rss_peak_bound_bytes"].as_u64();
    let stage = if let Some(r) = registration {
        ensure!(
            gpu["x50_phase0_receipt_sha256"] == r.phase0_receipt.sha256
                && gpu["x50_checkpoint_sha256"] == r.checkpoint_manifest.sha256
                && gpu["x50_adapter_sha256"] == r.adapter.sha256,
            "Blade worker used different trained checkpoint provenance for {arm}"
        );
        "translator-run"
    } else {
        "run"
    };
    ensure!(
        worker["mode"] == "gpu"
            && worker["status"] == "passed"
            && worker["worker_exit"] == 0
            && worker["hard_mib"] == 3584
            && worker["physical_cores"] == 4
            && gpu["profile"] == "x50-blade-controls"
            && gpu["x50_stage"] == stage
            && gpu["x50_candidate_exit"] == 0
            && gpu["x50_arm"] == arm
            && gpu["x50_output"].as_str() == prediction.path.to_str()
            && gpu["x50_output_sha256"] == prediction.sha256
            && gpu["x50_manifest_sha256"] == p.manifest_sha256
            && gpu["x50_frozen_sha256"] == p.frozen_sha256
            && gpu["x50_candidate_cohort_sha256"] == p.candidates_sha256
            && gpu["x50_prediction_rows"].as_u64() == Some(p.rows.len() as u64)
            && gpu["x50_prediction_failures"].as_u64()
                == Some(p.rows.iter().filter(|row| row.error.is_some()).count() as u64)
            && gpu["gate_sha256"]
                .as_str()
                .is_some_and(|s| hex_digest(s, 64))
            && gpu["x50_dmem_peak_source"] == "dmem.peak"
            && gpu["x50_child_rss_peak_source"] == "RUSAGE_CHILDREN"
            && peak.is_some_and(|v| (1..=3072 * MIB).contains(&v))
            && rss.is_some_and(|v| (1..=3584 * MIB).contains(&v))
            && gpu["x50_swap_peak_bytes"] == 0
            && gpu["final_bytes"] == 0,
        "missing compliant Blade worker evidence for {arm}"
    );
    let identity = |key: &str| -> Result<String> {
        Ok(gpu[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .with_context(|| format!("missing Blade {key}"))?
            .to_owned())
    };
    Ok(Blade {
        device: identity("uuid")?,
        driver: identity("driver")?,
        toolkit: identity("toolkit_version")?,
    })
}

pub(super) fn warm_p95(p: &Predictions, wall_us: u64) -> Result<u64> {
    let mut elapsed: Vec<_> = p
        .rows
        .iter()
        .map(|row| {
            if row.error.is_some() || row.response.is_none() {
                row.elapsed_us
                    .max(wall_us.saturating_add(1))
                    .max(T2_CUTOFF_US + 1)
            } else {
                row.elapsed_us
            }
        })
        .collect();
    ensure!(!elapsed.is_empty(), "missing warm turn samples");
    elapsed.sort_unstable();
    Ok(elapsed[(elapsed.len() * 95).div_ceil(100) - 1])
}

pub(super) fn rendered_episodes(p: &Predictions) -> BTreeSet<(Suite, String)> {
    p.rows
        .iter()
        .filter(|row| {
            row.error.is_none()
                && row.response.as_ref().is_some_and(|reply| {
                    reply["trace"]["route"] == "direct"
                        && reply["telemetry"]["generated_tokens"]
                            .as_array()
                            .is_some_and(|tokens| !tokens.is_empty())
                })
        })
        .map(|row| (row.suite, row.episode.clone()))
        .collect()
}

pub(super) fn verify_traces(p: &Predictions) -> Result<()> {
    let mut kv_bytes = None;
    for row in &p.rows {
        let Some(reply) = &row.response else { continue };
        let trace = &reply["trace"];
        let stages = trace["stages"]
            .as_array()
            .context("missing trained turn trace")?;
        let ordered = |sequence: &[&str]| -> bool {
            let mut remaining = sequence.iter();
            let mut next = remaining.next();
            for stage in stages {
                if next.is_some_and(|token| stage.as_str() == Some(*token)) {
                    next = remaining.next();
                }
            }
            next.is_none()
        };
        let plan = [
            "deliberated",
            "plan_frozen",
            "fidelity_checked",
            "state_published",
        ];
        ensure!(
            ordered(&plan)
                && trace["titans_bytes"]
                    .as_u64()
                    .is_some_and(|n| n <= 32 * MIB),
            "trained trace lacks ordered fidelity or bounded Titans memory"
        );
        if trace["route"] == "verify" {
            ensure!(
                ordered(&[
                    "submitted",
                    "checked",
                    "witness_injected",
                    "plan_frozen",
                    "fidelity_checked",
                    "state_published"
                ]) && trace["checked_proposal_digest"]
                    .as_str()
                    .is_some_and(|s| hex_digest(s, 64))
                    && trace["checked_outcome"].is_object(),
                "verified trained turn lacks bound evidence before rendering"
            );
        }
        let ring = trace["kv_ring_bytes"]
            .as_u64()
            .context("missing KV memory size")?;
        ensure!(
            kv_bytes.is_none_or(|previous| previous == ring)
                && reply["telemetry"]["kv_growth_bytes"] == 0,
            "trained turns changed the fixed KV ring allocation"
        );
        kv_bytes = Some(ring);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::super::{runner::Row, types::Arm};
    use super::*;

    #[test]
    fn warm_tail_counts_failed_turns_even_under_a_short_common_deadline() {
        let predictions = Predictions {
            schema: String::new(),
            arm: Arm::T2,
            frozen_sha256: String::new(),
            manifest_sha256: String::new(),
            candidates_sha256: String::new(),
            rows: (0..15)
                .map(|i| Row {
                    episode: "episode".into(),
                    suite: Suite::Dev,
                    stratum: "dev".into(),
                    turn: i,
                    input_sha256: String::new(),
                    elapsed_us: 10,
                    error: (i == 14).then_some("timeout".into()),
                    response: (i != 14).then_some(Value::Null),
                })
                .collect(),
        };
        assert_eq!(warm_p95(&predictions, 80).unwrap(), T2_CUTOFF_US + 1);
    }
    #[test]
    fn coherence_sample_requires_actual_translator_tokens() {
        let row = |episode: &str, route: &str, tokens: Vec<u32>| Row {
            episode: episode.into(),
            suite: Suite::Dev,
            stratum: "dev".into(),
            turn: 0,
            input_sha256: String::new(),
            elapsed_us: 1,
            error: None,
            response: Some(serde_json::json!({
                "trace": {"route": route},
                "telemetry": {"generated_tokens": tokens}
            })),
        };
        let p = Predictions {
            schema: String::new(),
            arm: Arm::T2,
            frozen_sha256: String::new(),
            manifest_sha256: String::new(),
            candidates_sha256: String::new(),
            rows: vec![
                row("typed_exact_reply", "direct", vec![]),
                row("verified_exact_reply", "verify", vec![]),
                row("translated_reply", "direct", vec![128]),
            ],
        };
        assert_eq!(
            rendered_episodes(&p),
            BTreeSet::from([(Suite::Dev, "translated_reply".to_owned())])
        );
    }
}
