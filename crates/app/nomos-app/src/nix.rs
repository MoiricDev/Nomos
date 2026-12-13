//! Application driver for NixOS generation convergence and `ClockStamp` deadman rollback.

use core::fmt;

use nomos_core::machine::Machine;
use nomos_core::nix::generation::{
    GenerationEffect, GenerationFailure, GenerationInput, GenerationMachine, GenerationSpec,
    GenerationState,
};
use nomos_core::time::ClockStamp;
use nomos_substrate::nix::{GenerationControl, GenerationError};

/// Errors returned by [`crate::nix`] convergence and deadman use cases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixAppError {
    /// Port or adapter error while observing, swapping, or switching generations.
    Port(GenerationError),
    /// Domain state-machine failure (for example missing previous generation on rollback).
    Domain(GenerationFailure),
}

impl fmt::Display for NixAppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Port(err) => write!(f, "generation port error: {err}"),
            Self::Domain(err) => write!(f, "generation domain error: {err:?}"),
        }
    }
}

impl std::error::Error for NixAppError {}

impl From<GenerationError> for NixAppError {
    fn from(err: GenerationError) -> Self {
        Self::Port(err)
    }
}

/// Observes the current generation, runs [`GenerationMachine`] commit-before-switch
/// transitions, and executes `SwapProfileLink` before `ExecSwitchToConfiguration`.
///
/// If either step fails, feeds the failure back into [`GenerationMachine`] and executes
/// any resulting rollback effects.
///
/// Complexity: $O(1)$ driver steps plus at most one `observe_generation` call and
/// bounded `swap_profile_link` / `exec_switch_to_configuration` calls.
pub fn converge_generation<G: GenerationControl>(
    control: &mut G,
    state: &GenerationState,
    spec: GenerationSpec,
) -> Result<GenerationState, NixAppError> {
    let observed = control.observe_generation(&spec.profile_name)?;
    let now = observed.now;
    let decision = GenerationMachine::step(
        state,
        GenerationInput::BeginConverge {
            spec: Box::new(spec),
            observed: Box::new(observed),
        },
    );

    let current_state = decision.state;
    for effect in decision.effects {
        match effect {
            GenerationEffect::ObserveGeneration => {}
            GenerationEffect::SwapProfileLink {
                profile_name,
                toplevel,
                generation,
            } => {
                if let Err(err) = control.swap_profile_link(&profile_name, &toplevel, generation) {
                    let rollback = GenerationMachine::step(
                        &current_state,
                        GenerationInput::ProfileSwapped {
                            succeeded: false,
                            now,
                        },
                    );
                    apply_rollback_effects(control, rollback.effects)?;
                    if let GenerationState::Failed { reason } = rollback.state {
                        return Err(NixAppError::Domain(reason));
                    }
                    let _ = err;
                    return Ok(rollback.state);
                }
            }
            GenerationEffect::ExecSwitchToConfiguration {
                toplevel,
                specialisation,
                action,
            } => {
                if let Err(err) = control.exec_switch_to_configuration(
                    &toplevel,
                    specialisation.as_deref(),
                    action,
                ) {
                    let rollback = GenerationMachine::step(
                        &current_state,
                        GenerationInput::SwitchCompleted {
                            succeeded: false,
                            now,
                        },
                    );
                    apply_rollback_effects(control, rollback.effects)?;
                    if let GenerationState::Failed { reason } = rollback.state {
                        return Err(NixAppError::Domain(reason));
                    }
                    let _ = err;
                    return Ok(rollback.state);
                }
            }
            GenerationEffect::RecordRollback { .. } => {}
        }
    }

    if let GenerationState::Failed { reason } = current_state {
        return Err(NixAppError::Domain(reason));
    }
    Ok(current_state)
}

/// Samples the host's current `ClockStamp` via `observe_generation` and reconciles
/// the deadman confirmation window (`ConfirmHealth` if `healthy` is `Some`, otherwise `Tick`).
///
/// Complexity: $O(1)$ driver steps plus one `observe_generation` call and bounded
/// rollback effects when expired.
pub fn reconcile_deadman<G: GenerationControl>(
    control: &mut G,
    state: &GenerationState,
    profile_name: &str,
    healthy: Option<bool>,
) -> Result<GenerationState, NixAppError> {
    let observed = control.observe_generation(profile_name)?;
    reconcile_deadman_at(control, state, observed.now, healthy)
}

/// Reconciles the deadman confirmation window at an explicit `ClockStamp` `now`.
///
/// Complexity: $O(1)$ driver steps plus bounded rollback effects when expired.
pub fn reconcile_deadman_at<G: GenerationControl>(
    control: &mut G,
    state: &GenerationState,
    now: ClockStamp,
    healthy: Option<bool>,
) -> Result<GenerationState, NixAppError> {
    let input = match healthy {
        Some(healthy) => GenerationInput::ConfirmHealth { healthy, now },
        None => GenerationInput::Tick { now },
    };
    let decision = GenerationMachine::step(state, input);
    apply_rollback_effects(control, decision.effects)?;
    if let GenerationState::Failed { reason } = decision.state {
        return Err(NixAppError::Domain(reason));
    }
    Ok(decision.state)
}

fn apply_rollback_effects<G: GenerationControl>(
    control: &mut G,
    effects: Vec<GenerationEffect>,
) -> Result<(), NixAppError> {
    for effect in effects {
        match effect {
            GenerationEffect::SwapProfileLink {
                profile_name,
                toplevel,
                generation,
            } => {
                control.swap_profile_link(&profile_name, &toplevel, generation)?;
            }
            GenerationEffect::ExecSwitchToConfiguration {
                toplevel,
                specialisation,
                action,
            } => {
                control.exec_switch_to_configuration(
                    &toplevel,
                    specialisation.as_deref(),
                    action,
                )?;
            }
            GenerationEffect::ObserveGeneration | GenerationEffect::RecordRollback { .. } => {}
        }
    }
    Ok(())
}
