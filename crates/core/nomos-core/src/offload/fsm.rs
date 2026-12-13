//! Pure 9-state offload lifecycle FSM, deterministic `ZoneStockout` traversal,
//! and suspend/reboot-aware lease staleness checks.

use alloc::vec;

use crate::machine::{Machine, MachineDecision};

/// Maximum teardown failures before entering [`State::SuspectUnreaped`].
pub const TEARDOWN_MAX_RETRIES: u8 = 3;

/// Deterministic zone fallback traversal order for `ZoneStockout`.
pub const ZONE_FALLBACK_ORDER: [&str; 4] = [
    "us-central1-a",
    "us-central1-b",
    "us-central1-c",
    "us-central1-f",
];

/// The 9 lifecycle states of an offload job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// Initial state before budget admission.
    Init,
    /// Budget admitted; awaiting instance creation.
    Admitted,
    /// Instance created; awaiting SSH readiness and key load.
    Provisioning,
    /// Worker is executing the offload job.
    Running,
    /// Job finished; draining build/Nix caches before teardown.
    DrainingCache,
    /// Deleting cloud instance and verifying absence.
    Teardown,
    /// Teardown failed 3+ times; blocks new admissions until reconciled.
    SuspectUnreaped,
    /// Instance confirmed absent from cloud.
    VerifiedReaped,
    /// Final billing ledger reconciled and job archived.
    Archived,
}

impl State {
    /// All 9 states in canonical order.
    pub const ALL: [Self; 9] = [
        Self::Init,
        Self::Admitted,
        Self::Provisioning,
        Self::Running,
        Self::DrainingCache,
        Self::Teardown,
        Self::SuspectUnreaped,
        Self::VerifiedReaped,
        Self::Archived,
    ];

    /// Returns `true` when an instance or pending creation may exist in GCP.
    pub const fn is_cloud_bearing(self) -> bool {
        matches!(
            self,
            Self::Provisioning | Self::Running | Self::DrainingCache | Self::Teardown
        )
    }
}

/// The 15 lifecycle events of an offload job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    /// Budget gate admitted the job.
    BudgetAdmitted,
    /// Cloud API accepted instance creation.
    CreateOk,
    /// Cloud API rejected or timed out instance creation.
    CreateErrorOrTimeout,
    /// SSH is reachable and ephemeral signing key is loaded.
    SshReadyAndKeyLoaded,
    /// Provisioning timed out or failed.
    ProvisionTimeoutOrError,
    /// Remote job exited cleanly or with a job status.
    JobExited,
    /// Job reached its hard wall-clock limit.
    WallTimeout,
    /// Spot instance was preempted or became unreachable.
    PreemptedDeadOrUnreachable,
    /// Cache drain finished.
    DrainComplete,
    /// Cache drain timed out or connection was lost.
    DrainTimeoutOrLost,
    /// Teardown verified the instance is gone.
    TeardownVerifiedGone,
    /// Teardown attempt failed; increments persisted retry counter.
    ReapFailed,
    /// External reconciler confirmed a `SuspectUnreaped` instance is gone.
    ReapConfirmed,
    /// Billing ledger reconciled after reaping.
    LedgerReconciled,
    /// Lease expired due to reboot or suspend/wall-clock overrun.
    LeaseExpired,
}

impl Event {
    /// All 15 events in canonical order.
    pub const ALL: [Self; 15] = [
        Self::BudgetAdmitted,
        Self::CreateOk,
        Self::CreateErrorOrTimeout,
        Self::SshReadyAndKeyLoaded,
        Self::ProvisionTimeoutOrError,
        Self::JobExited,
        Self::WallTimeout,
        Self::PreemptedDeadOrUnreachable,
        Self::DrainComplete,
        Self::DrainTimeoutOrLost,
        Self::TeardownVerifiedGone,
        Self::ReapFailed,
        Self::ReapConfirmed,
        Self::LedgerReconciled,
        Self::LeaseExpired,
    ];
}

/// Error returned when `(from, event)` is not a valid transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsmError {
    /// Source state of the rejected transition.
    pub from: State,
    /// Event that was invalid in `from`.
    pub event: Event,
}

/// Table-driven, deterministic FSM transition function.
///
/// `retries` is persisted across calls: `Teardown + ReapFailed` increments
/// `retries` and enters [`State::SuspectUnreaped`] once `retries >= 3`.
pub fn transition(state: State, event: Event, retries: u8) -> Result<(State, u8), FsmError> {
    use Event as E;
    use State as S;
    match (state, event) {
        (S::Init, E::BudgetAdmitted) => Ok((S::Admitted, 0)),
        (S::Admitted, E::CreateOk) => Ok((S::Provisioning, retries)),
        (S::Admitted, E::CreateErrorOrTimeout | E::LeaseExpired) => Ok((S::Teardown, retries)),
        (S::Provisioning, E::SshReadyAndKeyLoaded) => Ok((S::Running, retries)),
        (S::Provisioning, E::ProvisionTimeoutOrError | E::LeaseExpired) => {
            Ok((S::Teardown, retries))
        }
        (S::Running, E::JobExited | E::WallTimeout) => Ok((S::DrainingCache, retries)),
        (S::Running, E::PreemptedDeadOrUnreachable | E::LeaseExpired) => Ok((S::Teardown, retries)),
        (
            S::DrainingCache,
            E::DrainComplete
            | E::DrainTimeoutOrLost
            | E::PreemptedDeadOrUnreachable
            | E::LeaseExpired,
        ) => Ok((S::Teardown, retries)),
        (S::Teardown, E::TeardownVerifiedGone) => Ok((S::VerifiedReaped, retries)),
        (S::Teardown, E::ReapFailed) => {
            let next_retries = retries.saturating_add(1);
            if next_retries >= TEARDOWN_MAX_RETRIES {
                Ok((S::SuspectUnreaped, next_retries))
            } else {
                Ok((S::Teardown, next_retries))
            }
        }
        (S::SuspectUnreaped, E::ReapConfirmed) => Ok((S::VerifiedReaped, retries)),
        (S::VerifiedReaped, E::LedgerReconciled) => Ok((S::Archived, retries)),
        _ => Err(FsmError { from: state, event }),
    }
}

/// Monotonic + boot + wall clock reading injected by the application boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockReading {
    /// Hash of `/proc/sys/kernel/random/boot_id`.
    pub boot_id_hash: u64,
    /// `CLOCK_BOOTTIME` nanoseconds (advances during suspend).
    pub boottime_ns: u64,
    /// Wall-clock Unix epoch seconds.
    pub wall_epoch_secs: u64,
}

/// Lease fence that detects both host reboots (`boot_id_hash` change) and
/// lid-closed suspends (`boottime_ns` / `wall_epoch_secs` expiration).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lease {
    /// Boot ID hash recorded when the lease was acquired.
    pub boot_id_hash: u64,
    /// Expiration timestamp in `CLOCK_BOOTTIME` nanoseconds.
    pub expires_boottime_ns: u64,
    /// Expiration timestamp in wall-clock Unix epoch seconds.
    pub expires_wall_secs: u64,
}

impl Lease {
    /// Returns `true` if the lease is stale under `now`.
    pub const fn is_stale(&self, now: ClockReading) -> bool {
        self.boot_id_hash != now.boot_id_hash
            || now.boottime_ns >= self.expires_boottime_ns
            || now.wall_epoch_secs >= self.expires_wall_secs
    }
}

/// Persistent state of a single offload job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OffloadState {
    /// Current lifecycle state.
    pub state: State,
    /// Persisted teardown failure counter.
    pub retries: u8,
    /// Index into [`ZONE_FALLBACK_ORDER`].
    pub zone_index: u8,
    /// Active lease fence, if any.
    pub lease: Option<Lease>,
}

impl OffloadState {
    /// Creates a new job in [`State::Init`] starting at `us-central1-a`.
    pub const fn new(lease: Option<Lease>) -> Self {
        Self {
            state: State::Init,
            retries: 0,
            zone_index: 0,
            lease,
        }
    }

    /// Returns the active GCP zone name for this job.
    pub const fn zone(&self) -> &'static str {
        let idx = self.zone_index as usize;
        if idx < ZONE_FALLBACK_ORDER.len() {
            ZONE_FALLBACK_ORDER[idx]
        } else {
            ZONE_FALLBACK_ORDER[ZONE_FALLBACK_ORDER.len() - 1]
        }
    }
}

/// Inputs accepted by [`step_offload`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffloadInput {
    /// Explicit lifecycle event with current clock reading.
    Event {
        /// Lifecycle event to apply.
        event: Event,
        /// Current clock reading for lease staleness evaluation.
        now: ClockReading,
    },
    /// Zonal Spot stockout encountered during instance creation.
    ZoneStockout {
        /// Current clock reading for lease staleness evaluation.
        now: ClockReading,
    },
    /// Periodic tick to check lease staleness.
    Tick {
        /// Current clock reading for lease staleness evaluation.
        now: ClockReading,
    },
}

/// Effects emitted by [`step_offload`] for boundary execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffloadEffect {
    /// Persist the updated [`OffloadState`] durably before external effects.
    PersistState,
    /// Provision the Spot instance in `zone`.
    ProvisionInstance {
        /// Target GCP zone from [`ZONE_FALLBACK_ORDER`].
        zone: &'static str,
    },
    /// Drain remote build/Nix caches before teardown.
    DrainCache,
    /// Delete the cloud instance and verify absence.
    TeardownInstance,
    /// Escalate the job as `SuspectUnreaped` for external reconciliation.
    MarkSuspectUnreaped,
    /// Reconcile the billing ledger after verified reaping.
    ReconcileLedger,
    /// Report an invalid `(from, event)` transition without mutating state.
    RejectTransition {
        /// Source state.
        from: State,
        /// Rejected event.
        event: Event,
    },
    /// Report a `ZoneStockout` received outside [`State::Admitted`].
    RejectStockout {
        /// Current state when stockout arrived.
        state: State,
    },
}

fn effects_for_transition(next_state: State, zone: &'static str) -> alloc::vec::Vec<OffloadEffect> {
    match next_state {
        State::Admitted => vec![
            OffloadEffect::PersistState,
            OffloadEffect::ProvisionInstance { zone },
        ],
        State::DrainingCache => vec![OffloadEffect::PersistState, OffloadEffect::DrainCache],
        State::Teardown => vec![OffloadEffect::PersistState, OffloadEffect::TeardownInstance],
        State::SuspectUnreaped => vec![
            OffloadEffect::PersistState,
            OffloadEffect::MarkSuspectUnreaped,
        ],
        State::VerifiedReaped => vec![OffloadEffect::PersistState, OffloadEffect::ReconcileLedger],
        State::Init | State::Provisioning | State::Running | State::Archived => {
            vec![OffloadEffect::PersistState]
        }
    }
}

fn check_lease_stale(state: &OffloadState, now: ClockReading) -> bool {
    let can_expire = matches!(
        state.state,
        State::Admitted | State::Provisioning | State::Running | State::DrainingCache
    );
    can_expire && state.lease.is_some_and(|lease| lease.is_stale(now))
}

fn expire_if_stale(
    state: &OffloadState,
    now: ClockReading,
) -> Option<MachineDecision<OffloadState, OffloadEffect>> {
    if !check_lease_stale(state, now) {
        return None;
    }
    let (next_state, next_retries) =
        transition(state.state, Event::LeaseExpired, state.retries).ok()?;
    let mut next = *state;
    next.state = next_state;
    next.retries = next_retries;
    let effects = effects_for_transition(next_state, next.zone());
    Some(MachineDecision::new(next, effects))
}

/// Advances `OffloadState` deterministically on `input`, returning the next
/// state and ordered [`OffloadEffect`] values.
pub fn step_offload(
    state: &OffloadState,
    input: OffloadInput,
) -> MachineDecision<OffloadState, OffloadEffect> {
    match input {
        OffloadInput::Tick { now } => {
            expire_if_stale(state, now).unwrap_or_else(|| MachineDecision::pure(*state))
        }
        OffloadInput::ZoneStockout { now } => {
            if let Some(decision) = expire_if_stale(state, now) {
                return decision;
            }
            if state.state != State::Admitted {
                return MachineDecision::new(
                    *state,
                    vec![OffloadEffect::RejectStockout { state: state.state }],
                );
            }
            let next_zone_idx = usize::from(state.zone_index) + 1;
            if next_zone_idx < ZONE_FALLBACK_ORDER.len() {
                let mut next = *state;
                next.zone_index = next_zone_idx as u8;
                let zone = next.zone();
                MachineDecision::new(
                    next,
                    vec![
                        OffloadEffect::PersistState,
                        OffloadEffect::ProvisionInstance { zone },
                    ],
                )
            } else {
                let mut next = *state;
                next.state = State::Teardown;
                MachineDecision::new(
                    next,
                    vec![OffloadEffect::PersistState, OffloadEffect::TeardownInstance],
                )
            }
        }
        OffloadInput::Event { event, now } => {
            if event != Event::LeaseExpired
                && let Some(decision) = expire_if_stale(state, now)
            {
                return decision;
            }
            match transition(state.state, event, state.retries) {
                Ok((next_state, next_retries)) => {
                    let mut next = *state;
                    next.state = next_state;
                    next.retries = next_retries;
                    let effects = effects_for_transition(next_state, next.zone());
                    MachineDecision::new(next, effects)
                }
                Err(err) => MachineDecision::new(
                    *state,
                    vec![OffloadEffect::RejectTransition {
                        from: err.from,
                        event: err.event,
                    }],
                ),
            }
        }
    }
}

/// Pure [`Machine`] implementation for [`OffloadState`].
pub struct OffloadMachine;

impl Machine for OffloadMachine {
    type State = OffloadState;
    type Input = OffloadInput;
    type Effect = OffloadEffect;

    fn step(state: &Self::State, input: Self::Input) -> MachineDecision<Self::State, Self::Effect> {
        step_offload(state, input)
    }
}
