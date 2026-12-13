use crate::dag::ReconcilerCore;
use crate::hash::compute_node_effective_hash;
use crate::types::{
    ConvergedSnapshot, EdgeKind, EngineError, Generation, MonoTime, Operation, ReconcileSummary,
    ResourceNode, ResourceState, WalOutcome, WalRecord, latest_wal_per_urn,
};
use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Reverse;
use petgraph::Direction;
use petgraph::algo::{is_cyclic_directed, toposort};
use petgraph::stable_graph::{NodeIndex, StableDiGraph};

impl ReconcilerCore {
    /// Reconstructs reconciler state after a crash/restart by replaying WAL records
    /// against `desired_graph` under a fresh `new_boot_epoch` and virtual `now`.
    pub fn recover_from_wal(
        mut desired_graph: StableDiGraph<ResourceNode, EdgeKind>,
        wal_records: &[WalRecord],
        new_boot_epoch: u64,
        max_concurrency: usize,
        now: MonoTime,
    ) -> Result<Self, EngineError> {
        let (urn_index, topo_order) = validate_graph(&desired_graph, max_concurrency)?;
        let latest_per_urn = latest_wal_per_urn(wal_records);
        let mut timers = BinaryHeap::new();

        for &idx in &topo_order {
            let any_parent_poisoned = desired_graph
                .neighbors_directed(idx, Direction::Incoming)
                .any(|p| matches!(desired_graph[p].state, ResourceState::Poisoned { .. }));
            let all_parents_converged = desired_graph
                .neighbors_directed(idx, Direction::Incoming)
                .all(|p| matches!(desired_graph[p].state, ResourceState::Converged { .. }));
            let desired_effective = compute_node_effective_hash(&desired_graph, idx);

            let urn = desired_graph[idx].urn.clone();
            let latest = latest_per_urn.get(urn.as_str()).copied();

            match latest {
                Some(WalRecord::Intent {
                    generation,
                    op,
                    effective_spec_hash,
                    idempotency_key,
                    attempt,
                    ..
                }) => {
                    let node = &mut desired_graph[idx];
                    node.generation = Generation(generation.saturating_add(1));
                    node.effective_spec_hash = *effective_spec_hash;
                    node.state = ResourceState::Suspect {
                        op: *op,
                        attempt: *attempt,
                        idempotency_key: *idempotency_key,
                        inspect_attempt: 0,
                    };
                }
                Some(WalRecord::Outcome {
                    generation,
                    outcome,
                    ..
                }) => {
                    let next_gen = Generation(generation.saturating_add(1));
                    apply_wal_outcome(
                        &mut desired_graph[idx],
                        idx,
                        next_gen,
                        outcome,
                        any_parent_poisoned,
                        all_parents_converged,
                        desired_effective,
                        now,
                        &mut timers,
                    );
                }
                None => {
                    let node = &mut desired_graph[idx];
                    node.generation = Generation(0);
                    node.effective_spec_hash = desired_effective;
                    node.state = if any_parent_poisoned {
                        ResourceState::Poisoned {
                            reason: "Upstream dependency poisoned".to_owned(),
                        }
                    } else if all_parents_converged {
                        ResourceState::Runnable {
                            op: Operation::Create,
                            next_attempt: 1,
                        }
                    } else {
                        ResourceState::Blocked
                    };
                }
            }
        }

        Ok(Self {
            graph: desired_graph,
            urn_index,
            topo_order,
            in_flight: 0,
            max_concurrency,
            boot_epoch: new_boot_epoch,
            timers,
        })
    }

    pub fn graph(&self) -> &StableDiGraph<ResourceNode, EdgeKind> {
        &self.graph
    }

    pub fn node_index_by_urn(&self, urn: &str) -> Option<NodeIndex> {
        self.urn_index.get(urn).copied()
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight
    }

    pub fn boot_epoch(&self) -> u64 {
        self.boot_epoch
    }

    pub fn is_quiescent(&self) -> bool {
        self.in_flight == 0
            && !self.graph.node_weights().any(|n| {
                matches!(
                    n.state,
                    ResourceState::Runnable { .. }
                        | ResourceState::InFlight { .. }
                        | ResourceState::Backoff { .. }
                        | ResourceState::Suspect { .. }
                        | ResourceState::SuspectInspecting { .. }
                        | ResourceState::SuspectBackoff { .. }
                )
            })
    }

    pub fn summary(&self) -> ReconcileSummary {
        let mut s = ReconcileSummary {
            total: self.graph.node_count(),
            ..Default::default()
        };
        for node in self.graph.node_weights() {
            match node.state {
                ResourceState::Converged { .. } => s.converged += 1,
                ResourceState::Blocked => s.blocked += 1,
                ResourceState::Runnable { .. } => s.runnable += 1,
                ResourceState::InFlight { .. } => s.in_flight += 1,
                ResourceState::Backoff { .. } => s.backoff += 1,
                ResourceState::Suspect { .. }
                | ResourceState::SuspectInspecting { .. }
                | ResourceState::SuspectBackoff { .. } => s.suspect += 1,
                ResourceState::Poisoned { .. } => s.poisoned += 1,
            }
        }
        s
    }

    /// Panics if any structural, concurrency, or dependency-ordering invariant is violated.
    pub fn assert_invariants(&self) {
        assert!(!is_cyclic_directed(&self.graph), "graph must stay acyclic");
        let actual_in_flight = self
            .graph
            .node_weights()
            .filter(|n| {
                matches!(
                    n.state,
                    ResourceState::InFlight { .. } | ResourceState::SuspectInspecting { .. }
                )
            })
            .count();
        assert_eq!(
            self.in_flight, actual_in_flight,
            "in_flight counter drifted from active state count"
        );
        assert!(
            self.in_flight <= self.max_concurrency,
            "in_flight {} exceeded max_concurrency {}",
            self.in_flight,
            self.max_concurrency
        );

        for idx in self.graph.node_indices() {
            let node = &self.graph[idx];
            if matches!(
                node.state,
                ResourceState::Converged { .. }
                    | ResourceState::Runnable { .. }
                    | ResourceState::InFlight { .. }
                    | ResourceState::Backoff { .. }
            ) {
                for parent in self.graph.neighbors_directed(idx, Direction::Incoming) {
                    assert!(
                        matches!(self.graph[parent].state, ResourceState::Converged { .. }),
                        "node {} in state {:?} has non-converged parent {} ({:?})",
                        node.urn,
                        node.state,
                        self.graph[parent].urn,
                        self.graph[parent].state
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_wal_outcome(
    node: &mut ResourceNode,
    idx: NodeIndex,
    next_gen: Generation,
    outcome: &WalOutcome,
    any_parent_poisoned: bool,
    all_parents_converged: bool,
    desired_effective: [u8; 32],
    now: MonoTime,
    timers: &mut BinaryHeap<Reverse<(MonoTime, NodeIndex, Generation)>>,
) {
    node.generation = next_gen;
    match outcome {
        WalOutcome::Suspect {
            op,
            attempt,
            idempotency_key,
        } => {
            node.state = ResourceState::Suspect {
                op: *op,
                attempt: *attempt,
                idempotency_key: *idempotency_key,
                inspect_attempt: 0,
            };
        }
        WalOutcome::Converged {
            actual_checksum,
            effective_spec_hash,
        } => {
            node.last_converged = Some(ConvergedSnapshot {
                actual_checksum: *actual_checksum,
                effective_spec_hash: *effective_spec_hash,
            });
            if any_parent_poisoned {
                node.state = ResourceState::Poisoned {
                    reason: "Upstream dependency poisoned".to_owned(),
                };
            } else if !all_parents_converged {
                node.state = ResourceState::Blocked;
            } else if *effective_spec_hash == desired_effective {
                node.effective_spec_hash = desired_effective;
                node.state = ResourceState::Converged {
                    checksum: *actual_checksum,
                    effective_hash: desired_effective,
                };
            } else {
                node.effective_spec_hash = desired_effective;
                node.state = ResourceState::Runnable {
                    op: Operation::Update,
                    next_attempt: 1,
                };
            }
        }
        WalOutcome::Backoff {
            op,
            next_attempt,
            remaining_ms,
        } => {
            node.effective_spec_hash = desired_effective;
            if any_parent_poisoned {
                node.state = ResourceState::Poisoned {
                    reason: "Upstream dependency poisoned".to_owned(),
                };
            } else if !all_parents_converged {
                node.state = ResourceState::Blocked;
            } else {
                let until = now.add_ms(*remaining_ms);
                node.state = ResourceState::Backoff {
                    op: *op,
                    next_attempt: *next_attempt,
                    until,
                };
                timers.push(Reverse((until, idx, next_gen)));
            }
        }
        WalOutcome::Poisoned { reason } => {
            node.state = ResourceState::Poisoned {
                reason: reason.clone(),
            };
        }
    }
}

pub(crate) fn validate_graph(
    graph: &StableDiGraph<ResourceNode, EdgeKind>,
    max_concurrency: usize,
) -> Result<(BTreeMap<String, NodeIndex>, Vec<NodeIndex>), EngineError> {
    if max_concurrency == 0 {
        return Err(EngineError::ZeroConcurrency);
    }
    if is_cyclic_directed(graph) {
        return Err(EngineError::CyclicGraph);
    }

    let mut urn_index = BTreeMap::new();
    for idx in graph.node_indices() {
        let urn = graph[idx].urn.clone();
        if urn_index.insert(urn.clone(), idx).is_some() {
            return Err(EngineError::DuplicateUrn(urn));
        }
    }

    let topo_order = toposort(graph, None).map_err(|_| EngineError::CyclicGraph)?;
    Ok((urn_index, topo_order))
}
