use crate::dag::ReconcilerCore;
use crate::hash::{backoff_ms, compute_node_effective_hash};
use crate::types::{
    ConvergedSnapshot, DomainCommand, DomainEvent, Generation, MAX_INSPECT_RETRIES, MAX_RETRIES,
    MonoTime, Operation, ResourceState, Routed, StepOutput, WalOutcome, WalRecord,
};
use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use core::cmp::Reverse;
use petgraph::stable_graph::NodeIndex;

impl ReconcilerCore {
    pub(crate) fn apply_domain_event(
        &mut self,
        idx: NodeIndex,
        matched_gen: Generation,
        event: DomainEvent,
        now: MonoTime,
        out: &mut StepOutput,
    ) {
        let prev_state = self.graph[idx].state.clone();
        match event {
            DomainEvent::OpSucceeded { actual_checksum } => {
                if !matches!(prev_state, ResourceState::InFlight { .. }) {
                    return;
                }
                let node = &mut self.graph[idx];
                node.generation.0 += 1;
                let effective_hash = node.effective_spec_hash;
                node.last_converged = Some(ConvergedSnapshot {
                    actual_checksum,
                    effective_spec_hash: effective_hash,
                });
                node.state = ResourceState::Converged {
                    checksum: actual_checksum,
                    effective_hash,
                };
                out.wal_deltas.push(WalRecord::Outcome {
                    boot_epoch: self.boot_epoch,
                    urn: node.urn.clone(),
                    generation: node.generation.0,
                    outcome: WalOutcome::Converged {
                        actual_checksum,
                        effective_spec_hash: effective_hash,
                    },
                });
                self.unblock_dependents(idx, out);
            }
            DomainEvent::OpFailed { error, retryable } => {
                let ResourceState::InFlight { op, attempt, .. } = prev_state else {
                    return;
                };
                if retryable && attempt < MAX_RETRIES {
                    self.schedule_retry_backoff(idx, op, attempt + 1, now, out);
                } else {
                    self.mark_node_poisoned(idx, error, out);
                }
            }
            DomainEvent::OpTimedOut => {
                let ResourceState::InFlight {
                    op,
                    attempt,
                    idempotency_key,
                } = prev_state
                else {
                    return;
                };
                let node = &mut self.graph[idx];
                node.generation.0 += 1;
                let next_gen = node.generation;
                node.state = ResourceState::Suspect {
                    op,
                    attempt,
                    idempotency_key,
                    inspect_attempt: 0,
                };
                out.wal_deltas.push(WalRecord::Outcome {
                    boot_epoch: self.boot_epoch,
                    urn: node.urn.clone(),
                    generation: next_gen.0,
                    outcome: WalOutcome::Suspect {
                        op,
                        attempt,
                        idempotency_key,
                    },
                });
            }
            DomainEvent::InspectConfirmedExists { actual_checksum } => {
                self.handle_inspect_exists(idx, &prev_state, actual_checksum, out);
            }
            DomainEvent::InspectConfirmedNotFound => {
                self.handle_inspect_not_found(idx, &prev_state, now, out);
            }
            DomainEvent::InspectTransientError { error } => {
                self.handle_inspect_transient_error(idx, &prev_state, error, now, out);
            }
            DomainEvent::DriftDetected { actual_checksum } => {
                if matches!(
                    prev_state,
                    ResourceState::Poisoned { .. }
                        | ResourceState::Suspect { .. }
                        | ResourceState::SuspectInspecting { .. }
                        | ResourceState::SuspectBackoff { .. }
                ) {
                    return;
                }
                if matches!(prev_state, ResourceState::InFlight { .. }) {
                    out.commands.push(Routed {
                        node: idx,
                        generation: matched_gen,
                        payload: DomainCommand::CancelInFlight,
                    });
                }
                self.graph[idx].generation.0 += 1;
                if let Some(snap) = &mut self.graph[idx].last_converged {
                    snap.actual_checksum = actual_checksum;
                }
                if self.all_parents_converged(idx) {
                    self.graph[idx].effective_spec_hash =
                        compute_node_effective_hash(&self.graph, idx);
                    self.graph[idx].state = ResourceState::Runnable {
                        op: Operation::Update,
                        next_attempt: 1,
                    };
                } else {
                    self.graph[idx].state = ResourceState::Blocked;
                }
                self.causal_invalidate_dependents(idx, out);
            }
        }
    }

    fn handle_inspect_exists(
        &mut self,
        idx: NodeIndex,
        prev_state: &ResourceState,
        actual_checksum: [u8; 32],
        out: &mut StepOutput,
    ) {
        if !matches!(prev_state, ResourceState::SuspectInspecting { .. }) {
            return;
        }
        let recorded_effective = self.graph[idx].effective_spec_hash;
        self.graph[idx].last_converged = Some(ConvergedSnapshot {
            actual_checksum,
            effective_spec_hash: recorded_effective,
        });

        if self.any_parent_poisoned(idx) {
            self.mark_node_poisoned(idx, "Upstream dependency poisoned".to_owned(), out);
        } else if !self.all_parents_converged(idx) {
            self.graph[idx].generation.0 += 1;
            self.graph[idx].state = ResourceState::Blocked;
        } else {
            self.graph[idx].generation.0 += 1;
            let next_gen = self.graph[idx].generation;
            let desired_effective = compute_node_effective_hash(&self.graph, idx);
            self.graph[idx].effective_spec_hash = desired_effective;
            if desired_effective == recorded_effective {
                let urn = self.graph[idx].urn.clone();
                self.graph[idx].state = ResourceState::Converged {
                    checksum: actual_checksum,
                    effective_hash: desired_effective,
                };
                out.wal_deltas.push(WalRecord::Outcome {
                    boot_epoch: self.boot_epoch,
                    urn,
                    generation: next_gen.0,
                    outcome: WalOutcome::Converged {
                        actual_checksum,
                        effective_spec_hash: desired_effective,
                    },
                });
                self.unblock_dependents(idx, out);
            } else {
                self.graph[idx].state = ResourceState::Runnable {
                    op: Operation::Update,
                    next_attempt: 1,
                };
            }
        }
    }

    fn handle_inspect_not_found(
        &mut self,
        idx: NodeIndex,
        prev_state: &ResourceState,
        now: MonoTime,
        out: &mut StepOutput,
    ) {
        let ResourceState::SuspectInspecting { op, attempt, .. } = *prev_state else {
            return;
        };
        if self.any_parent_poisoned(idx) {
            self.mark_node_poisoned(idx, "Upstream dependency poisoned".to_owned(), out);
        } else if attempt < MAX_RETRIES {
            if self.all_parents_converged(idx) {
                self.schedule_retry_backoff(idx, op, attempt + 1, now, out);
            } else {
                self.graph[idx].generation.0 += 1;
                self.graph[idx].state = ResourceState::Blocked;
            }
        } else {
            self.mark_node_poisoned(
                idx,
                "Operation timed out and resource absent after max retries".to_owned(),
                out,
            );
        }
    }

    fn handle_inspect_transient_error(
        &mut self,
        idx: NodeIndex,
        prev_state: &ResourceState,
        error: String,
        now: MonoTime,
        out: &mut StepOutput,
    ) {
        let ResourceState::SuspectInspecting {
            op,
            attempt,
            idempotency_key,
            inspect_attempt,
        } = *prev_state
        else {
            return;
        };
        if inspect_attempt + 1 < MAX_INSPECT_RETRIES {
            let node = &mut self.graph[idx];
            node.generation.0 += 1;
            let next_gen = node.generation;
            let delay_ms = backoff_ms(inspect_attempt);
            let until = now.add_ms(delay_ms);
            node.state = ResourceState::SuspectBackoff {
                op,
                attempt,
                idempotency_key,
                inspect_attempt: inspect_attempt + 1,
                until,
            };
            self.timers.push(Reverse((until, idx, next_gen)));
        } else {
            self.mark_node_poisoned(idx, format!("Inspection exhausted retries: {error}"), out);
        }
    }

    fn schedule_retry_backoff(
        &mut self,
        idx: NodeIndex,
        op: Operation,
        next_attempt: u32,
        now: MonoTime,
        out: &mut StepOutput,
    ) {
        let node = &mut self.graph[idx];
        node.generation.0 += 1;
        let next_gen = node.generation;
        let delay_ms = backoff_ms(next_attempt.saturating_sub(2));
        let until = now.add_ms(delay_ms);
        node.state = ResourceState::Backoff {
            op,
            next_attempt,
            until,
        };
        self.timers.push(Reverse((until, idx, next_gen)));
        out.wal_deltas.push(WalRecord::Outcome {
            boot_epoch: self.boot_epoch,
            urn: node.urn.clone(),
            generation: next_gen.0,
            outcome: WalOutcome::Backoff {
                op,
                next_attempt,
                remaining_ms: delay_ms,
            },
        });
    }

    fn mark_node_poisoned(&mut self, idx: NodeIndex, reason: String, out: &mut StepOutput) {
        let node = &mut self.graph[idx];
        node.generation.0 += 1;
        let next_gen = node.generation;
        node.state = ResourceState::Poisoned {
            reason: reason.clone(),
        };
        out.wal_deltas.push(WalRecord::Outcome {
            boot_epoch: self.boot_epoch,
            urn: node.urn.clone(),
            generation: next_gen.0,
            outcome: WalOutcome::Poisoned { reason },
        });
        self.poison_dependents(idx, out);
    }
}
