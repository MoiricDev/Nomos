use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub const CAMPAIGN_CAP: u64 = 20_000;
pub const SHUTDOWN_RESERVE: u64 = 500;
pub const EXTENSION_CAP: u64 = 7_800;
pub const TRANCHE_CAP: u64 = 1_000;
pub const ACCOUNT_RESERVE: u64 = 5_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    T1,
    T2,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Pilot,
    Full,
    Extension,
}

pub fn stage_cap(arm: Arm, stage: Stage) -> u64 {
    match (arm, stage) {
        (Arm::T1, Stage::Pilot) => 1_200,
        (Arm::T2, Stage::Pilot) => 1_500,
        (Arm::T1, Stage::Full) => 4_000,
        (Arm::T2, Stage::Full) => 5_000,
        (_, Stage::Extension) => EXTENSION_CAP,
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reservation {
    pub session: String,
    pub job_sha256: String,
    pub arm: Arm,
    pub stage: Stage,
    pub ceiling: u64,
    pub step_limit: u64,
    pub step_floor: u64,
    pub run_manifest_sha256: String,
    pub balance_before: u64,
    pub reconcile_after_epoch: u64,
    pub final_slice: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Attempt {
    pub reserved: Reservation,
    pub charge: u64,
    pub balance_after: u64,
    pub conservative: bool,
    pub checkpoint: Option<Checkpoint>,
    pub closed: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub sha256: String,
    pub step: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    schema: String,
    pub preregistration_sha256: Option<String>,
    pub phase0_sha256: Option<String>,
    pub train_qualification_sha256: Option<String>,
    pub observed_balance: Option<u64>,
    pub pending: Option<Reservation>,
    pub attempts: Vec<Attempt>,
    pub closed_stages: BTreeMap<String, String>,
}

impl Default for Ledger {
    fn default() -> Self {
        Self {
            schema: "violet-x50-colab-ledger-v1".into(),
            preregistration_sha256: None,
            phase0_sha256: None,
            train_qualification_sha256: None,
            observed_balance: None,
            pending: None,
            attempts: Vec::new(),
            closed_stages: BTreeMap::new(),
        }
    }
}

impl Ledger {
    fn total(&self) -> u64 {
        self.attempts
            .iter()
            .fold(0u64, |sum, attempt| sum.saturating_add(attempt.charge))
    }

    pub fn portfolio_spend(&self, arm: Arm, stage: Stage) -> u64 {
        self.attempts
            .iter()
            .filter(|entry| {
                entry.reserved.stage == stage
                    && (stage == Stage::Extension || entry.reserved.arm == arm)
            })
            .fold(0u64, |sum, attempt| sum.saturating_add(attempt.charge))
    }

    pub fn stage_closed(&self, arm: Arm, stage: Stage) -> bool {
        self.closed_stages.contains_key(&stage_key(arm, stage))
            || self.attempts.iter().any(|attempt| {
                attempt.reserved.arm == arm && attempt.reserved.stage == stage && attempt.closed
            })
    }

    pub fn close_stage(&mut self, arm: Arm, stage: Stage, reason: String) -> Result<()> {
        ensure!(self.pending.is_none(), "an allocation remains unsettled");
        ensure!(
            stage != Stage::Extension
                && !self.stage_closed(arm, stage)
                && self
                    .attempts
                    .iter()
                    .any(|entry| entry.reserved.arm == arm && entry.reserved.stage == stage),
            "only an attempted open pilot or full stage can be closed"
        );
        ensure!(
            !reason.trim().is_empty() && reason.len() <= 512,
            "record a stage stop reason"
        );
        self.closed_stages.insert(stage_key(arm, stage), reason);
        Ok(())
    }

    pub fn checkpoint_step(&self, checkpoint: &str) -> Option<u64> {
        self.attempts
            .iter()
            .rev()
            .filter_map(|a| a.checkpoint.as_ref())
            .find(|entry| entry.sha256 == checkpoint)
            .map(|entry| entry.step)
    }

    pub fn latest_checkpoint(&self, arm: Arm, stage: Stage) -> Option<&str> {
        self.attempts.iter().rev().find_map(|attempt| {
            (attempt.reserved.arm == arm && attempt.reserved.stage == stage)
                .then_some(attempt.checkpoint.as_ref())
                .flatten()
                .map(|entry| entry.sha256.as_str())
        })
    }

    pub fn previous_continuation_step(&self, arm: Arm) -> Option<u64> {
        self.attempts
            .iter()
            .rev()
            .filter(|attempt| {
                attempt.reserved.arm == arm && attempt.reserved.stage == Stage::Extension
            })
            .filter_map(|a| a.checkpoint.as_ref())
            .nth(1)
            .map(|entry| entry.step)
            .or_else(|| {
                self.latest_checkpoint(arm, Stage::Full)
                    .and_then(|sha| self.checkpoint_step(sha))
            })
    }

    pub fn check_budget(&self, arm: Arm, stage: Stage, ceiling: u64) -> Result<()> {
        ensure!(
            self.pending.is_none(),
            "previous allocation requires reconciliation"
        );
        ensure!(
            self.attempts
                .iter()
                .all(|entry| entry.charge <= entry.reserved.ceiling),
            "a settled charge exceeded its reservation; campaign is stopped"
        );
        ensure!(ceiling > 0, "zero-CU reservations are invalid");
        ensure!(
            self.total().saturating_add(ceiling) <= CAMPAIGN_CAP - SHUTDOWN_RESERVE,
            "reservation consumes the campaign shutdown reserve"
        );
        ensure!(
            self.portfolio_spend(arm, stage).saturating_add(ceiling) <= stage_cap(arm, stage),
            "reservation exceeds the {:?} {:?} stage allowance",
            arm,
            stage
        );
        if stage == Stage::Extension {
            ensure!(ceiling <= TRANCHE_CAP, "continuation tranche exceeds 10 CU");
        } else {
            ensure!(
                !self.stage_closed(arm, stage),
                "training stage already closed"
            );
        }
        Ok(())
    }

    pub fn reserve(
        &mut self,
        reservation: Reservation,
        preregistration_sha256: &str,
        train_qualification_sha256: &str,
        phase0_sha256: Option<&str>,
    ) -> Result<()> {
        self.check_budget(reservation.arm, reservation.stage, reservation.ceiling)?;
        ensure!(
            reservation.balance_before >= reservation.ceiling + ACCOUNT_RESERVE,
            "reservation consumes the Colab account reserve"
        );
        ensure!(
            self.observed_balance
                .is_none_or(|balance| balance == reservation.balance_before),
            "balance changed since the last reconciliation"
        );
        ensure!(
            self.attempts.iter().all(|attempt| {
                attempt.reserved.session != reservation.session
                    && attempt.reserved.job_sha256 != reservation.job_sha256
            }),
            "session or immutable job has already been used"
        );
        if let Some(pinned) = &self.preregistration_sha256 {
            ensure!(pinned == preregistration_sha256, "preregistration changed");
        }
        if let Some(pinned) = &self.train_qualification_sha256 {
            ensure!(
                pinned == train_qualification_sha256,
                "Train qualification changed"
            );
        }
        if let Some(pinned) = &self.phase0_sha256 {
            ensure!(
                Some(pinned.as_str()) == phase0_sha256,
                "promotion snapshot changed"
            );
        }
        ensure!(
            self.attempts.first().is_none_or(
                |first| first.reserved.run_manifest_sha256 == reservation.run_manifest_sha256
            ),
            "T1 and T2 must share the same frozen trainer manifest"
        );
        self.preregistration_sha256 = Some(preregistration_sha256.into());
        self.train_qualification_sha256 = Some(train_qualification_sha256.into());
        self.phase0_sha256 = phase0_sha256.map(str::to_owned);
        self.pending = Some(reservation);
        Ok(())
    }

    pub fn settle(
        &mut self,
        balance: u64,
        checkpoint: Option<Checkpoint>,
        conservative: bool,
    ) -> Result<()> {
        let reserved = self.pending.as_ref().context("no pending allocation")?;
        let observed = reserved
            .balance_before
            .checked_sub(balance)
            .context("Colab balance increased during settlement")?;
        let charge = if conservative {
            observed.max(reserved.ceiling)
        } else {
            observed
        };
        let closed = reserved.final_slice
            && checkpoint
                .as_ref()
                .is_some_and(|entry| entry.step == reserved.step_limit);
        self.observed_balance = Some(balance);
        self.attempts.push(Attempt {
            reserved: self.pending.take().unwrap(),
            charge,
            balance_after: balance,
            conservative,
            checkpoint,
            closed,
        });
        Ok(())
    }

    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == "violet-x50-colab-ledger-v1",
            "invalid ledger schema"
        );
        let mut sessions = BTreeSet::new();
        let mut jobs = BTreeSet::new();
        for entry in self
            .attempts
            .iter()
            .map(|a| &a.reserved)
            .chain(self.pending.iter())
        {
            ensure!(
                sessions.insert(&entry.session) && jobs.insert(&entry.job_sha256),
                "campaign ledger has conflicting reservations"
            );
        }
        Ok(())
    }
}

fn stage_key(arm: Arm, stage: Stage) -> String {
    format!("{arm:?}/{stage:?}")
}

pub fn now_epoch() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
