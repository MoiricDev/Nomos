use green_reconciler::NodeIndex;
use green_reconciler::engine::{
    DomainCommand, DomainEvent, MAX_RETRIES, MonoTime, Operation, ReconcilerCore, ResourceState,
    Routed, WalRecord,
};
use green_reconciler::topology::build_green_infra_topology;
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha20Rng;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

#[derive(Debug, Clone)]
pub struct CloudResource {
    pub checksum: [u8; 32],
    pub effective_spec_hash: [u8; 32],
    pub create_count: u32,
    pub update_count: u32,
}

#[derive(Debug, Clone)]
pub struct SimulatedCloud {
    pub idempotency_log: BTreeMap<[u8; 32], [u8; 32]>,
    pub live: BTreeMap<String, CloudResource>,
}

impl SimulatedCloud {
    pub fn new() -> Self {
        Self {
            idempotency_log: BTreeMap::new(),
            live: BTreeMap::new(),
        }
    }

    pub fn execute_commit(
        &mut self,
        urn: &str,
        op: Operation,
        effective_spec_hash: [u8; 32],
        idempotency_key: [u8; 32],
        drift_salt: u64,
    ) -> [u8; 32] {
        if let Some(&existing_checksum) = self.idempotency_log.get(&idempotency_key) {
            return existing_checksum;
        }

        let mut hasher = blake3::Hasher::new();
        hasher.update(b"sim-cloud.resource.v1");
        hasher.update(urn.as_bytes());
        hasher.update(&effective_spec_hash);
        hasher.update(&drift_salt.to_le_bytes());
        let checksum = *hasher.finalize().as_bytes();

        let entry = self.live.entry(urn.to_owned()).or_insert(CloudResource {
            checksum,
            effective_spec_hash,
            create_count: 0,
            update_count: 0,
        });
        entry.checksum = checksum;
        entry.effective_spec_hash = effective_spec_hash;
        match op {
            Operation::Create => entry.create_count += 1,
            Operation::Update => entry.update_count += 1,
            Operation::Delete | Operation::Inspect => {}
        }

        self.idempotency_log.insert(idempotency_key, checksum);
        checksum
    }

    pub fn inspect(&self, idempotency_key: &[u8; 32]) -> DomainEvent {
        match self.idempotency_log.get(idempotency_key) {
            Some(&actual_checksum) => DomainEvent::InspectConfirmedExists { actual_checksum },
            None => DomainEvent::InspectConfirmedNotFound,
        }
    }
}

pub fn spec_hash(tag: &[u8]) -> [u8; 32] {
    *blake3::hash(tag).as_bytes()
}

#[derive(Debug, Clone)]
struct QueuedEvent {
    deliver_at: MonoTime,
    seq: u64,
    event: Routed<DomainEvent>,
}

impl PartialEq for QueuedEvent {
    fn eq(&self, other: &Self) -> bool {
        self.deliver_at == other.deliver_at && self.seq == other.seq
    }
}

impl Eq for QueuedEvent {}

impl PartialOrd for QueuedEvent {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for QueuedEvent {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.deliver_at
            .cmp(&other.deliver_at)
            .then_with(|| self.seq.cmp(&other.seq))
    }
}

pub fn run_chaos_seed(seed: u64) {
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let topo = build_green_infra_topology("moiric").unwrap();
    let desired_graph = topo.graph;
    let total_nodes = desired_graph.node_count();

    let max_concurrency = rng.random_range(1..=6);
    let mut boot_epoch = 1u64;
    let mut now = MonoTime(0);
    let mut seq = 0u64;
    let mut drift_salt = 1u64;
    let mut wal: Vec<WalRecord> = Vec::new();
    let mut cloud = SimulatedCloud::new();
    let mut core = ReconcilerCore::new(desired_graph.clone(), max_concurrency, boot_epoch).unwrap();
    let mut network: BinaryHeap<Reverse<QueuedEvent>> = BinaryHeap::new();
    let mut faults_remaining = 30u32;
    let mut crashes_remaining = 4u32;
    let mut faults_per_urn: BTreeMap<String, u32> = BTreeMap::new();

    for _step_idx in 0..1500 {
        let mut ready_events = Vec::new();
        while let Some(Reverse(top)) = network.peek() {
            if top.deliver_at > now {
                break;
            }
            ready_events.push(network.pop().unwrap().0.event);
        }

        if faults_remaining > 0 && rng.random_bool(0.04) {
            let converged_nodes: Vec<NodeIndex> = core
                .graph()
                .node_indices()
                .filter(|&i| matches!(core.graph()[i].state, ResourceState::Converged { .. }))
                .collect();
            if !converged_nodes.is_empty() {
                let idx = converged_nodes[rng.random_range(0..converged_nodes.len())];
                faults_remaining -= 1;
                drift_salt += 1;
                ready_events.push(Routed {
                    node: idx,
                    generation: core.graph()[idx].generation,
                    payload: DomainEvent::DriftDetected {
                        actual_checksum: spec_hash(&drift_salt.to_le_bytes()),
                    },
                });
            }
        }

        let step = core.step_batch(ready_events, now);
        core.assert_invariants();

        if crashes_remaining > 0 && !step.wal_deltas.is_empty() && rng.random_bool(0.05) {
            crashes_remaining -= 1;
            boot_epoch += 1;
            now = MonoTime(0);
            network.clear();
            core = ReconcilerCore::recover_from_wal(
                desired_graph.clone(),
                &wal,
                boot_epoch,
                max_concurrency,
                now,
            )
            .unwrap();
            core.assert_invariants();
            continue;
        }

        wal.extend(step.wal_deltas.clone());

        if crashes_remaining > 0 && !step.commands.is_empty() && rng.random_bool(0.05) {
            for cmd in &step.commands {
                if let DomainCommand::ExecuteOp {
                    urn,
                    op,
                    effective_spec_hash,
                    idempotency_key,
                } = &cmd.payload
                    && rng.random_bool(0.5)
                {
                    drift_salt += 1;
                    cloud.execute_commit(
                        urn,
                        *op,
                        *effective_spec_hash,
                        *idempotency_key,
                        drift_salt,
                    );
                }
            }
            crashes_remaining -= 1;
            boot_epoch += 1;
            now = MonoTime(0);
            network.clear();
            core = ReconcilerCore::recover_from_wal(
                desired_graph.clone(),
                &wal,
                boot_epoch,
                max_concurrency,
                now,
            )
            .unwrap();
            core.assert_invariants();
            continue;
        }

        for routed in step.commands {
            let deliver_at = now.add_ms(rng.random_range(1..=40));
            let ev = match routed.payload {
                DomainCommand::CancelInFlight => continue,
                DomainCommand::InspectByIdempotencyKey {
                    idempotency_key, ..
                } => {
                    if faults_remaining > 0 && rng.random_bool(0.12) {
                        faults_remaining -= 1;
                        DomainEvent::InspectTransientError {
                            error: "sim inspect 503".to_owned(),
                        }
                    } else {
                        cloud.inspect(&idempotency_key)
                    }
                }
                DomainCommand::ExecuteOp {
                    urn,
                    op,
                    effective_spec_hash,
                    idempotency_key,
                } => {
                    let urn_faults = faults_per_urn.get(&urn).copied().unwrap_or(0);
                    if faults_remaining > 0 && urn_faults < MAX_RETRIES - 1 && rng.random_bool(0.18)
                    {
                        faults_remaining -= 1;
                        *faults_per_urn.entry(urn.clone()).or_insert(0) += 1;
                        if rng.random_bool(0.5) {
                            drift_salt += 1;
                            cloud.execute_commit(
                                &urn,
                                op,
                                effective_spec_hash,
                                idempotency_key,
                                drift_salt,
                            );
                            DomainEvent::OpTimedOut
                        } else {
                            DomainEvent::OpFailed {
                                error: "sim 429".to_owned(),
                                retryable: true,
                            }
                        }
                    } else {
                        drift_salt += 1;
                        let actual_checksum = cloud.execute_commit(
                            &urn,
                            op,
                            effective_spec_hash,
                            idempotency_key,
                            drift_salt,
                        );
                        DomainEvent::OpSucceeded { actual_checksum }
                    }
                }
            };
            seq += 1;
            network.push(Reverse(QueuedEvent {
                deliver_at,
                seq,
                event: Routed {
                    node: routed.node,
                    generation: routed.generation,
                    payload: ev,
                },
            }));
        }

        if core.is_quiescent() && network.is_empty() {
            break;
        }

        let next_net = network.peek().map(|r| r.0.deliver_at);
        now = match (next_net, step.next_wakeup) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => now.add_ms(1),
        };
    }

    assert!(
        core.is_quiescent(),
        "seed {seed} failed to reach quiescence"
    );
    assert_eq!(
        core.summary().converged,
        total_nodes,
        "seed {seed} summary: {:?}",
        core.summary()
    );
    assert_eq!(cloud.live.len(), total_nodes);
    core.assert_invariants();
}
