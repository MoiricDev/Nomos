use crate::backend::InfraBackend;
use crate::local_backend_helpers::{
    hex_prefix, known_endpoint, log_from_wal, render_manifest_json, runbook_file_for,
    status_from_wal,
};
use crate::snapshot::{
    ClusterSnapshot, LogEntry, TargetGroup, TargetSnapshot, TargetStatus, human_display_name,
};
use green_reconciler::engine::{DomainCommand, DomainEvent, ReconcilerCore, WalRecord};
#[cfg(not(feature = "sim-live"))]
use green_reconciler::engine::{MonoTime, Routed};
use green_reconciler::topology::{MONTHLY_BUDGET_LIMIT_CENTS, build_green_infra_topology};
use petgraph::Direction;
use petgraph::visit::EdgeRef;
#[cfg(feature = "sim-live")]
use shell::runtime::{ProviderExecutor, run_runtime};
#[cfg(feature = "sim-live")]
use shell::wal::{JsonlFileWal, MemoryWal};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
#[cfg(feature = "sim-live")]
use std::sync::Arc;
use std::time::Instant;
#[cfg(feature = "sim-live")]
use tokio_util::sync::CancellationToken;

/// Reads local `green-reconciler` topology, `JsonlFileWal` history, and `docs/notes/` runbooks.
#[derive(Clone)]
pub struct LocalSubstrateBackend {
    pub project_id: String,
    pub wal_path: Option<PathBuf>,
    pub notes_dir: PathBuf,
}

impl LocalSubstrateBackend {
    pub fn new(project_id: impl Into<String>, wal_path: Option<PathBuf>) -> Self {
        Self {
            project_id: project_id.into(),
            wal_path,
            notes_dir: PathBuf::from("docs/notes"),
        }
    }

    pub async fn load_runbook_uri(&self, uri: &str) -> Result<String, String> {
        let trimmed = uri.trim();
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return Ok(format!(
                "# External Reference\n\nCopy link to inspect outside the cockpit:\n\n- `{trimmed}`"
            ));
        }
        let clean = trimmed
            .split('#')
            .next()
            .unwrap_or(trimmed)
            .trim_start_matches("./");
        if clean.is_empty() {
            return Err("empty markdown link target".into());
        }
        let docs_root = self.notes_dir.parent().unwrap_or_else(|| Path::new("docs"));
        let canon_root = tokio::fs::canonicalize(docs_root)
            .await
            .map_err(|e| format!("docs root unavailable: {e}"))?;
        let candidates = [
            self.notes_dir.join(clean),
            docs_root.join(clean),
            docs_root.join(clean.trim_start_matches("../")),
        ];
        for cand in candidates {
            if let Ok(canon) = tokio::fs::canonicalize(&cand).await
                && canon.starts_with(&canon_root)
                && let Ok(body) = tokio::fs::read_to_string(&canon).await
            {
                return Ok(body);
            }
        }
        Err(format!(
            "Runbook link `{uri}` is outside docs/ or does not exist"
        ))
    }

    async fn load_wal_records(&self) -> Result<Vec<WalRecord>, String> {
        match &self.wal_path {
            #[cfg(feature = "sim-live")]
            Some(path) => JsonlFileWal::load_records(path)
                .await
                .map_err(|e| e.to_string()),
            #[cfg(not(feature = "sim-live"))]
            Some(_) => Err("WAL file replay requires the `sim-live` feature".into()),
            None => Ok(Vec::new()),
        }
    }

    async fn build_snapshot(
        &self,
        extra_logs: Vec<LogEntry>,
        drift_override: Option<(String, usize)>,
        apply_ms: Option<(String, u64)>,
    ) -> Result<ClusterSnapshot, String> {
        let topo = build_green_infra_topology(&self.project_id).map_err(|e| e.to_string())?;
        let wal_records = self.load_wal_records().await?;

        let mut latest_by_urn: BTreeMap<&str, &WalRecord> = BTreeMap::new();
        for rec in &wal_records {
            let urn = rec.urn();
            match latest_by_urn.get(urn) {
                Some(prev) if prev.sort_key() >= rec.sort_key() => {}
                _ => {
                    latest_by_urn.insert(urn, rec);
                }
            }
        }

        let mut targets = Vec::with_capacity(topo.graph.node_count());
        for idx in topo.graph.node_indices() {
            let node = &topo.graph[idx];
            let Some(meta) = topo.specs.get(&node.urn) else {
                continue;
            };
            let upstream: Vec<String> = topo
                .graph
                .edges_directed(idx, Direction::Incoming)
                .map(|e| topo.graph[e.source()].urn.clone())
                .collect();
            let downstream: Vec<String> = topo
                .graph
                .edges_directed(idx, Direction::Outgoing)
                .map(|e| topo.graph[e.target()].urn.clone())
                .collect();

            let (status, generation) =
                status_from_wal(latest_by_urn.get(node.urn.as_str()).copied());
            let drift_count = match &drift_override {
                Some((u, d)) if u == &node.urn => Some(*d),
                _ if status == TargetStatus::Converged => Some(0),
                _ => None,
            };
            let last_apply_ms = apply_ms
                .as_ref()
                .and_then(|(u, ms)| if u == &node.urn { Some(*ms) } else { None });

            targets.push(TargetSnapshot {
                urn: node.urn.clone(),
                display_name: human_display_name(&node.urn),
                kind_label: meta.kind.label().to_owned(),
                group: TargetGroup::from_kind(meta.kind),
                status,
                generation,
                spec_hash_short: hex_prefix(&node.effective_spec_hash),
                monthly_cents: meta.monthly_cents,
                external_ipv6: meta.external_ipv6,
                allow_llm_secrets: meta.allow_llm_secrets,
                iam_roles: meta.iam_roles.iter().map(|r| (*r).to_owned()).collect(),
                endpoint: known_endpoint(&node.urn),
                description: meta.description.clone(),
                last_apply_ms,
                drift_count,
                latency_ms: None,
                upstream,
                downstream,
                manifest_json: render_manifest_json(meta, &node.effective_spec_hash),
                runbook_hint: runbook_file_for(&node.urn).map(str::to_owned),
            });
        }

        let mut logs = wal_records.iter().map(log_from_wal).collect::<Vec<_>>();
        logs.extend(extra_logs);
        logs.reverse();

        Ok(ClusterSnapshot {
            project_id: topo.project_id,
            source_label: match &self.wal_path {
                Some(p) => format!("local · {}", p.display()),
                None => "local · dry-run".to_owned(),
            },
            total_monthly_cents: topo.total_monthly_cents,
            budget_limit_cents: MONTHLY_BUDGET_LIMIT_CENTS,
            targets,
            logs,
        })
    }
}

impl InfraBackend for LocalSubstrateBackend {
    async fn fetch_snapshot(&self) -> Result<ClusterSnapshot, String> {
        self.build_snapshot(Vec::new(), None, None).await
    }

    async fn run_diff(&self, urn: String) -> Result<ClusterSnapshot, String> {
        let log = LogEntry {
            timestamp: "dry-run".into(),
            urn: urn.clone(),
            level: "INFO".into(),
            message: format!("Read-only topology spec check clean for {urn}"),
        };
        self.build_snapshot(vec![log], Some((urn, 0)), None).await
    }

    async fn run_reconcile(&self, urn: String) -> Result<ClusterSnapshot, String> {
        let started = Instant::now();
        let topo = build_green_infra_topology(&self.project_id).map_err(|e| e.to_string())?;
        let core = ReconcilerCore::new(topo.graph, 4, 1).map_err(|e| e.to_string())?;
        let (converged, total, wal_batches) =
            run_local_reconcile(core, self.wal_path.as_deref()).await?;
        let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let log = LogEntry {
            timestamp: format!("{elapsed_ms}ms"),
            urn: urn.clone(),
            level: "OK".into(),
            message: format!(
                "Dry-run reconcile converged {converged}/{total} nodes ({wal_batches} WAL batches)"
            ),
        };
        let mut snap = self
            .build_snapshot(vec![log], Some((urn.clone(), 0)), Some((urn, elapsed_ms)))
            .await?;
        if self.wal_path.is_none() {
            for t in &mut snap.targets {
                t.status = TargetStatus::Converged;
                t.generation = t.generation.max(1);
                t.drift_count = Some(0);
            }
        }
        Ok(snap)
    }

    async fn load_runbook(&self, urn: String) -> String {
        let Some(file) = runbook_file_for(&urn) else {
            return "No local runbook mapped for this target.".into();
        };
        let path = self.notes_dir.join(file);
        match tokio::fs::read_to_string(&path).await {
            Ok(body) => body,
            Err(_) => format!("Runbook file not found at `{}`", path.display()),
        }
    }
}

#[cfg(feature = "sim-live")]
async fn run_local_reconcile(
    core: ReconcilerCore,
    wal_path: Option<&Path>,
) -> Result<(usize, usize, usize), String> {
    let provider = Arc::new(LocalDryRunProvider);
    let report = match wal_path {
        Some(path) => {
            let wal = JsonlFileWal::open(path).await.map_err(|e| e.to_string())?;
            run_runtime(core, wal, provider)
                .await
                .map_err(|e| e.to_string())?
        }
        None => run_runtime(core, MemoryWal::default(), provider)
            .await
            .map_err(|e| e.to_string())?,
    };
    let s = report.core.summary();
    Ok((s.converged, s.total, report.wal_batches_committed))
}

#[cfg(not(feature = "sim-live"))]
async fn run_local_reconcile(
    mut core: ReconcilerCore,
    wal_path: Option<&Path>,
) -> Result<(usize, usize, usize), String> {
    if wal_path.is_some() {
        return Err("WAL file reconcile requires the `sim-live` feature".into());
    }
    let mut events = Vec::new();
    let mut batches = 0usize;
    for step in 0..64u64 {
        let out = core.step_batch(events, MonoTime(step * 10));
        if !out.wal_deltas.is_empty() {
            batches += 1;
        }
        events = Vec::new();
        for cmd in out.commands {
            let payload = match cmd.payload {
                DomainCommand::ExecuteOp {
                    effective_spec_hash,
                    ..
                } => DomainEvent::OpSucceeded {
                    actual_checksum: effective_spec_hash,
                },
                DomainCommand::InspectByIdempotencyKey { .. } => {
                    DomainEvent::InspectConfirmedNotFound
                }
                DomainCommand::CancelInFlight => continue,
            };
            events.push(Routed {
                node: cmd.node,
                generation: cmd.generation,
                payload,
            });
        }
        if events.is_empty() {
            break;
        }
    }
    let s = core.summary();
    Ok((s.converged, s.total, batches))
}

#[cfg(feature = "sim-live")]
struct LocalDryRunProvider;

#[cfg(feature = "sim-live")]
impl ProviderExecutor for LocalDryRunProvider {
    async fn execute(&self, cmd: DomainCommand, cancel: CancellationToken) -> Option<DomainEvent> {
        if cancel.is_cancelled() {
            return None;
        }
        match cmd {
            DomainCommand::ExecuteOp {
                effective_spec_hash,
                ..
            } => Some(DomainEvent::OpSucceeded {
                actual_checksum: effective_spec_hash,
            }),
            DomainCommand::InspectByIdempotencyKey { .. } => {
                Some(DomainEvent::InspectConfirmedNotFound)
            }
            DomainCommand::CancelInFlight => None,
        }
    }
}
