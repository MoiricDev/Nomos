use crate::dag::ReconcilerCore;
use crate::hash::compute_node_effective_hash;
use crate::types::{
    DomainCommand, Operation, ResourceState, Routed, StepOutput, WalOutcome, WalRecord,
};
use alloc::collections::{BTreeSet, VecDeque};
use alloc::format;
use alloc::vec::Vec;
use petgraph::Direction;
use petgraph::stable_graph::NodeIndex;

impl ReconcilerCore {
    pub(crate) fn unblock_dependents(&mut self, completed: NodeIndex, out: &mut StepOutput) {
        let mut queue = VecDeque::from([completed]);
        while let Some(curr) = queue.pop_front() {
            let dependents: Vec<NodeIndex> = self
                .graph
                .neighbors_directed(curr, Direction::Outgoing)
                .collect();

            for dep in dependents {
                if !matches!(self.graph[dep].state, ResourceState::Blocked)
                    || !self.all_parents_converged(dep)
                {
                    continue;
                }

                let desired_effective = compute_node_effective_hash(&self.graph, dep);
                let node = &mut self.graph[dep];
                node.effective_spec_hash = desired_effective;
                match node.last_converged {
                    Some(snap) if snap.effective_spec_hash == desired_effective => {
                        node.generation.0 += 1;
                        node.state = ResourceState::Converged {
                            checksum: snap.actual_checksum,
                            effective_hash: desired_effective,
                        };
                        out.wal_deltas.push(WalRecord::Outcome {
                            boot_epoch: self.boot_epoch,
                            urn: node.urn.clone(),
                            generation: node.generation.0,
                            outcome: WalOutcome::Converged {
                                actual_checksum: snap.actual_checksum,
                                effective_spec_hash: desired_effective,
                            },
                        });
                        queue.push_back(dep);
                    }
                    Some(_) => {
                        node.state = ResourceState::Runnable {
                            op: Operation::Update,
                            next_attempt: 1,
                        };
                    }
                    None => {
                        node.state = ResourceState::Runnable {
                            op: Operation::Create,
                            next_attempt: 1,
                        };
                    }
                }
            }
        }
    }

    pub(crate) fn causal_invalidate_dependents(&mut self, root: NodeIndex, out: &mut StepOutput) {
        let mut visited = BTreeSet::new();
        let mut queue: VecDeque<NodeIndex> = self
            .graph
            .neighbors_directed(root, Direction::Outgoing)
            .collect();

        while let Some(curr) = queue.pop_front() {
            if !visited.insert(curr) {
                continue;
            }
            for next in self.graph.neighbors_directed(curr, Direction::Outgoing) {
                queue.push_back(next);
            }

            let node = &mut self.graph[curr];
            match node.state {
                ResourceState::Poisoned { .. }
                | ResourceState::Suspect { .. }
                | ResourceState::SuspectInspecting { .. }
                | ResourceState::SuspectBackoff { .. }
                | ResourceState::Blocked => {}
                ResourceState::InFlight { .. } => {
                    let old_gen = node.generation;
                    self.in_flight = self.in_flight.saturating_sub(1);
                    node.generation.0 += 1;
                    node.state = ResourceState::Blocked;
                    out.commands.push(Routed {
                        node: curr,
                        generation: old_gen,
                        payload: DomainCommand::CancelInFlight,
                    });
                }
                ResourceState::Converged { .. }
                | ResourceState::Runnable { .. }
                | ResourceState::Backoff { .. } => {
                    node.generation.0 += 1;
                    node.state = ResourceState::Blocked;
                }
            }
        }
    }

    pub(crate) fn poison_dependents(&mut self, failed: NodeIndex, out: &mut StepOutput) {
        let mut queue = VecDeque::from([failed]);
        while let Some(curr) = queue.pop_front() {
            let dependents: Vec<NodeIndex> = self
                .graph
                .neighbors_directed(curr, Direction::Outgoing)
                .collect();
            let curr_urn = self.graph[curr].urn.clone();
            for dep in dependents {
                let node = &mut self.graph[dep];
                if matches!(node.state, ResourceState::Poisoned { .. }) {
                    continue;
                }
                if matches!(
                    node.state,
                    ResourceState::InFlight { .. } | ResourceState::SuspectInspecting { .. }
                ) {
                    let old_gen = node.generation;
                    self.in_flight = self.in_flight.saturating_sub(1);
                    out.commands.push(Routed {
                        node: dep,
                        generation: old_gen,
                        payload: DomainCommand::CancelInFlight,
                    });
                }
                node.generation.0 += 1;
                let reason = format!("Upstream dependency {curr_urn} failed");
                node.state = ResourceState::Poisoned {
                    reason: reason.clone(),
                };
                out.wal_deltas.push(WalRecord::Outcome {
                    boot_epoch: self.boot_epoch,
                    urn: node.urn.clone(),
                    generation: node.generation.0,
                    outcome: WalOutcome::Poisoned { reason },
                });
                queue.push_back(dep);
            }
        }
    }

    pub(crate) fn all_parents_converged(&self, idx: NodeIndex) -> bool {
        self.graph
            .neighbors_directed(idx, Direction::Incoming)
            .all(|parent| matches!(self.graph[parent].state, ResourceState::Converged { .. }))
    }

    pub(crate) fn any_parent_poisoned(&self, idx: NodeIndex) -> bool {
        self.graph
            .neighbors_directed(idx, Direction::Incoming)
            .any(|parent| matches!(self.graph[parent].state, ResourceState::Poisoned { .. }))
    }
}
