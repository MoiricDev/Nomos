use crate::dag::ReconcilerCore;
use crate::hash::{compute_idempotency_key, compute_node_effective_hash};
use crate::types::{DomainCommand, MonoTime, ResourceState, Routed, StepOutput, WalRecord};

impl ReconcilerCore {
    pub(crate) fn schedule_ready_nodes(&mut self, _now: MonoTime, out: &mut StepOutput) {
        for i in 0..self.topo_order.len() {
            if self.in_flight >= self.max_concurrency {
                return;
            }
            let idx = self.topo_order[i];
            let ResourceState::Suspect {
                op,
                attempt,
                idempotency_key,
                inspect_attempt,
            } = self.graph[idx].state
            else {
                continue;
            };

            let node = &mut self.graph[idx];
            node.generation.0 += 1;
            node.state = ResourceState::SuspectInspecting {
                op,
                attempt,
                idempotency_key,
                inspect_attempt,
            };
            self.in_flight += 1;
            out.commands.push(Routed {
                node: idx,
                generation: node.generation,
                payload: DomainCommand::InspectByIdempotencyKey {
                    urn: node.urn.clone(),
                    idempotency_key,
                },
            });
        }

        for i in 0..self.topo_order.len() {
            if self.in_flight >= self.max_concurrency {
                return;
            }
            let idx = self.topo_order[i];
            let ResourceState::Runnable { op, next_attempt } = self.graph[idx].state else {
                continue;
            };
            if !self.all_parents_converged(idx) {
                continue;
            }

            let effective_spec_hash = compute_node_effective_hash(&self.graph, idx);
            let node = &mut self.graph[idx];
            node.effective_spec_hash = effective_spec_hash;
            node.generation.0 += 1;
            let next_gen = node.generation;
            let idempotency_key =
                compute_idempotency_key(&node.urn, &effective_spec_hash, op, next_gen);
            node.state = ResourceState::InFlight {
                op,
                attempt: next_attempt,
                idempotency_key,
            };
            self.in_flight += 1;

            let cmd = DomainCommand::ExecuteOp {
                urn: node.urn.clone(),
                op,
                effective_spec_hash,
                idempotency_key,
            };
            if cmd.is_mutating() {
                out.wal_deltas.push(WalRecord::Intent {
                    boot_epoch: self.boot_epoch,
                    urn: node.urn.clone(),
                    generation: next_gen.0,
                    op,
                    effective_spec_hash,
                    idempotency_key,
                    attempt: next_attempt,
                });
            }
            out.commands.push(Routed {
                node: idx,
                generation: next_gen,
                payload: cmd,
            });
        }
    }
}
