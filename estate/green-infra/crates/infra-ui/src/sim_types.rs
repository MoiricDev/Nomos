use crate::sim_live::LiveProbeReport;
use crate::snapshot::{
    ClusterSnapshot, LogEntry, TargetGroup, TargetSnapshot, TargetStatus, human_display_name,
};
use green_reconciler::NodeIndex;
use green_reconciler::engine::{ReconcilerCore, ResourceState};
use green_reconciler::topology::{MONTHLY_BUDGET_LIMIT_CENTS, ResourceMeta};
use petgraph::Direction;
use petgraph::visit::EdgeRef;
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PulseKind {
    Converge,
    Traffic,
    DriftWave,
    Recover,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EdgePulse {
    pub from_urn: String,
    pub to_urn: String,
    pub progress: f32,
    pub kind: PulseKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveProofStats {
    pub probes_run: u64,
    pub last_rtt_ms: Option<u64>,
    pub packed_blobs: u64,
    pub bundles_uploaded: u64,
    pub spot_jobs_superseded: u64,
    pub bwrap_verified: bool,
    pub lease_401_verified: bool,
    pub drive_list_calls: usize,
    pub obs_records_ingested: u64,
    pub obs_canonical_lag: u64,
    pub obs_origins: usize,
}

impl LiveProofStats {
    pub fn record_report(&mut self, report: &LiveProbeReport) {
        self.probes_run = self.probes_run.saturating_add(1);
        self.last_rtt_ms = Some(report.rtt_ms);
        self.packed_blobs = self.packed_blobs.saturating_add(report.packed_blobs);
        self.bundles_uploaded = self
            .bundles_uploaded
            .saturating_add(report.bundles_uploaded);
        self.spot_jobs_superseded = self
            .spot_jobs_superseded
            .saturating_add(report.spot_superseded);
        self.bwrap_verified = report.bwrap_ok;
        self.lease_401_verified = report.lease_401_ok;
        self.drive_list_calls = report.drive_list_calls;
        self.obs_records_ingested = report.obs_records_ingested;
        self.obs_canonical_lag = report.obs_canonical_lag;
        self.obs_origins = report.obs_origins;
    }
}

pub(crate) fn spawn_edges(
    core: &ReconcilerCore,
    node: NodeIndex,
    dir: Direction,
    kind: PulseKind,
    pulses: &mut Vec<EdgePulse>,
) {
    let g = core.graph();
    for edge in g.edges_directed(node, dir) {
        let (a, b) = match dir {
            Direction::Incoming => (&g[edge.source()].urn, &g[node].urn),
            Direction::Outgoing => (&g[node].urn, &g[edge.target()].urn),
        };
        pulses.push(EdgePulse {
            from_urn: a.clone(),
            to_urn: b.clone(),
            progress: 0.0,
            kind,
        });
    }
}

pub(crate) fn spawn_cascade(
    core: &ReconcilerCore,
    root: NodeIndex,
    kind: PulseKind,
    pulses: &mut Vec<EdgePulse>,
) {
    let g = core.graph();
    let mut queue = VecDeque::from([root]);
    let mut seen = Vec::new();
    while let Some(u) = queue.pop_front() {
        if seen.contains(&u) {
            continue;
        }
        seen.push(u);
        for e in g.edges_directed(u, Direction::Outgoing) {
            pulses.push(EdgePulse {
                from_urn: g[u].urn.clone(),
                to_urn: g[e.target()].urn.clone(),
                progress: 0.0,
                kind,
            });
            queue.push_back(e.target());
        }
    }
}

pub(crate) struct SimSnapshotCtx<'a> {
    pub project_id: &'a str,
    pub total_monthly_cents: u32,
    pub wal_fsyncs: usize,
    pub core: &'a ReconcilerCore,
    pub specs: &'a BTreeMap<String, ResourceMeta>,
    pub node_rtts: &'a BTreeMap<String, u64>,
    pub node_apply_ms: &'a BTreeMap<String, u64>,
    pub logs: &'a [LogEntry],
}

pub(crate) fn build_sim_snapshot(ctx: SimSnapshotCtx<'_>) -> ClusterSnapshot {
    let g = ctx.core.graph();
    let mut targets = Vec::with_capacity(g.node_count());
    for idx in g.node_indices() {
        let node = &g[idx];
        let Some(meta) = ctx.specs.get(&node.urn) else {
            continue;
        };
        let status = status_for_state(&node.state);
        let hash_short = format!(
            "{:02x}{:02x}{:02x}{:02x}",
            node.effective_spec_hash[0],
            node.effective_spec_hash[1],
            node.effective_spec_hash[2],
            node.effective_spec_hash[3]
        );
        targets.push(TargetSnapshot {
            urn: node.urn.clone(),
            display_name: human_display_name(&node.urn),
            kind_label: meta.kind.label().to_owned(),
            group: TargetGroup::from_kind(meta.kind),
            status,
            generation: node.generation.0,
            spec_hash_short: hash_short,
            monthly_cents: meta.monthly_cents,
            external_ipv6: meta.external_ipv6,
            allow_llm_secrets: meta.allow_llm_secrets,
            iam_roles: meta.iam_roles.iter().map(|r| (*r).to_owned()).collect(),
            endpoint: known_sim_endpoint(&node.urn),
            description: meta.description.clone(),
            last_apply_ms: ctx.node_apply_ms.get(&node.urn).copied(),
            drift_count: match status { TargetStatus::Converged => Some(0), TargetStatus::Drifted | TargetStatus::Poisoned => Some(1), _ => None },
            latency_ms: ctx.node_rtts.get(&node.urn).copied(),
            upstream: g.edges_directed(idx, Direction::Incoming).map(|e| g[e.source()].urn.clone()).collect(),
            downstream: g.edges_directed(idx, Direction::Outgoing).map(|e| g[e.target()].urn.clone()).collect(),
            manifest_json: serde_json::to_string_pretty(&serde_json::json!({
                "urn": meta.urn, "kind": meta.kind.label(), "state": status.label(), "generation": node.generation.0, "monthly_cents": meta.monthly_cents
            })).unwrap_or_else(|_| "{}".into()),
            runbook_hint: None,
        });
    }
    let s = ctx.core.summary();
    ClusterSnapshot {
        project_id: ctx.project_id.to_owned(),
        source_label: format!(
            "sim · {}/{} converged · {} fsyncs",
            s.converged, s.total, ctx.wal_fsyncs
        ),
        total_monthly_cents: ctx.total_monthly_cents,
        budget_limit_cents: MONTHLY_BUDGET_LIMIT_CENTS,
        targets,
        logs: ctx.logs.iter().rev().cloned().collect(),
    }
}

fn status_for_state(state: &ResourceState) -> TargetStatus {
    match state {
        ResourceState::Converged { .. } => TargetStatus::Converged,
        ResourceState::Blocked | ResourceState::Runnable { .. } => TargetStatus::Planned,
        ResourceState::InFlight { .. } | ResourceState::SuspectInspecting { .. } => {
            TargetStatus::InFlight
        }
        ResourceState::Backoff { .. }
        | ResourceState::Suspect { .. }
        | ResourceState::SuspectBackoff { .. } => TargetStatus::Drifted,
        ResourceState::Poisoned { .. } => TargetStatus::Poisoned,
    }
}

fn known_sim_endpoint(urn: &str) -> Option<String> {
    match urn {
        "gcp.vm/node-ctrl" | "wg.peer/node-ctrl" => Some("[fd10:100::1]:51820".into()),
        "gcp.vm/node-vcs" | "wg.peer/node-vcs" => Some("[fd10:100::2]:51820".into()),
        "gcp.vm/node-agent-harness" | "wg.peer/node-agent-harness" => {
            Some("[fd10:100::3]:51820".into())
        }
        "gcp.vm/node-observability" | "wg.peer/node-observability" => {
            Some("[fd10:100::4]:17440".into())
        }
        "wg.peer/node-cockpit" => Some("[fd10:100::20]:51820".into()),
        _ => None,
    }
}

pub(crate) fn pick_drift_target(core: &ReconcilerCore, preferred_urn: &str) -> Option<NodeIndex> {
    let g = core.graph();
    if let Some(idx) = core.node_index_by_urn(preferred_urn)
        && matches!(g[idx].state, ResourceState::Converged { .. })
    {
        return Some(idx);
    }
    g.node_indices()
        .filter(|&i| matches!(g[i].state, ResourceState::Converged { .. }))
        .max_by_key(|&i| g.edges_directed(i, Direction::Outgoing).count())
}
