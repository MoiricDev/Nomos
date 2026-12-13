use green_reconciler::StableDiGraph;
use green_reconciler::engine::{
    DomainCommand, DomainEvent, EdgeKind, Generation, MonoTime, ReconcilerCore, ResourceNode,
    Routed,
};
use green_reconciler::topology::build_green_infra_topology;
use shell::runtime::{ProviderExecutor, run_runtime, run_runtime_with_events};
use shell::wal::{JsonlFileWal, MemoryWal};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;

struct MockClusterProvider {
    seen_keys: Mutex<BTreeMap<[u8; 32], [u8; 32]>>,
    retry_once_urn: String,
    retried_once: AtomicUsize,
}

impl ProviderExecutor for MockClusterProvider {
    async fn execute(&self, cmd: DomainCommand, cancel: CancellationToken) -> Option<DomainEvent> {
        match cmd {
            DomainCommand::ExecuteOp {
                urn,
                effective_spec_hash,
                idempotency_key,
                ..
            } => {
                tokio::select! {
                    _ = cancel.cancelled() => return None,
                    _ = tokio::time::sleep(Duration::from_millis(5)) => {}
                }

                if urn == self.retry_once_urn
                    && self.retried_once.fetch_add(1, Ordering::SeqCst) == 0
                {
                    return Some(DomainEvent::OpFailed {
                        error: "simulated 429 burst".to_owned(),
                        retryable: true,
                    });
                }

                let mut keys = self.seen_keys.lock().unwrap();
                let checksum = *keys.entry(idempotency_key).or_insert_with(|| {
                    let mut out = effective_spec_hash;
                    out[0] ^= 0x5A;
                    out
                });
                Some(DomainEvent::OpSucceeded {
                    actual_checksum: checksum,
                })
            }
            DomainCommand::InspectByIdempotencyKey {
                idempotency_key, ..
            } => {
                let keys = self.seen_keys.lock().unwrap();
                match keys.get(&idempotency_key) {
                    Some(&actual_checksum) => {
                        Some(DomainEvent::InspectConfirmedExists { actual_checksum })
                    }
                    None => Some(DomainEvent::InspectConfirmedNotFound),
                }
            }
            DomainCommand::CancelInFlight => None,
        }
    }
}

#[tokio::test]
async fn group_commit_wal_batches_concurrent_nodes_and_recovers_cleanly() {
    let topo = build_green_infra_topology("moiric").unwrap();
    let total_nodes = topo.graph.node_count();

    let wal_path = std::env::temp_dir().join(format!(
        "green-infra-group-commit-{}-{:?}.jsonl",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_file(&wal_path);

    let core = ReconcilerCore::new(topo.graph.clone(), 6, 1).unwrap();
    let wal = JsonlFileWal::open(&wal_path).await.unwrap();
    let provider = Arc::new(MockClusterProvider {
        seen_keys: Mutex::new(BTreeMap::new()),
        retry_once_urn: "gcp.vpc/green-infra-vpc".to_owned(),
        retried_once: AtomicUsize::new(0),
    });

    let report = run_runtime(core, wal, provider).await.unwrap();
    assert!(report.core.is_quiescent());
    assert_eq!(report.core.summary().converged, total_nodes);
    report.core.assert_invariants();

    assert!(report.wal_records_committed >= total_nodes * 2);
    assert!(report.wal_batches_committed < report.wal_records_committed);

    let mut raw = tokio::fs::read(&wal_path).await.unwrap();
    raw.extend_from_slice(b"{\"partial_unflushed_line\":");
    tokio::fs::write(&wal_path, &raw).await.unwrap();

    let loaded = JsonlFileWal::load_records(&wal_path).await.unwrap();
    let mut recovered =
        ReconcilerCore::recover_from_wal(topo.graph, &loaded, 2, 6, MonoTime(0)).unwrap();
    let step = recovered.step_batch(vec![], MonoTime(0));
    assert!(step.commands.is_empty());
    assert!(recovered.is_quiescent());
    assert_eq!(recovered.summary().converged, total_nodes);

    let _ = std::fs::remove_file(&wal_path);
}

struct DriftCancellingProvider {
    child_started: Arc<Notify>,
    child_cancelled: AtomicUsize,
    child_attempts: AtomicUsize,
}

impl ProviderExecutor for DriftCancellingProvider {
    async fn execute(&self, cmd: DomainCommand, cancel: CancellationToken) -> Option<DomainEvent> {
        let DomainCommand::ExecuteOp {
            urn,
            effective_spec_hash,
            ..
        } = cmd
        else {
            return None;
        };

        if urn == "child" {
            let attempt = self.child_attempts.fetch_add(1, Ordering::SeqCst);
            if attempt == 0 {
                self.child_started.notify_one();
                tokio::select! {
                    _ = cancel.cancelled() => {
                        self.child_cancelled.fetch_add(1, Ordering::SeqCst);
                        return None;
                    }
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }
        }

        Some(DomainEvent::OpSucceeded {
            actual_checksum: effective_spec_hash,
        })
    }
}

#[tokio::test]
async fn runtime_cancels_in_flight_child_via_cancellation_token_on_parent_drift() {
    let mut g = StableDiGraph::new();
    let parent = g.add_node(ResourceNode::new("parent", [1u8; 32]));
    let child = g.add_node(ResourceNode::new("child", [2u8; 32]));
    g.add_edge(parent, child, EdgeKind::OutputBinding);

    let core = ReconcilerCore::new(g, 4, 1).unwrap();
    let wal = MemoryWal::default();
    let child_started = Arc::new(Notify::new());
    let provider = Arc::new(DriftCancellingProvider {
        child_started: Arc::clone(&child_started),
        child_cancelled: AtomicUsize::new(0),
        child_attempts: AtomicUsize::new(0),
    });

    let (ext_tx, ext_rx) = mpsc::unbounded_channel();
    let runtime_handle = tokio::spawn({
        let provider = Arc::clone(&provider);
        async move { run_runtime_with_events(core, wal, provider, Some(ext_rx)).await }
    });

    child_started.notified().await;
    ext_tx
        .send(Routed {
            node: parent,
            generation: Generation(2),
            payload: DomainEvent::DriftDetected {
                actual_checksum: [9u8; 32],
            },
        })
        .unwrap();

    let report = runtime_handle.await.unwrap().unwrap();
    assert_eq!(report.cancellations_sent, 1);
    assert_eq!(provider.child_cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(report.core.summary().converged, 2);
    assert!(report.core.is_quiescent());
}
