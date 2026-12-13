//! The production driver of [`crate::kernel::step`] (ADR 0006 §3).
//!
//! A [`Cell`] owns the kernel snapshot and an Event Log. For each input it
//! steps the kernel, appends the Decision's Events, and only then issues the
//! Decision's effects through the Substrate port, turning what comes back
//! into the next inputs (ADR 0012 §1). If the append fails, the Decision is
//! dropped whole: the snapshot does not move and no effect is issued, so a
//! full log stops mutation rather than losing its record (ADR 0012 §5).
//!
//! The deterministic simulator drives the same `step` with scripted inputs;
//! there is no second engine.

use std::collections::VecDeque;

use nomos_core::effect::{EffectRequest, Receipt};
use nomos_core::observation::Instant;
use nomos_store::{EventLog, Full};
use nomos_substrate::{Mutate, Observe};

use crate::kernel::{Event, Input, KernelSnapshot, replay, step};

fn effect_deadline_reached(
    snapshot: &KernelSnapshot,
    live_now: Option<Instant>,
    settle_by: Instant,
) -> bool {
    let kernel_now = snapshot.now();
    if kernel_now >= settle_by {
        return true;
    }
    if kernel_now > Instant(0)
        && let Some(live_now) = live_now
    {
        return live_now >= settle_by;
    }
    false
}

fn perform_effects<S: Observe + Mutate>(
    snapshot: &KernelSnapshot,
    effects: Vec<EffectRequest>,
    substrate: &mut S,
) -> Vec<Input> {
    let mut next = Vec::new();
    for effect in effects {
        match effect {
            EffectRequest::Observe(paths) => {
                next.push(Input::Observed(substrate.observe(&paths)));
            }
            EffectRequest::Apply(request) => {
                let live_now = substrate.current_instant();
                if effect_deadline_reached(snapshot, live_now, request.settle_by) {
                    next.push(Input::Receipt(request.key.clone(), Receipt::Refused));
                } else {
                    for receipt in substrate.apply(&request) {
                        next.push(Input::Receipt(request.key.clone(), receipt));
                    }
                }
            }
        }
    }
    next
}

fn settle_with<F>(input: Input, mut handle_one: F) -> Result<(), Full>
where
    F: FnMut(Input) -> Result<Vec<Input>, Full>,
{
    let mut queue = VecDeque::from([input]);
    while let Some(input) = queue.pop_front() {
        queue.extend(handle_one(input)?);
    }
    Ok(())
}

/// A kernel, its Event Log, and nothing else.
#[derive(Debug)]
pub struct Cell<L> {
    snapshot: KernelSnapshot,
    log: L,
}

impl<L: EventLog<Event>> Cell<L> {
    /// A Cell over `log`, its snapshot replayed from the log. A Cell that
    /// restarts is built this way and then handles [`Input::Recovered`].
    ///
    /// Time: $O(\lvert E \rvert)$ fold over the log's events; auxiliary heap space: $O(1)$
    /// beyond the replayed snapshot.
    pub fn open(log: L) -> Self {
        let snapshot = replay(log.events_slice());
        Cell { snapshot, log }
    }

    /// The current snapshot.
    pub fn snapshot(&self) -> &KernelSnapshot {
        &self.snapshot
    }

    /// The Event Log.
    pub fn log(&self) -> &L {
        &self.log
    }

    /// Steps one input, records its Events, then performs its effects, and
    /// returns the inputs they produced.
    pub fn handle<S: Observe + Mutate>(
        &mut self,
        input: Input,
        substrate: &mut S,
    ) -> Result<Vec<Input>, Full> {
        let decision = step(&self.snapshot, input);
        self.log.append(&decision.events)?;
        self.snapshot = decision.snapshot;
        Ok(perform_effects(&self.snapshot, decision.effects, substrate))
    }

    /// Handles `input` and everything it leads to, in order, until nothing
    /// is left to handle.
    pub fn settle<S: Observe + Mutate>(
        &mut self,
        input: Input,
        substrate: &mut S,
    ) -> Result<(), Full> {
        settle_with(input, |next| self.handle(next, substrate))
    }
}

/// The production driver over a durable journal of inputs (ADR 0017 §3).
///
/// It is [`Cell`] with one difference: the journal holds each input, and
/// the snapshot is recomputed by stepping the journaled inputs from the
/// initial snapshot when the driver opens. The input is appended before
/// any effect of its Decision is issued, so the order of ADR 0012 §1 holds;
/// if the append fails, the Decision is dropped whole.
#[derive(Debug)]
pub struct JournaledCell<J> {
    snapshot: KernelSnapshot,
    events: Vec<Event>,
    journal: J,
}

impl<J: EventLog<Input>> JournaledCell<J> {
    /// A Cell over `journal`, its snapshot and cached Event Log recomputed
    /// from every input the journal holds. A Cell that restarts is built this
    /// way and then handles [`Input::Recovered`].
    ///
    /// Time: $O(\lvert J \rvert \cdot T_{\text{step}})$ single pass over journaled inputs;
    /// auxiliary heap space: $O(\lvert E \rvert)$ for the cached event sequence.
    pub fn open(journal: J) -> Self {
        let mut snapshot = KernelSnapshot::new();
        let mut events = Vec::new();
        for input in journal.events_slice() {
            let decision = step(&snapshot, input.clone());
            events.extend(decision.events);
            snapshot = decision.snapshot;
        }
        JournaledCell {
            snapshot,
            events,
            journal,
        }
    }

    /// The current snapshot.
    pub fn snapshot(&self) -> &KernelSnapshot {
        &self.snapshot
    }

    /// The journal.
    pub fn journal(&self) -> &J {
        &self.journal
    }

    /// Every Event the journaled inputs produce, in order: the Event Log
    /// the journal stands for.
    ///
    /// Time: $O(1)$; auxiliary heap space: $O(1)$ (returns the incrementally
    /// cached fold without replaying the journal).
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Steps one input, journals it, then performs its effects, and returns
    /// the inputs they produced.
    ///
    /// Time: $O(T_{\text{step}} + \lvert D_{\text{events}} \rvert + T_{\text{append}})$;
    /// auxiliary heap space: $O(\lvert D_{\text{events}} \rvert)$ amortized incremental fold.
    pub fn handle<S: Observe + Mutate>(
        &mut self,
        input: Input,
        substrate: &mut S,
    ) -> Result<Vec<Input>, Full> {
        let decision = step(&self.snapshot, input.clone());
        self.journal.append(&[input])?;
        self.events.extend(decision.events);
        self.snapshot = decision.snapshot;
        Ok(perform_effects(&self.snapshot, decision.effects, substrate))
    }

    /// Handles `input` and everything it leads to, in order, until nothing
    /// is left to handle.
    pub fn settle<S: Observe + Mutate>(
        &mut self,
        input: Input,
        substrate: &mut S,
    ) -> Result<(), Full> {
        settle_with(input, |next| self.handle(next, substrate))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::sync::Arc;
    use nomos_core::effect::Apply;
    use nomos_core::observation::Observation;
    use nomos_core::plan::{Generation, PlanId};

    struct VecLog<E> {
        items: Vec<E>,
        refuse_after: usize,
    }

    impl<E: Clone> EventLog<E> for VecLog<E> {
        fn append(&mut self, batch: &[E]) -> Result<(), Full> {
            if self.items.len() >= self.refuse_after {
                return Err(Full);
            }
            self.items.extend_from_slice(batch);
            Ok(())
        }

        fn events_slice(&self) -> &[E] {
            &self.items
        }
    }

    struct NoopSubstrate;

    impl Observe for NoopSubstrate {
        fn observe(&mut self, _keys: &[nomos_core::resource::ResourceKey]) -> Vec<Observation> {
            Vec::new()
        }
    }

    impl Mutate for NoopSubstrate {
        fn apply(&mut self, _request: &Apply) -> Vec<Receipt> {
            Vec::new()
        }
    }

    #[test]
    fn journaled_cell_caches_events_incrementally_and_preserves_atomicity_on_full() {
        let log = VecLog {
            items: vec![Input::Tick(Instant(10))],
            refuse_after: 2,
        };
        let mut cell = JournaledCell::open(log);
        assert_eq!(cell.events(), &[Event::Clock(Instant(10))]);

        let mut sub = NoopSubstrate;
        cell.handle(Input::Tick(Instant(20)), &mut sub).unwrap();
        assert_eq!(
            cell.events(),
            &[Event::Clock(Instant(10)), Event::Clock(Instant(20))]
        );

        // Next append is refused; cached events and snapshot must remain unchanged.
        let err = cell.handle(Input::Tick(Instant(30)), &mut sub);
        assert_eq!(err, Err(Full));
        assert_eq!(
            cell.events(),
            &[Event::Clock(Instant(10)), Event::Clock(Instant(20))]
        );
        assert_eq!(cell.snapshot().now(), Instant(20));

        // Reopening from the same journal produces the exact same events.
        let reopened = JournaledCell::open(VecLog {
            items: cell.journal().events_slice().to_vec(),
            refuse_after: usize::MAX,
        });
        assert_eq!(reopened.events(), cell.events());
    }

    #[test]
    fn snapshot_clone_shares_run_and_plan_via_arc() {
        let canon = crate::kernel::Canon::new(Vec::new(), Vec::new());
        let canon_clone = canon.clone();
        assert_eq!(canon.resources().len(), canon_clone.resources().len());

        let plan = crate::kernel::Plan {
            id: PlanId::new("p1").unwrap(),
            generation: Generation(1),
            canon,
            bound: 1,
            policy: crate::kernel::Policy::new(1, 10, 10, 10),
            expires: None,
        };
        let dec = step(&KernelSnapshot::new(), Input::Enforce(plan));
        let snap1 = dec.snapshot;
        let snap2 = snap1.clone();
        let r1 = snap1.run().unwrap();
        let r2 = snap2.run().unwrap();
        assert!(Arc::ptr_eq(&r1.plan, &r2.plan));
        assert!(core::ptr::eq(r1, r2));
    }
}
