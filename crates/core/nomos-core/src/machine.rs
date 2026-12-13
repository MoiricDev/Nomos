//! Pure state-machine abstraction for deterministic transition kernels.
//!
//! A [`Machine`] advances from `&Self::State` and an `Input` to a
//! [`MachineDecision`] holding the next state and any `Effect` values to
//! perform at the application boundary.

use alloc::vec::Vec;

/// The output of one [`Machine::step`] transition: the next state and the
/// effects to perform after durable recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineDecision<S, E> {
    /// The state produced by the transition.
    pub state: S,
    /// Ordered effects requested by the transition.
    pub effects: Vec<E>,
}

impl<S, E> MachineDecision<S, E> {
    /// Constructs a decision from the next `state` and requested `effects`.
    pub fn new(state: S, effects: Vec<E>) -> Self {
        Self { state, effects }
    }

    /// Constructs a decision that updates `state` with no requested effects.
    pub fn pure(state: S) -> Self {
        Self {
            state,
            effects: Vec::new(),
        }
    }
}

/// A deterministic, pure state machine whose transitions emit effects as values.
pub trait Machine {
    /// Immutable state snapshot threaded across steps.
    type State;
    /// Input event consumed by a single step.
    type Input;
    /// Effect value returned to the caller for boundary execution.
    type Effect;

    /// Computes the next [`MachineDecision`] from `state` and `input`.
    fn step(state: &Self::State, input: Self::Input) -> MachineDecision<Self::State, Self::Effect>;
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::{Machine, MachineDecision};

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct CounterState {
        value: u64,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum CounterInput {
        Increment(u64),
        Reset,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum CounterEffect {
        EmitTotal(u64),
    }

    struct CounterMachine;

    impl Machine for CounterMachine {
        type State = CounterState;
        type Input = CounterInput;
        type Effect = CounterEffect;

        fn step(
            state: &Self::State,
            input: Self::Input,
        ) -> MachineDecision<Self::State, Self::Effect> {
            match input {
                CounterInput::Increment(delta) => {
                    let next = state.value.saturating_add(delta);
                    MachineDecision::new(
                        CounterState { value: next },
                        vec![CounterEffect::EmitTotal(next)],
                    )
                }
                CounterInput::Reset => MachineDecision::pure(CounterState { value: 0 }),
            }
        }
    }

    #[test]
    fn deterministic_transition_produces_identical_decisions() {
        let initial = CounterState { value: 10 };
        let first = CounterMachine::step(&initial, CounterInput::Increment(5));
        let second = CounterMachine::step(&initial, CounterInput::Increment(5));

        assert_eq!(first, second);
        assert_eq!(first.state, CounterState { value: 15 });
        assert_eq!(first.effects, vec![CounterEffect::EmitTotal(15)]);
    }

    #[test]
    fn zero_effect_decision_has_empty_effects() {
        let initial = CounterState { value: 42 };
        let decision = CounterMachine::step(&initial, CounterInput::Reset);

        assert_eq!(decision.state, CounterState { value: 0 });
        assert!(decision.effects.is_empty());
    }
}
