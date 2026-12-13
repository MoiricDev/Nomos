//! Pure application-layer offload driver over [`nomos_core::offload`],
//! [`nomos_store::OffloadLedger`], and [`nomos_cloud::CloudSubstrate`].
//!
//! Enforces the commit-before-RPC invariant: [`plan_and_admit_launch`] reads
//! [`BudgetSnapshot`], evaluates K4 budget admission, steps [`step_offload`],
//! and persists [`OffloadTransition`] atomically before returning any
//! [`OffloadEffect::ProvisionInstance`] effect.

use std::fmt;

use nomos_cloud::{CloudError, CloudSubstrate, ScopedCloudResource};
use nomos_core::lease::Lease;
use nomos_core::offload::budget::{
    BudgetDecision, BudgetSnapshot, evaluate_admission, reserve_secs, worst_case_reservation_uusd,
};
use nomos_core::offload::fsm::{
    ClockReading, Event, Lease as FsmLease, OffloadEffect, OffloadInput, OffloadState, State,
    step_offload,
};
use nomos_core::offload::profiles::{ProfileSpec, lookup_profile};
use nomos_core::offload::scope::{
    LEGACY_MANAGED_LABEL_KEY, MANAGED_LABEL_KEY, ResourceClass, classify_resource, is_valid_job_id,
};
use nomos_core::time::ClockStamp;
use nomos_store::{OffloadLedger, OffloadTransition, StoreError};

/// Request parameters for [`plan_and_admit_launch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlanRequest {
    /// Unique job identifier (`<job>` in `offload-<job>`).
    pub job_id: String,
    /// Spot machine profile name from [`nomos_core::offload::profiles::PROFILES`].
    pub profile_name: String,
    /// Requested runtime cap in minutes (`1..=profile.hard_cap_mins`).
    pub mins: u32,
    /// Billing month key (for example `"2026-12"`).
    pub month: String,
    /// Billing day key (for example `"2026-12-12"`).
    pub day: String,
    /// Day of month (`1..=31`) used for trajectory smoothing.
    pub day_of_month: u32,
    /// Current suspend- and reboot-aware clock stamp.
    pub now: ClockStamp,
}

/// Outcome of [`plan_and_admit_launch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchAdmissionOutcome {
    /// Job identifier from the request.
    pub job_id: String,
    /// Matched Spot hardware profile.
    pub profile: &'static ProfileSpec,
    /// Budget snapshot observed before admission.
    pub snapshot: BudgetSnapshot,
    /// Budget gate decision (`Admit` or `Reject`).
    pub decision: BudgetDecision,
    /// Persisted next [`OffloadState`] when admitted; `None` when rejected.
    pub next_state: Option<OffloadState>,
    /// Validated effects to dispatch after atomic commit (empty when rejected).
    pub effects: Vec<OffloadEffect>,
}

/// Errors returned by [`plan_and_admit_launch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchPlanError {
    /// Requested Spot profile is not in the compiled table.
    UnknownProfile(String),
    /// Requested job identifier violates `offload-<job>` naming rules.
    InvalidJobId(String),
    /// Requested duration is zero or exceeds the profile's `hard_cap_mins`.
    InvalidDuration {
        /// Requested minutes.
        mins: u32,
        /// Profile hard cap in minutes.
        hard_cap_mins: u32,
    },
    /// Ledger read or atomic commit failed; no RPC effect is emitted.
    Store(StoreError),
    /// FSM rejected the admission transition.
    InvalidTransition {
        /// Source FSM state.
        from: State,
        /// Rejected lifecycle event.
        event: Event,
    },
}

impl fmt::Display for LaunchPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownProfile(name) => write!(f, "unknown Spot profile: `{name}`"),
            Self::InvalidJobId(id) => write!(f, "invalid offload job id: `{id}`"),
            Self::InvalidDuration {
                mins,
                hard_cap_mins,
            } => write!(f, "invalid duration {mins}m (must be 1..={hard_cap_mins}m)"),
            Self::Store(err) => write!(f, "ledger error: {err}"),
            Self::InvalidTransition { from, event } => {
                write!(f, "invalid offload transition: {from:?} + {event:?}")
            }
        }
    }
}

impl std::error::Error for LaunchPlanError {}

impl From<StoreError> for LaunchPlanError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

/// Classified audit report over observed cloud resources.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScopedAuditReport {
    /// Resources on [`nomos_core::offload::scope::HARD_DENY_LIST`].
    pub deny_listed: Vec<ScopedCloudResource>,
    /// Dual-checked `nomos-offload` managed resources.
    pub scoped_managed: Vec<ScopedCloudResource>,
    /// Legacy `offload-port` / `managed-by` resources (audit only).
    pub legacy_audit_only: Vec<ScopedCloudResource>,
    /// Unlabeled or mismatched resources (audit warning only).
    pub unlabeled_audit_warn: Vec<ScopedCloudResource>,
}

fn clock_reading(stamp: ClockStamp) -> ClockReading {
    let bytes = stamp.boot_id_hash.as_bytes();
    let boot_id_hash = u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]);
    ClockReading {
        boot_id_hash,
        boottime_ns: stamp.boottime_ns,
        wall_epoch_secs: stamp.wall_epoch_secs,
    }
}

/// Plans, budget-gates, and atomically commits a Spot offload launch before any
/// external cloud RPC is dispatched.
///
/// Complexity: $O(\lvert P \rvert) = O(1)$ plus one [`OffloadLedger::read_budget_snapshot`]
/// and at most one [`OffloadLedger::commit_transition_atomically`]. Auxiliary space: $O(1)$.
pub fn plan_and_admit_launch<L: OffloadLedger>(
    ledger: &mut L,
    req: &LaunchPlanRequest,
) -> Result<LaunchAdmissionOutcome, LaunchPlanError> {
    if !is_valid_job_id(&req.job_id) {
        return Err(LaunchPlanError::InvalidJobId(req.job_id.clone()));
    }
    let profile = lookup_profile(&req.profile_name)
        .ok_or_else(|| LaunchPlanError::UnknownProfile(req.profile_name.clone()))?;
    if req.mins == 0 || req.mins > profile.hard_cap_mins {
        return Err(LaunchPlanError::InvalidDuration {
            mins: req.mins,
            hard_cap_mins: profile.hard_cap_mins,
        });
    }

    let worst_case_uusd = worst_case_reservation_uusd(profile.spot_uusd_per_sec, req.mins);
    let snapshot = ledger.read_budget_snapshot(&req.month, &req.day)?;
    let decision = evaluate_admission(&snapshot, worst_case_uusd, req.day_of_month);

    let BudgetDecision::Admit {
        worst_case_uusd: reserved_uusd,
        ..
    } = decision
    else {
        return Ok(LaunchAdmissionOutcome {
            job_id: req.job_id.clone(),
            profile,
            snapshot,
            decision,
            next_state: None,
            effects: Vec::new(),
        });
    };

    let lease_secs = reserve_secs(req.mins);
    let expires = ClockStamp {
        boot_id_hash: req.now.boot_id_hash,
        boottime_ns: req
            .now
            .boottime_ns
            .saturating_add(lease_secs.saturating_mul(1_000_000_000)),
        wall_epoch_secs: req.now.wall_epoch_secs.saturating_add(lease_secs),
    };
    let expires_reading = clock_reading(expires);
    let fsm_lease = FsmLease {
        boot_id_hash: expires_reading.boot_id_hash,
        expires_boottime_ns: expires.boottime_ns,
        expires_wall_secs: expires.wall_epoch_secs,
    };
    let lease = Lease {
        id: format!("offload-{}", req.job_id),
        owner: req.job_id.clone(),
        generation: 1,
        expires,
        reserved_micro_usd: reserved_uusd,
    };

    let initial = OffloadState::new(Some(fsm_lease));
    let stepped = step_offload(
        &initial,
        OffloadInput::Event {
            event: Event::BudgetAdmitted,
            now: clock_reading(req.now),
        },
    );
    if stepped.state.state != State::Admitted {
        return Err(LaunchPlanError::InvalidTransition {
            from: initial.state,
            event: Event::BudgetAdmitted,
        });
    }

    let transition = OffloadTransition {
        job_id: req.job_id.clone(),
        month: req.month.clone(),
        day: req.day.clone(),
        next_state: stepped.state,
        event: Event::BudgetAdmitted,
        lease: Some(lease),
        spent_micro_usd: 0,
        reserved_micro_usd: reserved_uusd,
        recorded_at: req.now,
    };

    // Commit-before-RPC invariant: persist atomically before returning any ProvisionInstance effect.
    ledger.commit_transition_atomically(&transition)?;

    Ok(LaunchAdmissionOutcome {
        job_id: req.job_id.clone(),
        profile,
        snapshot,
        decision,
        next_state: Some(stepped.state),
        effects: stepped.effects,
    })
}

/// Classifies observed cloud resources using [`classify_resource`].
///
/// Complexity: $O(\lvert R \rvert \cdot \lvert N \rvert)$ time where $\lvert R \rvert$ is the
/// slice length and $\lvert N \rvert$ is the resource name length; $O(\lvert R \rvert)$ auxiliary space.
pub fn classify_scoped_resources(resources: &[ScopedCloudResource]) -> ScopedAuditReport {
    let mut report = ScopedAuditReport::default();
    for res in resources {
        let managed_by = res
            .labels
            .iter()
            .find(|(k, _)| k == MANAGED_LABEL_KEY)
            .map(|(_, v)| v.as_str());
        let legacy_managed_by = res
            .labels
            .iter()
            .find(|(k, _)| k == LEGACY_MANAGED_LABEL_KEY)
            .map(|(_, v)| v.as_str());

        match classify_resource(&res.name, managed_by, legacy_managed_by) {
            ResourceClass::DenyListed => report.deny_listed.push(res.clone()),
            ResourceClass::ScopedManaged => report.scoped_managed.push(res.clone()),
            ResourceClass::LegacyAuditOnly => report.legacy_audit_only.push(res.clone()),
            ResourceClass::UnlabeledAuditWarn => report.unlabeled_audit_warn.push(res.clone()),
        }
    }
    report
}

/// Lists cloud resources via [`CloudSubstrate::list_scoped_resources`] and classifies
/// them into [`ScopedAuditReport`].
///
/// Complexity: one `list_scoped_resources` RPC plus $O(\lvert R \rvert \cdot \lvert N \rvert)$ classification.
pub async fn audit_scoped_resources<C: CloudSubstrate>(
    cloud: &C,
    project_id: &str,
    zone: &str,
) -> Result<ScopedAuditReport, CloudError> {
    let resources = cloud.list_scoped_resources(project_id, zone).await?;
    Ok(classify_scoped_resources(&resources))
}

#[cfg(test)]
mod tests {
    use nomos_cloud::CloudDriftKind;
    use nomos_core::offload::budget::{BudgetRejectReason, DAILY_CAP, DEFAULT_FIXED_OVERHEAD};
    use nomos_core::resource::Digest;

    use super::*;

    struct MockLedger {
        snapshot: BudgetSnapshot,
        fail_commit: bool,
        committed: Vec<OffloadTransition>,
    }

    impl MockLedger {
        fn new(snapshot: BudgetSnapshot) -> Self {
            Self {
                snapshot,
                fail_commit: false,
                committed: Vec::new(),
            }
        }
    }

    impl OffloadLedger for MockLedger {
        fn migrate(&mut self) -> Result<(), StoreError> {
            Ok(())
        }

        fn read_budget_snapshot(
            &self,
            _month: &str,
            _day: &str,
        ) -> Result<BudgetSnapshot, StoreError> {
            Ok(self.snapshot)
        }

        fn commit_transition_atomically(
            &mut self,
            transition: &OffloadTransition,
        ) -> Result<(), StoreError> {
            if self.fail_commit {
                return Err(StoreError::Backend("injected commit failure".to_owned()));
            }
            self.committed.push(transition.clone());
            Ok(())
        }
    }

    fn base_snapshot() -> BudgetSnapshot {
        BudgetSnapshot {
            fixed_overhead_uusd: DEFAULT_FIXED_OVERHEAD,
            month_spot_spent_uusd: 0,
            month_reserved_uusd: 0,
            today_spent_uusd: 0,
            today_reserved_uusd: 0,
            suspect_unreaped_count: 0,
            active_lease_count: 0,
        }
    }

    fn base_request() -> LaunchPlanRequest {
        LaunchPlanRequest {
            job_id: "build-01".to_owned(),
            profile_name: "c3-highmem-8".to_owned(),
            mins: 30,
            month: "2026-12".to_owned(),
            day: "2026-12-12".to_owned(),
            day_of_month: 12,
            now: ClockStamp {
                boot_id_hash: Digest::from_bytes([7; 32]),
                boottime_ns: 1_000_000_000,
                wall_epoch_secs: 1_797_120_000,
            },
        }
    }

    #[test]
    fn admits_and_commits_before_returning_provision_effect() {
        let mut ledger = MockLedger::new(base_snapshot());
        let outcome = plan_and_admit_launch(&mut ledger, &base_request()).expect("admit");
        assert!(matches!(outcome.decision, BudgetDecision::Admit { .. }));
        assert_eq!(outcome.next_state.map(|s| s.state), Some(State::Admitted));
        assert_eq!(ledger.committed.len(), 1);
        assert_eq!(ledger.committed[0].job_id, "build-01");
        assert!(outcome.effects.contains(&OffloadEffect::ProvisionInstance {
            zone: "us-central1-a"
        }));
    }

    #[test]
    fn commit_failure_blocks_rpc_effects() {
        let mut ledger = MockLedger::new(base_snapshot());
        ledger.fail_commit = true;
        let err = plan_and_admit_launch(&mut ledger, &base_request()).expect_err("must fail");
        assert!(matches!(
            err,
            LaunchPlanError::Store(StoreError::Backend(_))
        ));
        assert!(ledger.committed.is_empty());
    }

    #[test]
    fn budget_rejection_skips_commit_and_emits_no_effects() {
        let mut snap = base_snapshot();
        snap.today_spent_uusd = DAILY_CAP;
        let mut ledger = MockLedger::new(snap);
        let outcome = plan_and_admit_launch(&mut ledger, &base_request()).expect("rejected ok");
        assert_eq!(
            outcome.decision,
            BudgetDecision::Reject(BudgetRejectReason::DailyCapExceeded)
        );
        assert!(outcome.next_state.is_none());
        assert!(outcome.effects.is_empty());
        assert!(ledger.committed.is_empty());
    }

    #[test]
    fn classify_scoped_resources_separates_all_four_classes() {
        let resources = vec![
            ScopedCloudResource {
                kind: CloudDriftKind::Instance,
                name: "nomos-hub".to_owned(),
                location: "us-central1-a".to_owned(),
                status: "RUNNING".to_owned(),
                labels: vec![("managed_by".to_owned(), "nomos-offload".to_owned())],
            },
            ScopedCloudResource {
                kind: CloudDriftKind::Instance,
                name: "offload-build-01".to_owned(),
                location: "us-central1-a".to_owned(),
                status: "RUNNING".to_owned(),
                labels: vec![("managed_by".to_owned(), "nomos-offload".to_owned())],
            },
            ScopedCloudResource {
                kind: CloudDriftKind::Instance,
                name: "legacy-worker".to_owned(),
                location: "us-central1-a".to_owned(),
                status: "RUNNING".to_owned(),
                labels: vec![("managed-by".to_owned(), "offload-port".to_owned())],
            },
            ScopedCloudResource {
                kind: CloudDriftKind::Instance,
                name: "stray-vm".to_owned(),
                location: "us-central1-a".to_owned(),
                status: "RUNNING".to_owned(),
                labels: vec![],
            },
        ];

        let report = classify_scoped_resources(&resources);
        assert_eq!(report.deny_listed.len(), 1);
        assert_eq!(report.scoped_managed.len(), 1);
        assert_eq!(report.legacy_audit_only.len(), 1);
        assert_eq!(report.unlabeled_audit_warn.len(), 1);
    }
}
