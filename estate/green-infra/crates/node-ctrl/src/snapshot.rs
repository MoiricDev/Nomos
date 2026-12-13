use green_reconciler::engine::{ReconcilerCore, ResourceState};
use green_reconciler::topology::{
    MONTHLY_BUDGET_LIMIT_CENTS, ResourceKind, ResourceMeta, build_green_infra_topology,
};
use petgraph::Direction;
use petgraph::visit::EdgeRef;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteTarget {
    pub urn: String,
    pub display_name: String,
    pub kind_label: String,
    pub group: String,
    pub status: String,
    pub generation: u64,
    pub spec_hash_short: String,
    pub monthly_cents: u32,
    pub external_ipv6: bool,
    pub allow_llm_secrets: bool,
    pub iam_roles: Vec<String>,
    pub endpoint: Option<String>,
    pub description: String,
    pub last_apply_ms: Option<u64>,
    pub drift_count: Option<usize>,
    pub latency_ms: Option<u64>,
    pub upstream: Vec<String>,
    pub downstream: Vec<String>,
    pub manifest_json: String,
    pub runbook_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteLogEntry {
    pub timestamp: String,
    pub urn: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteClusterSnapshot {
    pub project_id: String,
    pub source_label: String,
    pub total_monthly_cents: u32,
    pub budget_limit_cents: u32,
    pub targets: Vec<RemoteTarget>,
    pub logs: Vec<RemoteLogEntry>,
}

/// Builds a wire-compatible `ClusterSnapshot` directly from a live [`ReconcilerCore`].
pub fn build_snapshot_from_core(
    project_id: &str,
    total_monthly_cents: u32,
    specs: &BTreeMap<String, ResourceMeta>,
    core: &ReconcilerCore,
    drift_by_urn: &BTreeMap<String, usize>,
    logs: &[RemoteLogEntry],
) -> RemoteClusterSnapshot {
    let graph = core.graph();
    let mut targets = Vec::with_capacity(graph.node_count());
    for idx in graph.node_indices() {
        let node = &graph[idx];
        let Some(meta) = specs.get(&node.urn) else {
            continue;
        };
        let upstream = graph
            .edges_directed(idx, Direction::Incoming)
            .map(|e| graph[e.source()].urn.clone())
            .collect();
        let downstream = graph
            .edges_directed(idx, Direction::Outgoing)
            .map(|e| graph[e.target()].urn.clone())
            .collect();
        let hash_short = format!(
            "{:02x}{:02x}{:02x}{:02x}",
            node.effective_spec_hash[0],
            node.effective_spec_hash[1],
            node.effective_spec_hash[2],
            node.effective_spec_hash[3]
        );
        let status = match &node.state {
            ResourceState::Converged { .. } => "Converged",
            ResourceState::InFlight { .. }
            | ResourceState::Suspect { .. }
            | ResourceState::SuspectInspecting { .. } => "InFlight",
            ResourceState::Backoff { .. } | ResourceState::SuspectBackoff { .. } => "Drifted",
            ResourceState::Poisoned { .. } => "Poisoned",
            ResourceState::Blocked | ResourceState::Runnable { .. } => "Planned",
        };
        let drift_count = drift_by_urn
            .get(&node.urn)
            .copied()
            .or_else(|| matches!(node.state, ResourceState::Converged { .. }).then_some(0));
        targets.push(RemoteTarget {
            urn: node.urn.clone(),
            display_name: node.urn.rsplit('/').next().unwrap_or(&node.urn).to_owned(),
            kind_label: meta.kind.label().to_owned(),
            group: group_variant_name(meta.kind).to_owned(),
            status: status.to_owned(),
            generation: node.generation.0,
            spec_hash_short: hash_short.clone(),
            monthly_cents: meta.monthly_cents,
            external_ipv6: meta.external_ipv6,
            allow_llm_secrets: meta.allow_llm_secrets,
            iam_roles: meta.iam_roles.iter().map(|r| (*r).to_owned()).collect(),
            endpoint: match node.urn.as_str() {
                "gcp.vm/node-ctrl" | "wg.peer/node-ctrl" => Some("[fd10:100::1]:51820".into()),
                "gcp.vm/node-vcs" | "wg.peer/node-vcs" => Some("[fd10:100::2]:51820".into()),
                "gcp.vm/node-agent-harness" | "wg.peer/node-agent-harness" => {
                    Some("[fd10:100::3]:51820".into())
                }
                "gcp.vm/node-observability" | "wg.peer/node-observability" => {
                    Some("[fd10:100::4]:17440".into())
                }
                _ => None,
            },
            description: meta.description.clone(),
            last_apply_ms: None,
            drift_count,
            latency_ms: None,
            upstream,
            downstream,
            manifest_json: manifest_json(meta, &hash_short),
            runbook_hint: None,
        });
    }
    RemoteClusterSnapshot {
        project_id: project_id.to_owned(),
        source_label: "node-ctrl".into(),
        total_monthly_cents,
        budget_limit_cents: MONTHLY_BUDGET_LIMIT_CENTS,
        targets,
        logs: logs.to_vec(),
    }
}

/// Convenience helper constructing an initial planned snapshot when no actor is running.
pub fn build_remote_snapshot(
    project_id: &str,
    logs: &[RemoteLogEntry],
) -> Result<RemoteClusterSnapshot, String> {
    let topo = build_green_infra_topology(project_id).map_err(|e| e.to_string())?;
    let total = topo.total_monthly_cents;
    let specs = topo.specs;
    let core = ReconcilerCore::new(topo.graph, 4, 1).map_err(|e| e.to_string())?;
    Ok(build_snapshot_from_core(
        project_id,
        total,
        &specs,
        &core,
        &BTreeMap::new(),
        logs,
    ))
}

fn group_variant_name(kind: ResourceKind) -> &'static str {
    match kind {
        ResourceKind::ComputeInstance | ResourceKind::BatchJobTemplate => "Compute",
        ResourceKind::VpcNetwork
        | ResourceKind::Ipv6Subnet
        | ResourceKind::StaticIpv6Address
        | ResourceKind::FirewallRule => "Network",
        ResourceKind::PersistentDisk | ResourceKind::DriveBucketFolder => "Storage",
        ResourceKind::WireGuardPeer => "WireGuard",
        ResourceKind::ServiceAccount => "Iam",
        ResourceKind::EnabledApi => "Apis",
    }
}

fn manifest_json(meta: &ResourceMeta, hash_short: &str) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "urn": meta.urn,
        "kind": meta.kind.label(),
        "monthly_cents": meta.monthly_cents,
        "effective_spec_hash": hash_short,
    }))
    .unwrap_or_else(|_| "{}".into())
}
