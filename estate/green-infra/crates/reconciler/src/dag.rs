use crate::hash::{compute_effective_hash, compute_node_effective_hash};
use crate::recovery::validate_graph;
use crate::types::{
    DomainCommand, DomainEvent, EdgeKind, EngineError, Generation, MonoTime, Operation,
    ResourceNode, ResourceState, Routed, StepOutput,
};
use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Reverse;
use petgraph::Direction;
use petgraph::stable_graph::{NodeIndex, StableDiGraph};

/// Deterministic Sans-I/O DAG Reconciler Core.
pub struct ReconcilerCore {
    pub(crate) graph: StableDiGraph<ResourceNode, EdgeKind>,
    pub(crate) urn_index: BTreeMap<String, NodeIndex>,
    pub(crate) topo_order: Vec<NodeIndex>,
    pub(crate) in_flight: usize,
    pub(crate) max_concurrency: usize,
    pub(crate) boot_epoch: u64,
    pub(crate) timers: BinaryHeap<Reverse<(MonoTime, NodeIndex, Generation)>>,
}

impl ReconcilerCore {
    /// Creates a new reconciler from an unstarted dependency DAG.
    pub fn new(
        mut graph: StableDiGraph<ResourceNode, EdgeKind>,
        max_concurrency: usize,
        boot_epoch: u64,
    ) -> Result<Self, EngineError> {
        let (urn_index, topo_order) = validate_graph(&graph, max_concurrency)?;

        for &idx in &topo_order {
            let has_parents = graph
                .neighbors_directed(idx, Direction::Incoming)
                .next()
                .is_some();
            let node = &mut graph[idx];
            node.generation = Generation(0);
            node.last_converged = None;
            if has_parents {
                node.state = ResourceState::Blocked;
                node.effective_spec_hash = node.base_spec_hash;
            } else {
                node.effective_spec_hash =
                    compute_effective_hash(&node.urn, &node.base_spec_hash, &[]);
                node.state = ResourceState::Runnable {
                    op: Operation::Create,
                    next_attempt: 1,
                };
            }
        }

        Ok(Self {
            graph,
            urn_index,
            topo_order,
            in_flight: 0,
            max_concurrency,
            boot_epoch,
            timers: BinaryHeap::new(),
        })
    }

    /// Injects an external spec change on `idx`, cancelling stale in-flight work
    /// and causally invalidating downstream dependents across the Merkle-DAG.
    pub fn apply_external_spec_change(
        &mut self,
        idx: NodeIndex,
        new_base_spec_hash: [u8; 32],
        now: MonoTime,
    ) -> StepOutput {
        let mut out = StepOutput::default();
        let Some(node) = self.graph.node_weight(idx) else {
            return out;
        };
        if node.base_spec_hash == new_base_spec_hash {
            return out;
        }

        let old_gen = node.generation;
        let was_active_op = matches!(node.state, ResourceState::InFlight { .. });
        let is_suspect = matches!(
            node.state,
            ResourceState::Suspect { .. }
                | ResourceState::SuspectInspecting { .. }
                | ResourceState::SuspectBackoff { .. }
        );
        let had_converged = node.last_converged.is_some();

        let node_mut = &mut self.graph[idx];
        node_mut.base_spec_hash = new_base_spec_hash;

        if !is_suspect && !matches!(node_mut.state, ResourceState::Poisoned { .. }) {
            if was_active_op {
                self.in_flight = self.in_flight.saturating_sub(1);
                out.commands.push(Routed {
                    node: idx,
                    generation: old_gen,
                    payload: DomainCommand::CancelInFlight,
                });
            }
            self.graph[idx].generation.0 += 1;
            if self.all_parents_converged(idx) {
                self.graph[idx].effective_spec_hash = compute_node_effective_hash(&self.graph, idx);
                self.graph[idx].state = ResourceState::Runnable {
                    op: if had_converged {
                        Operation::Update
                    } else {
                        Operation::Create
                    },
                    next_attempt: 1,
                };
            } else {
                self.graph[idx].state = ResourceState::Blocked;
            }
        }

        self.causal_invalidate_dependents(idx, &mut out);
        self.schedule_ready_nodes(now, &mut out);
        self.prune_top_stale_timers();
        out.next_wakeup = self.timers.peek().map(|r| r.0.0);
        out
    }

    /// Pure deterministic step function: consumes a batch of fenced events at `now`
    /// and returns WAL deltas, dispatched/cancelled commands, and the next wakeup.
    pub fn step_batch(&mut self, events: Vec<Routed<DomainEvent>>, now: MonoTime) -> StepOutput {
        let mut out = StepOutput::default();

        for ev in events {
            let Some(node) = self.graph.node_weight(ev.node) else {
                continue;
            };
            if node.generation != ev.generation {
                continue;
            }
            if matches!(
                node.state,
                ResourceState::InFlight { .. } | ResourceState::SuspectInspecting { .. }
            ) {
                self.in_flight = self.in_flight.saturating_sub(1);
            }
            self.apply_domain_event(ev.node, ev.generation, ev.payload, now, &mut out);
        }

        while let Some(&Reverse((due, idx, timer_gen))) = self.timers.peek() {
            if due > now {
                break;
            }
            self.timers.pop();

            let Some(node) = self.graph.node_weight_mut(idx) else {
                continue;
            };
            if node.generation != timer_gen {
                continue;
            }

            match node.state {
                ResourceState::Backoff {
                    op, next_attempt, ..
                } => {
                    node.state = ResourceState::Runnable { op, next_attempt };
                }
                ResourceState::SuspectBackoff {
                    op,
                    attempt,
                    idempotency_key,
                    inspect_attempt,
                    ..
                } => {
                    node.state = ResourceState::Suspect {
                        op,
                        attempt,
                        idempotency_key,
                        inspect_attempt,
                    };
                }
                _ => {}
            }
        }

        self.schedule_ready_nodes(now, &mut out);
        self.prune_top_stale_timers();
        out.next_wakeup = self.timers.peek().map(|r| r.0.0);
        out
    }

    fn prune_top_stale_timers(&mut self) {
        while let Some(&Reverse((due, idx, timer_gen))) = self.timers.peek() {
            let keep = self.graph.node_weight(idx).is_some_and(|node| {
                node.generation == timer_gen
                    && matches!(
                        node.state,
                        ResourceState::Backoff { until, .. }
                            | ResourceState::SuspectBackoff { until, .. }
                        if until == due
                    )
            });
            if keep {
                break;
            }
            self.timers.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::borrow::ToOwned;
    use alloc::vec;

    #[test]
    fn rejects_cyclic_and_duplicate_urn_graphs() {
        let mut g = StableDiGraph::new();
        let a = g.add_node(ResourceNode::new("a", [1u8; 32]));
        let b = g.add_node(ResourceNode::new("b", [2u8; 32]));
        g.add_edge(a, b, EdgeKind::HardDependency);
        g.add_edge(b, a, EdgeKind::HardDependency);
        assert_eq!(
            ReconcilerCore::new(g, 2, 1).err(),
            Some(EngineError::CyclicGraph)
        );

        let mut dup = StableDiGraph::new();
        dup.add_node(ResourceNode::new("same", [1u8; 32]));
        dup.add_node(ResourceNode::new("same", [2u8; 32]));
        assert_eq!(
            ReconcilerCore::new(dup, 2, 1).err(),
            Some(EngineError::DuplicateUrn("same".to_owned()))
        );
    }

    #[test]
    fn respects_max_concurrency_and_topological_unblocking() {
        let mut g = StableDiGraph::new();
        let root_a = g.add_node(ResourceNode::new("root-a", [1u8; 32]));
        let root_b = g.add_node(ResourceNode::new("root-b", [2u8; 32]));
        let child = g.add_node(ResourceNode::new("child", [3u8; 32]));
        g.add_edge(root_a, child, EdgeKind::HardDependency);
        g.add_edge(root_b, child, EdgeKind::HardDependency);

        let mut core = ReconcilerCore::new(g, 1, 1).unwrap();
        let step1 = core.step_batch(vec![], MonoTime(0));
        assert_eq!(step1.commands.len(), 1);
        core.assert_invariants();

        let first_cmd = &step1.commands[0];
        let step2 = core.step_batch(
            vec![Routed {
                node: first_cmd.node,
                generation: first_cmd.generation,
                payload: DomainEvent::OpSucceeded {
                    actual_checksum: [10u8; 32],
                },
            }],
            MonoTime(5),
        );
        assert_eq!(step2.commands.len(), 1);
        assert_ne!(step2.commands[0].node, child);

        let second_cmd = &step2.commands[0];
        let step3 = core.step_batch(
            vec![Routed {
                node: second_cmd.node,
                generation: second_cmd.generation,
                payload: DomainEvent::OpSucceeded {
                    actual_checksum: [20u8; 32],
                },
            }],
            MonoTime(10),
        );
        assert_eq!(step3.commands.len(), 1);
        assert_eq!(step3.commands[0].node, child);

        let third_cmd = &step3.commands[0];
        let step4 = core.step_batch(
            vec![Routed {
                node: third_cmd.node,
                generation: third_cmd.generation,
                payload: DomainEvent::OpSucceeded {
                    actual_checksum: [30u8; 32],
                },
            }],
            MonoTime(15),
        );
        assert!(step4.commands.is_empty());
        assert!(core.is_quiescent());
        assert_eq!(core.summary().converged, 3);
    }
}
