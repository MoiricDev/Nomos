use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::runner::{Frozen, load_frozen, load_manifest, predict};
use super::types::{Arm, Manifest, Pin, candidate_path, hex_digest, read, verify_sha};

pub(super) const REGISTRATION_SCHEMA: &str = "violet-x50-translator-v1";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Stage {
    Pilot,
    Full,
    Extension,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Donor {
    weights: Pin,
    tokenizer: Pin,
    config: Pin,
    generation_config: Pin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registration {
    pub schema: String,
    pub arm: Arm,
    pub stage: Stage,
    pub revisions: BTreeMap<String, String>,
    pub phase0_receipt: Pin,
    pub base_manifest: Pin,
    pub frozen: Pin,
    pub rubric_sha256: String,
    pub binary: Pin,
    pub adapter: Pin,
    pub checkpoint_manifest: Pin,
    pub donor: Donor,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PhaseZero {
    schema: String,
    gates: BTreeMap<String, Pin>,
    train_shard_sha256: String,
    custody_receipt_sha256: String,
    probe_sha256: String,
    qualified_phase0: Pin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PhaseZeroGate {
    schema: String,
    gate: String,
    passed: bool,
    evidence: Vec<Pin>,
}

fn verify_phase_zero(pin: &Pin, frozen: &Pin) -> Result<()> {
    let phase: PhaseZero = pin.read()?;
    let required = [
        "controls_scoring",
        "session_memory",
        "trajectory_custody",
        "verification_rendering",
    ];
    ensure!(
        phase.schema == "violet-x50-phase0-launch-v1"
            && [
                &phase.train_shard_sha256,
                &phase.custody_receipt_sha256,
                &phase.probe_sha256
            ]
            .into_iter()
            .all(|digest| hex_digest(digest, 64))
            && phase.gates.keys().map(String::as_str).eq(required),
        "translator registration requires all four Phase 0 launch gates"
    );
    for (name, pin) in phase.gates {
        let gate: PhaseZeroGate = pin.read()?;
        ensure!(
            gate.schema == "violet-x50-phase0-gate-v1"
                && gate.gate == name
                && gate.passed
                && !gate.evidence.is_empty(),
            "translator registration has unqualified Phase 0 gate {name}"
        );
        if name == "controls_scoring" {
            ensure!(
                gate.evidence
                    .iter()
                    .any(|pin| pin.path == frozen.path && pin.sha256 == frozen.sha256),
                "Phase 0 matched controls use a different frozen budget"
            );
        }
    }
    let local: Value = phase.qualified_phase0.read()?;
    ensure!(
        local["schema"] == "violet-x50-phase0-local-v1"
            && local["status"] == "qualified"
            && local["cu_spent"] == 0
            && local["controls"]["frozen_sha256"] == frozen.sha256,
        "translator registration requires matching successful local Phase 0 evidence"
    );
    Ok(())
}

pub(super) fn variants(arm: Arm) -> Result<[Arm; 3]> {
    match arm {
        Arm::T1 => Ok([Arm::T1, Arm::T1WrongEpisode, Arm::T1Zero]),
        Arm::T2 => Ok([Arm::T2, Arm::T2WrongEpisode, Arm::T2Zero]),
        _ => anyhow::bail!("expected X-50 translator t1 or t2"),
    }
}

impl Registration {
    pub(super) fn load(path: &Path, expected_sha: &str) -> Result<Self> {
        candidate_path(path)?;
        ensure!(
            path.metadata()?.len() <= 1 << 20,
            "registration exceeds 1 MiB"
        );
        verify_sha(path, expected_sha)?;
        let registration: Self = read(path)?;
        ensure!(
            registration.schema == REGISTRATION_SCHEMA,
            "invalid X-50 translator registration"
        );
        variants(registration.arm)?;
        ensure!(
            registration.revisions.len() == 3
                && ["barb", "metron", "violet"]
                    .into_iter()
                    .all(|repo| registration
                        .revisions
                        .get(repo)
                        .is_some_and(|sha| hex_digest(sha, 40))),
            "translator registration requires immutable executable source revisions"
        );
        ensure!(
            hex_digest(&registration.rubric_sha256, 64),
            "invalid independent rubric digest"
        );
        for pin in [
            &registration.phase0_receipt,
            &registration.base_manifest,
            &registration.frozen,
            &registration.binary,
            &registration.adapter,
            &registration.checkpoint_manifest,
            &registration.donor.weights,
            &registration.donor.tokenizer,
            &registration.donor.config,
            &registration.donor.generation_config,
        ] {
            candidate_path(&pin.path)?;
            pin.verify()?;
        }
        let checkpoint: Value = registration.checkpoint_manifest.read()?;
        registration.verify_checkpoint(&checkpoint)?;
        Ok(registration)
    }

    fn verify_checkpoint(&self, checkpoint: &Value) -> Result<()> {
        ensure!(
            self.checkpoint_manifest.path.parent() == self.adapter.path.parent()
                && self
                    .checkpoint_manifest
                    .path
                    .file_name()
                    .is_some_and(|name| name == "manifest.json")
                && self
                    .adapter
                    .path
                    .file_name()
                    .is_some_and(|name| name == "adapters.safetensors")
                && checkpoint["schema"] == "barb.x50.adapter-checkpoint.v1"
                && checkpoint["adapters_sha256"] == self.adapter.sha256
                && checkpoint["arm"] == serde_json::to_value(self.arm)?
                && checkpoint["brain_sha256"]
                    == "802b7555eb05af2f28f2e8aba390d520867447c888815c5360db04ec2aed24c1"
                && checkpoint["donor_sha256"] == self.donor.weights.sha256
                && checkpoint["donor_tokenizer_sha256"] == self.donor.tokenizer.sha256
                && checkpoint["global_step"]
                    .as_u64()
                    .is_some_and(|step| step > 0),
            "checkpoint manifest does not bind to the registered translator adapter"
        );
        Ok(())
    }

    pub(super) fn base(&self) -> Result<(Manifest, Frozen)> {
        let frozen = load_frozen(
            &self.base_manifest.path,
            &self.frozen.path,
            &self.frozen.sha256,
        )?;
        let m = load_manifest(&self.base_manifest.path)?;
        verify_phase_zero(&self.phase0_receipt, &self.frozen)?;
        ensure!(
            frozen.candidates_sha256 == m.candidates.sha256
                && self.base_manifest.sha256 == frozen.manifest_sha256
                && self.revisions.get("metron") == m.revisions.get("metron"),
            "translator registration differs from the Phase 0 cohort or compute budget"
        );
        Ok((m, frozen))
    }

    fn engine(&self, m: &mut Manifest) -> Result<()> {
        let mut engine = m.engines[&Arm::K32].clone();
        let dir = self
            .donor
            .config
            .path
            .parent()
            .context("missing donor directory")?;
        ensure!(
            self.donor.config.path == dir.join("config.json")
                && self.donor.tokenizer.path == dir.join("tokenizer.json")
                && self.donor.weights.path == dir.join("model.safetensors")
                && self.donor.generation_config.path == dir.join("generation_config.json"),
            "translator donor must pin canonical model files"
        );
        let name = match self.arm {
            Arm::T1 => {
                for donor_pin in [
                    &self.donor.config,
                    &self.donor.tokenizer,
                    &self.donor.weights,
                    &self.donor.generation_config,
                ] {
                    ensure!(
                        std::iter::once(&engine.tokenizer)
                            .chain(&engine.auxiliary_files)
                            .any(|base| base.path == donor_pin.path
                                && base.sha256 == donor_pin.sha256),
                        "T1 donor must use the pinned Phase 0 Qwen"
                    );
                }
                "t1"
            }
            Arm::T2 => {
                ensure!(
                    self.donor.weights.sha256
                        == "59c1a005f4b672bdd3bbdab6258b283dff3b87bab5cc4bbc0d479e8388f77b6e"
                        && self.donor.tokenizer.sha256
                            == "4f3ead5ffbb2abfb9e51757b104af5174f59c994ff3b2ca715d344dc66ee1f4e"
                        && self.donor.config.sha256
                            == "fcd627396dda21d8f93425a6c18f1be20cd6bfe219f5e939fd33ba8357d7a1d9"
                        && self.donor.generation_config.sha256
                            == "c269052c80cbb710726e30ad35c24172486bd1be17c64681a2230cafc5057119",
                    "T2 donor must use the pinned Open-dCoder snapshot"
                );
                "t2"
            }
            _ => anyhow::bail!("expected X-50 translator t1 or t2"),
        };
        engine.binary = self.binary.clone();
        engine.arguments.extend([
            "--x50-translator".into(),
            name.into(),
            "--x50-adapters".into(),
            path_argument(&self.adapter.path)?,
            "--x50-adapters-sha256".into(),
            self.adapter.sha256.clone(),
            "--x50-donor-dir".into(),
            path_argument(dir)?,
        ]);
        engine.auxiliary_files.extend([
            self.adapter.clone(),
            self.donor.weights.clone(),
            self.donor.config.clone(),
            self.donor.tokenizer.clone(),
            self.donor.generation_config.clone(),
        ]);
        m.engines.insert(self.arm, engine);
        Ok(())
    }
}

fn path_argument(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .with_context(|| format!("path is not valid UTF-8: {}", path.display()))
}

pub fn translator_run(
    registration_path: &Path,
    registration_sha: &str,
    arm: Arm,
    out: &Path,
) -> Result<()> {
    let registration = Registration::load(registration_path, registration_sha)?;
    ensure!(
        variants(registration.arm)?.contains(&arm),
        "prediction arm does not match the registered translator"
    );
    let (mut m, frozen) = registration.base()?;
    registration.engine(&mut m)?;
    predict(
        &m,
        &frozen,
        &registration.frozen.sha256,
        registration_sha,
        arm,
        out,
    )
}
