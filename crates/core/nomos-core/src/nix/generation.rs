//! Pure NixOS generation convergence and `ClockStamp` deadman rollback state machine.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::machine::{Machine, MachineDecision};
use crate::time::ClockStamp;

use super::store_path::StorePathBasename;

/// Action passed to `<toplevel>/bin/switch-to-configuration`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchAction {
    /// Activate immediately and update boot entries.
    Switch,
    /// Update boot entries without immediate activation.
    Boot,
    /// Activate immediately without updating boot entries.
    Test,
    /// Show activation plan without applying changes.
    DryActivate,
}

impl SwitchAction {
    /// Returns the CLI verb accepted by `switch-to-configuration`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Switch => "switch",
            Self::Boot => "boot",
            Self::Test => "test",
            Self::DryActivate => "dry-activate",
        }
    }
}

/// Desired NixOS system generation target and deadman confirmation window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationSpec {
    /// Monotonic profile generation number to record.
    pub generation: u64,
    /// Target system `toplevel` store path basename.
    pub toplevel: StorePathBasename,
    /// Profile name under `/nix/var/nix/profiles/` (for example `"system"`).
    pub profile_name: String,
    /// Optional bootspec specialisation name.
    pub specialisation: Option<String>,
    /// Activation action passed to `switch-to-configuration`.
    pub action: SwitchAction,
    /// Deadman confirmation window duration in `CLOCK_BOOTTIME` nanoseconds.
    pub confirm_window_ns: u64,
}

/// Summary parsed from `org.nixos.bootspec.v1` inside `boot.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootspecSummary {
    /// Toplevel store path declared by the bootspec document.
    pub toplevel: StorePathBasename,
    /// Human-readable boot entry label.
    pub label: String,
    /// Optional kernel path.
    pub kernel: Option<String>,
    /// Optional init executable path.
    pub init: Option<String>,
    /// Declared specialisation names sorted deterministically.
    pub specialisations: Vec<String>,
}

/// Point-in-time observation of a host's NixOS profile and bootspec state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationObservation {
    /// Store path resolved from `/run/booted-system`, if present.
    pub booted_system: Option<StorePathBasename>,
    /// Store path resolved from `/run/current-system`, if present.
    pub current_system: Option<StorePathBasename>,
    /// Active profile generation number, if present.
    pub active_generation: Option<u64>,
    /// Active profile symlink target, if present.
    pub active_toplevel: Option<StorePathBasename>,
    /// Parsed `org.nixos.bootspec.v1` summary, if available.
    pub bootspec: Option<BootspecSummary>,
    /// Host clock stamp at observation time.
    pub now: ClockStamp,
}

/// Why a generation convergence attempt rolled back to the previous generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollbackReason {
    /// Confirmation deadline elapsed (`CLOCK_BOOTTIME` or wall clock, including across suspend).
    DeadlineExpired,
    /// Host rebooted (`boot_id_hash` changed) before confirmation arrived.
    RebootBeforeConfirmation,
    /// `switch-to-configuration` or health verification failed.
    SwitchFailed,
    /// Profile symlink swap failed.
    ProfileSwapFailed,
}

/// Why a generation transition entered a failed terminal state without rollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationFailure {
    /// No previous generation was observed, so automatic rollback is impossible.
    MissingPreviousGeneration,
}

/// State of [`GenerationMachine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerationState {
    /// Idle with the last known active generation.
    Idle {
        /// Active system store path, if known.
        active: Option<StorePathBasename>,
        /// Active generation number, if known.
        active_generation: Option<u64>,
    },
    /// Target profile committed and switch requested; awaiting health confirmation before `deadline`.
    AwaitingConfirmation {
        /// Target system store path.
        target: StorePathBasename,
        /// Target generation number.
        target_generation: u64,
        /// Previous system store path for rollback.
        previous: Option<StorePathBasename>,
        /// Previous generation number for rollback.
        previous_generation: Option<u64>,
        /// Profile name under `/nix/var/nix/profiles/`.
        profile_name: String,
        /// Optional specialisation name.
        specialisation: Option<String>,
        /// Deadman deadline bound to `CLOCK_BOOTTIME` and `boot_id_hash`.
        deadline: ClockStamp,
        /// Activation action used for the switch.
        action: SwitchAction,
    },
    /// Target generation confirmed healthy within the deadman window.
    Confirmed {
        /// Active system store path.
        active: StorePathBasename,
        /// Active generation number.
        active_generation: u64,
    },
    /// Automatic rollback triggered to the previous generation.
    RolledBack {
        /// Restored active system store path.
        active: StorePathBasename,
        /// Restored active generation number, if known.
        active_generation: Option<u64>,
        /// Target store path that failed or timed out.
        failed_target: StorePathBasename,
        /// Cause of rollback.
        reason: RollbackReason,
    },
    /// Non-recoverable failure (for example missing previous generation on rollback).
    Failed {
        /// Failure cause.
        reason: GenerationFailure,
    },
}

/// Inputs accepted by [`GenerationMachine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerationInput {
    /// Begin converging to `spec` given `observed`.
    BeginConverge {
        /// Desired generation specification.
        spec: Box<GenerationSpec>,
        /// Current host observation.
        observed: Box<GenerationObservation>,
    },
    /// Result of swapping the profile symlink.
    ProfileSwapped {
        /// Whether the symlink swap succeeded.
        succeeded: bool,
        /// Clock stamp after swap.
        now: ClockStamp,
    },
    /// Result of executing `switch-to-configuration`.
    SwitchCompleted {
        /// Whether activation exited successfully.
        succeeded: bool,
        /// Clock stamp after activation.
        now: ClockStamp,
    },
    /// Health confirmation signal within the deadman window.
    ConfirmHealth {
        /// Whether the post-switch health check passed.
        healthy: bool,
        /// Clock stamp at health check time.
        now: ClockStamp,
    },
    /// Periodic deadman timer tick.
    Tick {
        /// Current host clock stamp.
        now: ClockStamp,
    },
}

/// Side effects requested by [`GenerationMachine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerationEffect {
    /// Observe current NixOS generation state.
    ObserveGeneration,
    /// Atomically swap the profile symlink to `toplevel` at `generation`.
    SwapProfileLink {
        /// Profile name under `/nix/var/nix/profiles/`.
        profile_name: String,
        /// Target store path basename.
        toplevel: StorePathBasename,
        /// Generation number.
        generation: u64,
    },
    /// Execute `<toplevel>/bin/switch-to-configuration` directly.
    ExecSwitchToConfiguration {
        /// Target store path basename.
        toplevel: StorePathBasename,
        /// Optional specialisation name.
        specialisation: Option<String>,
        /// Activation action.
        action: SwitchAction,
    },
    /// Record an automatic rollback event.
    RecordRollback {
        /// Target store path that failed or expired.
        from: StorePathBasename,
        /// Previous store path restored.
        to: StorePathBasename,
        /// Reason for rollback.
        reason: RollbackReason,
    },
}

/// Pure state machine for NixOS generation convergence and deadman rollback.
pub struct GenerationMachine;

impl Machine for GenerationMachine {
    type State = GenerationState;
    type Input = GenerationInput;
    type Effect = GenerationEffect;

    /// Advances [`GenerationMachine`] by one deterministic step.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    fn step(state: &Self::State, input: Self::Input) -> MachineDecision<Self::State, Self::Effect> {
        match input {
            GenerationInput::BeginConverge { spec, observed } => begin_converge(*spec, *observed),
            GenerationInput::ProfileSwapped { succeeded, now } => match state {
                GenerationState::AwaitingConfirmation { deadline, .. } => {
                    if let Some(reason) = expired_reason(*deadline, now) {
                        trigger_rollback(state, reason)
                    } else if !succeeded {
                        trigger_rollback(state, RollbackReason::ProfileSwapFailed)
                    } else {
                        MachineDecision::pure(state.clone())
                    }
                }
                _ => MachineDecision::pure(state.clone()),
            },
            GenerationInput::SwitchCompleted { succeeded, now } => match state {
                GenerationState::AwaitingConfirmation { deadline, .. } => {
                    if let Some(reason) = expired_reason(*deadline, now) {
                        trigger_rollback(state, reason)
                    } else if !succeeded {
                        trigger_rollback(state, RollbackReason::SwitchFailed)
                    } else {
                        MachineDecision::pure(state.clone())
                    }
                }
                _ => MachineDecision::pure(state.clone()),
            },
            GenerationInput::ConfirmHealth { healthy, now } => match state {
                GenerationState::AwaitingConfirmation {
                    target,
                    target_generation,
                    deadline,
                    ..
                } => {
                    if let Some(reason) = expired_reason(*deadline, now) {
                        trigger_rollback(state, reason)
                    } else if healthy {
                        MachineDecision::pure(GenerationState::Confirmed {
                            active: target.clone(),
                            active_generation: *target_generation,
                        })
                    } else {
                        trigger_rollback(state, RollbackReason::SwitchFailed)
                    }
                }
                _ => MachineDecision::pure(state.clone()),
            },
            GenerationInput::Tick { now } => match state {
                GenerationState::AwaitingConfirmation { deadline, .. } => {
                    if let Some(reason) = expired_reason(*deadline, now) {
                        trigger_rollback(state, reason)
                    } else {
                        MachineDecision::pure(state.clone())
                    }
                }
                _ => MachineDecision::pure(state.clone()),
            },
        }
    }
}

fn begin_converge(
    spec: GenerationSpec,
    observed: GenerationObservation,
) -> MachineDecision<GenerationState, GenerationEffect> {
    if observed.current_system.as_ref() == Some(&spec.toplevel)
        && observed.active_generation == Some(spec.generation)
    {
        return MachineDecision::pure(GenerationState::Confirmed {
            active: spec.toplevel,
            active_generation: spec.generation,
        });
    }

    let previous = observed
        .current_system
        .or(observed.active_toplevel)
        .or(observed.booted_system);
    let wall_delta = spec.confirm_window_ns.div_ceil(1_000_000_000);
    let deadline = ClockStamp {
        boot_id_hash: observed.now.boot_id_hash,
        boottime_ns: observed
            .now
            .boottime_ns
            .saturating_add(spec.confirm_window_ns),
        wall_epoch_secs: observed.now.wall_epoch_secs.saturating_add(wall_delta),
    };

    let effects = vec![
        GenerationEffect::SwapProfileLink {
            profile_name: spec.profile_name.clone(),
            toplevel: spec.toplevel.clone(),
            generation: spec.generation,
        },
        GenerationEffect::ExecSwitchToConfiguration {
            toplevel: spec.toplevel.clone(),
            specialisation: spec.specialisation.clone(),
            action: spec.action,
        },
    ];

    MachineDecision::new(
        GenerationState::AwaitingConfirmation {
            target: spec.toplevel,
            target_generation: spec.generation,
            previous,
            previous_generation: observed.active_generation,
            profile_name: spec.profile_name,
            specialisation: spec.specialisation,
            deadline,
            action: spec.action,
        },
        effects,
    )
}

fn expired_reason(deadline: ClockStamp, now: ClockStamp) -> Option<RollbackReason> {
    if now.is_rebooted_since(deadline) {
        Some(RollbackReason::RebootBeforeConfirmation)
    } else if deadline.is_expired_at(now) {
        Some(RollbackReason::DeadlineExpired)
    } else {
        None
    }
}

fn trigger_rollback(
    state: &GenerationState,
    reason: RollbackReason,
) -> MachineDecision<GenerationState, GenerationEffect> {
    let GenerationState::AwaitingConfirmation {
        target,
        previous,
        previous_generation,
        profile_name,
        ..
    } = state
    else {
        return MachineDecision::pure(state.clone());
    };

    let Some(prev) = previous.clone() else {
        return MachineDecision::pure(GenerationState::Failed {
            reason: GenerationFailure::MissingPreviousGeneration,
        });
    };

    let rollback_gen = previous_generation.unwrap_or(0);
    let effects = vec![
        GenerationEffect::SwapProfileLink {
            profile_name: profile_name.clone(),
            toplevel: prev.clone(),
            generation: rollback_gen,
        },
        GenerationEffect::ExecSwitchToConfiguration {
            toplevel: prev.clone(),
            specialisation: None,
            action: SwitchAction::Switch,
        },
        GenerationEffect::RecordRollback {
            from: target.clone(),
            to: prev.clone(),
            reason,
        },
    ];

    MachineDecision::new(
        GenerationState::RolledBack {
            active: prev,
            active_generation: *previous_generation,
            failed_target: target.clone(),
            reason,
        },
        effects,
    )
}
