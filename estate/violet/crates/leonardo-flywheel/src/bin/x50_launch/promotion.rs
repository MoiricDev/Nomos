use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use super::admission::{Job, Pin, sha256};
use super::ledger::{Arm, Ledger, Stage, TRANCHE_CAP};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    decision: Pin,
    probe: Option<Pin>,
}

// The scorer has additional reporting fields that are not part of launch admission.
#[derive(Deserialize)]
struct Decision {
    schema: String,
    arm: Arm,
    stage: Stage,
    eligible: bool,
    checkpoint_sha256: String,
    phase0_receipt_sha256: String,
    pilot_decision_sha256: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    schema: String,
    arm: Arm,
    checkpoint_sha256: String,
    probe_sha256: String,
    phase0_receipt_sha256: String,
    window_steps: [u64; 3],
    window_loss: [f64; 3],
    measured_steps: u64,
    measured_centicu: u64,
}

impl Probe {
    fn gain(&self, tranche_centicu: u64) -> Result<Option<f64>> {
        let [step0, step1, step2] = self.window_steps;
        let [loss0, loss1, loss2] = self.window_loss;
        ensure!(
            self.schema == "violet-x50-continuation-probe-v1"
                && step0 < step1
                && step1 < step2
                && step1 - step0 == step2 - step1
                && self
                    .window_loss
                    .into_iter()
                    .all(|loss| loss.is_finite() && loss > 0.0)
                && self.measured_steps > 0
                && self.measured_centicu > 0,
            "continuation evidence needs two equal-step finite-loss windows and metered throughput"
        );
        let first = (loss0 - loss1) / loss0;
        let second = (loss1 - loss2) / loss1;
        let projected_steps = (u128::from(self.measured_steps) * u128::from(tranche_centicu))
            / u128::from(self.measured_centicu);
        if loss1 > 0.99 * loss0 || loss2 > 0.99 * loss1 || projected_steps == 0 {
            return Ok(None);
        }
        let gain_per_centicu = first.min(second) / (step2 - step1) as f64
            * self.measured_steps as f64
            / self.measured_centicu as f64;
        ensure!(
            gain_per_centicu.is_finite() && gain_per_centicu > 0.0,
            "invalid projected gain"
        );
        Ok(Some(gain_per_centicu))
    }
}

fn decision(pin: &Pin, arm: Arm, stage: Stage, checkpoint: &str, phase: &str) -> Result<Decision> {
    let decision: Decision = pin.read()?;
    ensure!(
        decision.schema == "violet-x50-funding-decision-v1"
            && decision.arm == arm
            && decision.stage == stage
            && decision.checkpoint_sha256 == checkpoint
            && decision.phase0_receipt_sha256 == phase,
        "independent funding decision describes a different run"
    );
    if stage != Stage::Pilot {
        ensure!(
            decision
                .pilot_decision_sha256
                .as_deref()
                .is_some_and(sha256),
            "full and continuation decisions must bind the pilot score"
        );
    }
    Ok(decision)
}

fn phase_digest(job: &Job) -> Result<&str> {
    Ok(&job
        .phase0
        .as_ref()
        .context("missing local promotion evidence")?
        .sha256)
}

pub fn verify_promotion(
    job: &Job,
    ledger: &Ledger,
    probe_sha256: &str,
    tranche: u64,
) -> Result<()> {
    match job.stage {
        Stage::Pilot => {
            ensure!(job.candidates.is_empty(), "pilots take no promotion inputs");
            ensure!(
                job.arm == Arm::T1 || ledger.stage_closed(Arm::T1, Stage::Pilot),
                "T1a must close before T2a"
            );
            let prior = ledger.latest_checkpoint(job.arm, Stage::Pilot);
            ensure!(
                prior.is_some() || job.max_minutes <= 10,
                "first pilot slice must be at most ten minutes"
            );
            bind_resume(job, prior)?;
        }
        Stage::Full => {
            ensure!(
                [Arm::T1, Arm::T2]
                    .into_iter()
                    .all(|arm| ledger.stage_closed(arm, Stage::Pilot)),
                "both pilots must close before full training"
            );
            let candidate = job
                .candidates
                .get(&job.arm)
                .context("pilot funding decision missing")?;
            ensure!(
                job.candidates.len() == 1 && candidate.probe.is_none(),
                "full run requires one pilot decision"
            );
            let pilot = ledger
                .latest_checkpoint(job.arm, Stage::Pilot)
                .context("pilot checkpoint missing")?;
            ensure!(
                decision(
                    &candidate.decision,
                    job.arm,
                    Stage::Pilot,
                    pilot,
                    phase_digest(job)?
                )?
                .eligible,
                "pilot did not clear its funding gates"
            );
            bind_resume(
                job,
                ledger
                    .latest_checkpoint(job.arm, Stage::Full)
                    .or(Some(pilot)),
            )?;
        }
        Stage::Extension => {
            ensure!(
                tranche <= TRANCHE_CAP,
                "continuation exceeds maximum tranche"
            );
            ensure!(job.candidates.len() <= 2, "invalid continuation portfolio");
            let mut best: Option<(Arm, f64, &str)> = None;
            for arm in [Arm::T1, Arm::T2] {
                if let Some((value, checkpoint)) =
                    extension_candidate(job, ledger, arm, probe_sha256, tranche)?
                    && best.is_none_or(|(_, old, _)| value > old)
                {
                    best = Some((arm, value, checkpoint));
                }
            }
            let (arm, _, checkpoint) = best.context("no arm qualifies for continuation")?;
            ensure!(
                arm == job.arm,
                "selected arm does not have the highest projected gain per CU"
            );
            bind_resume(job, Some(checkpoint))?;
        }
    }
    Ok(())
}

fn extension_candidate<'a>(
    job: &Job,
    ledger: &'a Ledger,
    arm: Arm,
    probe_sha256: &str,
    tranche: u64,
) -> Result<Option<(f64, &'a str)>> {
    ensure!(
        ledger.stage_closed(arm, Stage::Pilot),
        "both pilots must close before continuation"
    );
    let previous = ledger
        .latest_checkpoint(arm, Stage::Extension)
        .map(|ckpt| (Stage::Extension, ckpt))
        .or_else(|| {
            ledger
                .latest_checkpoint(arm, Stage::Full)
                .map(|ckpt| (Stage::Full, ckpt))
        });
    let candidate = job.candidates.get(&arm);
    let Some((stage, checkpoint)) = previous else {
        if let Some(pilot) = ledger.latest_checkpoint(arm, Stage::Pilot) {
            let candidate = candidate.context("omitted arm without full-stage decision")?;
            ensure!(
                candidate.probe.is_none(),
                "a pilot cannot qualify for continuation"
            );
            let pilot = decision(
                &candidate.decision,
                arm,
                Stage::Pilot,
                pilot,
                phase_digest(job)?,
            )?;
            ensure!(
                !pilot.eligible || ledger.stage_closed(arm, Stage::Full),
                "promoted arm must finish full training before continuation"
            );
        } else {
            ensure!(
                candidate.is_none(),
                "funding evidence has no campaign checkpoint"
            );
        }
        return Ok(None);
    };

    ensure!(
        ledger.stage_closed(arm, Stage::Full),
        "full training must close before continuation"
    );
    let candidate = candidate.context("continuation portfolio omits a trained arm")?;
    let result = decision(
        &candidate.decision,
        arm,
        stage,
        checkpoint,
        phase_digest(job)?,
    )?;
    if !result.eligible {
        ensure!(
            candidate.probe.is_none(),
            "probe evidence attached to a failed funding gate"
        );
        return Ok(None);
    }

    let probe: Probe = candidate
        .probe
        .as_ref()
        .context("missing metered Train-only probe evidence")?
        .read()?;
    ensure!(
        probe.arm == arm
            && probe.checkpoint_sha256 == checkpoint
            && probe.probe_sha256 == probe_sha256
            && probe.phase0_receipt_sha256 == phase_digest(job)?,
        "continuation probe differs from the frozen probe or latest checkpoint"
    );
    let checkpoint_step = ledger
        .checkpoint_step(checkpoint)
        .context("checkpoint step missing")?;
    ensure!(
        probe.window_steps[2] == checkpoint_step
            && probe.measured_steps <= checkpoint_step
            && (stage != Stage::Extension
                || ledger
                    .previous_continuation_step(arm)
                    .is_some_and(|step| probe.window_steps[0] >= step)),
        "continuation windows must end at the latest checkpoint and use fresh post-tranche readings"
    );
    Ok(probe.gain(tranche)?.map(|gain| (gain, checkpoint)))
}

fn bind_resume(job: &Job, checkpoint: Option<&str>) -> Result<()> {
    ensure!(
        job.resume_checkpoint_sha256.as_deref() == checkpoint,
        "training does not resume from the campaign's latest qualified checkpoint"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(loss: [f64; 3]) -> Probe {
        Probe {
            schema: "violet-x50-continuation-probe-v1".into(),
            arm: Arm::T1,
            checkpoint_sha256: String::new(),
            probe_sha256: String::new(),
            phase0_receipt_sha256: String::new(),
            window_steps: [100, 200, 300],
            window_loss: loss,
            measured_steps: 50,
            measured_centicu: 100,
        }
    }

    #[test]
    fn both_windows_and_at_least_one_projected_step_are_required() {
        assert!(probe([2.0, 1.9, 1.8]).gain(100).unwrap().is_some());
        assert!(probe([2.0, 1.99, 1.8]).gain(100).unwrap().is_none());
        assert!(probe([2.0, 1.9, 1.89]).gain(100).unwrap().is_none());
        assert!(probe([2.0, 1.9, 1.8]).gain(1).unwrap().is_none());
    }

    #[test]
    fn malformed_probe_cannot_authorize_spend() {
        let mut result = probe([2.0, 1.9, 1.8]);
        result.window_steps[2] = 301;
        assert!(result.gain(100).is_err());
        assert!(probe([2.0, f64::NAN, 1.8]).gain(100).is_err());
    }
}
