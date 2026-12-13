//! Real control-plane reconciler actor driving `green_reconciler::ReconcilerCore`
//! + WAL + `Nomos`'s `GcpCloudAdapter` for inspect/diff/reconcile.

use crate::snapshot::{RemoteClusterSnapshot, RemoteLogEntry, build_snapshot_from_core};
use green_reconciler::engine::{MonoTime, ReconcilerCore, ResourceState};
use green_reconciler::topology::{ResourceMeta, build_green_infra_topology};
use nomos_cloud::{CloudSubstrate, DriftStatus};
use nomos_cloud_gcp::GcpCloudAdapter;
use shell::moiric_cloud::{CloudExecMode, CloudReconcilerExecutor, moiric_topology_spec};
use shell::runtime::run_runtime;
use shell::wal::{JsonlFileWal, MemoryWal};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

enum ReconcilerMsg {
    Snapshot {
        logs: Vec<RemoteLogEntry>,
        reply: oneshot::Sender<Result<RemoteClusterSnapshot, String>>,
    },
    Diff {
        urn: String,
        now: MonoTime,
        logs: Vec<RemoteLogEntry>,
        reply: oneshot::Sender<Result<(RemoteClusterSnapshot, RemoteLogEntry), String>>,
    },
    Reconcile {
        urn: String,
        now: MonoTime,
        logs: Vec<RemoteLogEntry>,
        reply: oneshot::Sender<Result<(RemoteClusterSnapshot, RemoteLogEntry), String>>,
    },
}

/// Async handle communicating with the single-owner reconciler actor task.
#[derive(Clone)]
pub struct ReconcilerActorHandle {
    tx: mpsc::Sender<ReconcilerMsg>,
}

impl ReconcilerActorHandle {
    /// Spawns a reconciler actor owning `ReconcilerCore`, optional WAL path, and optional `GcpCloudAdapter`.
    pub fn spawn(
        project_id: String,
        wal_path: Option<PathBuf>,
        gcp_adapter: Option<Arc<GcpCloudAdapter>>,
    ) -> Result<Self, String> {
        let topo = build_green_infra_topology(&project_id).map_err(|e| e.to_string())?;
        let total_monthly_cents = topo.total_monthly_cents;
        let specs = topo.specs;
        let core = ReconcilerCore::new(topo.graph, 4, 1).map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::channel(32);

        let actor = ReconcilerActor {
            project_id,
            total_monthly_cents,
            specs,
            core: Some(core),
            wal_path,
            gcp_adapter,
            wal_batches_total: 0,
            last_drift_by_urn: BTreeMap::new(),
        };
        tokio::spawn(actor.run(rx));
        Ok(Self { tx })
    }

    pub async fn snapshot(
        &self,
        logs: Vec<RemoteLogEntry>,
    ) -> Result<RemoteClusterSnapshot, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ReconcilerMsg::Snapshot { logs, reply })
            .await
            .map_err(|_| "reconciler actor stopped".to_owned())?;
        rx.await
            .map_err(|_| "reconciler actor dropped reply".to_owned())?
    }

    pub async fn diff(
        &self,
        urn: String,
        now: MonoTime,
        logs: Vec<RemoteLogEntry>,
    ) -> Result<(RemoteClusterSnapshot, RemoteLogEntry), String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ReconcilerMsg::Diff {
                urn,
                now,
                logs,
                reply,
            })
            .await
            .map_err(|_| "reconciler actor stopped".to_owned())?;
        rx.await
            .map_err(|_| "reconciler actor dropped reply".to_owned())?
    }

    pub async fn reconcile(
        &self,
        urn: String,
        now: MonoTime,
        logs: Vec<RemoteLogEntry>,
    ) -> Result<(RemoteClusterSnapshot, RemoteLogEntry), String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(ReconcilerMsg::Reconcile {
                urn,
                now,
                logs,
                reply,
            })
            .await
            .map_err(|_| "reconciler actor stopped".to_owned())?;
        rx.await
            .map_err(|_| "reconciler actor dropped reply".to_owned())?
    }
}

struct ReconcilerActor {
    project_id: String,
    total_monthly_cents: u32,
    specs: BTreeMap<String, ResourceMeta>,
    core: Option<ReconcilerCore>,
    wal_path: Option<PathBuf>,
    gcp_adapter: Option<Arc<GcpCloudAdapter>>,
    wal_batches_total: usize,
    last_drift_by_urn: BTreeMap<String, usize>,
}

impl ReconcilerActor {
    async fn run(mut self, mut rx: mpsc::Receiver<ReconcilerMsg>) {
        while let Some(msg) = rx.recv().await {
            match msg {
                ReconcilerMsg::Snapshot { logs, reply } => {
                    let res = self.build_snapshot(&logs);
                    let _ = reply.send(res);
                }
                ReconcilerMsg::Diff {
                    urn,
                    now,
                    mut logs,
                    reply,
                } => {
                    let res = self.handle_diff(&urn, now, &mut logs).await;
                    let _ = reply.send(res);
                }
                ReconcilerMsg::Reconcile {
                    urn,
                    now,
                    mut logs,
                    reply,
                } => {
                    let res = self.handle_reconcile(&urn, now, &mut logs).await;
                    let _ = reply.send(res);
                }
            }
        }
    }

    fn build_snapshot(&self, logs: &[RemoteLogEntry]) -> Result<RemoteClusterSnapshot, String> {
        let core = self.core.as_ref().ok_or("reconciler core missing")?;
        Ok(build_snapshot_from_core(
            &self.project_id,
            self.total_monthly_cents,
            &self.specs,
            core,
            &self.last_drift_by_urn,
            logs,
        ))
    }

    async fn handle_diff(
        &mut self,
        urn: &str,
        now: MonoTime,
        logs: &mut Vec<RemoteLogEntry>,
    ) -> Result<(RemoteClusterSnapshot, RemoteLogEntry), String> {
        let entry = if let Some(adapter) = &self.gcp_adapter {
            let spec = moiric_topology_spec(&self.project_id);
            match adapter.plan_topology(&spec).await {
                Ok(plan) => {
                    let pending = plan.pending_changes();
                    for item in &plan.items {
                        let count = usize::from(item.status != DriftStatus::Match);
                        self.last_drift_by_urn.insert(item.name.clone(), count);
                    }
                    self.last_drift_by_urn.insert(urn.to_owned(), pending);
                    RemoteLogEntry {
                        timestamp: format!("{}ms", now.0),
                        urn: urn.to_owned(),
                        level: if pending == 0 {
                            "INFO".into()
                        } else {
                            "WARN".into()
                        },
                        message: format!(
                            "GcpCloudAdapter diff for {urn}: {pending} pending change(s)"
                        ),
                    }
                }
                Err(err) => RemoteLogEntry {
                    timestamp: format!("{}ms", now.0),
                    urn: urn.to_owned(),
                    level: "WARN".into(),
                    message: format!("GcpCloudAdapter diff fallback for {urn}: {err}"),
                },
            }
        } else {
            let core = self.core.as_ref().ok_or("reconciler core missing")?;
            let state_desc = core
                .node_index_by_urn(urn)
                .and_then(|idx| core.graph().node_weight(idx))
                .map_or("unknown", |n| match n.state {
                    ResourceState::Converged { .. } => "converged (0 drift)",
                    ResourceState::Poisoned { .. } => "poisoned",
                    _ => "planned (pending apply)",
                });
            let drift = usize::from(!state_desc.starts_with("converged"));
            self.last_drift_by_urn.insert(urn.to_owned(), drift);
            RemoteLogEntry {
                timestamp: format!("{}ms", now.0),
                urn: urn.to_owned(),
                level: "INFO".into(),
                message: format!("reconciler diff for {urn}: {state_desc}"),
            }
        };
        logs.push(entry.clone());
        let snap = self.build_snapshot(logs)?;
        Ok((snap, entry))
    }

    async fn handle_reconcile(
        &mut self,
        urn: &str,
        now: MonoTime,
        logs: &mut Vec<RemoteLogEntry>,
    ) -> Result<(RemoteClusterSnapshot, RemoteLogEntry), String> {
        let core = self.core.take().ok_or("reconciler core missing")?;
        let executor = match &self.gcp_adapter {
            Some(adapter) => Arc::new(CloudReconcilerExecutor::with_substrate(
                &self.project_id,
                Arc::clone(adapter),
                CloudExecMode::Apply,
            )),
            None => Arc::new(CloudReconcilerExecutor::local_convergent(&self.project_id)),
        };

        let report = match &self.wal_path {
            Some(path) => {
                let wal = JsonlFileWal::open(path).await.map_err(|e| e.to_string())?;
                run_runtime(core, wal, executor)
                    .await
                    .map_err(|e| e.to_string())?
            }
            None => run_runtime(core, MemoryWal::default(), executor)
                .await
                .map_err(|e| e.to_string())?,
        };

        let summary = report.core.summary();
        self.wal_batches_total += report.wal_batches_committed;
        self.core = Some(report.core);
        self.last_drift_by_urn.insert(urn.to_owned(), 0);

        let entry = RemoteLogEntry {
            timestamp: format!("{}ms", now.0),
            urn: urn.to_owned(),
            level: if summary.poisoned == 0 {
                "OK".into()
            } else {
                "ERR".into()
            },
            message: format!(
                "reconciler converged {}/{} nodes for {urn} ({} WAL batches)",
                summary.converged, summary.total, self.wal_batches_total
            ),
        };
        logs.push(entry.clone());
        let snap = self.build_snapshot(logs)?;
        Ok((snap, entry))
    }
}
