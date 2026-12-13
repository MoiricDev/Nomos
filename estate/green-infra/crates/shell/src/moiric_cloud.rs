//! Thin personal `moiric` topology spec helpers delegating GCP planning,
//! reconciliation, Spot Batch, and auth directly to `Nomos`'s `nomos-cloud` + `nomos-cloud-gcp`.

use crate::runtime::ProviderExecutor;
use green_reconciler::auth::GcpAuthConfig;
use green_reconciler::engine::{DomainCommand, DomainEvent};
use nomos_cloud::{
    AuthMode, CloudAuthConfig, CloudFirewallRule, CloudNodeSpec, CloudPlan, CloudResult,
    CloudSubstrate, DriftStatus, SpotBatchConfig, TopologySpec,
};
use nomos_cloud_gcp::{GcpCloudAdapter, GcpTokenProvider};
use std::sync::Arc;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

pub const DEFAULT_REGION: &str = "us-central1";
pub const DEFAULT_ZONE: &str = "us-central1-a";

/// Builds the personal pure-IPv6 `moiric` GCP [`TopologySpec`] for `nomos-cloud`.
pub fn moiric_topology_spec(project_id: &str) -> TopologySpec {
    TopologySpec {
        project_id: project_id.to_owned(),
        region: DEFAULT_REGION.to_owned(),
        network_name: "green-infra-vpc".to_owned(),
        subnet_name: "green-infra-ipv6-only".to_owned(),
        subnet_ipv6_cidr: "fd10:100::/64".to_owned(),
        nodes: vec![
            CloudNodeSpec {
                name: "node-ctrl".into(),
                zone: DEFAULT_ZONE.into(),
                machine_type: "e2-small".into(),
                ipv6_cidr: "fd10:100::1/128".into(),
                tags: vec!["node-ctrl".into(), "green-infra-mesh".into()],
                source_image: "projects/debian-cloud/global/images/family/debian-12".into(),
            },
            CloudNodeSpec {
                name: "node-vcs".into(),
                zone: DEFAULT_ZONE.into(),
                machine_type: "e2-micro".into(),
                ipv6_cidr: "fd10:100::2/128".into(),
                tags: vec!["green-infra-mesh".into()],
                source_image: "projects/debian-cloud/global/images/family/debian-12".into(),
            },
            CloudNodeSpec {
                name: "node-observability".into(),
                zone: DEFAULT_ZONE.into(),
                machine_type: "e2-small".into(),
                ipv6_cidr: "fd10:100::4/128".into(),
                tags: vec!["green-infra-mesh".into()],
                source_image: "projects/debian-cloud/global/images/family/debian-12".into(),
            },
        ],
        firewall_rules: vec![
            CloudFirewallRule {
                name: "fw-wg-ingress-ctrl".into(),
                direction: "INGRESS".into(),
                source_ranges_v6: vec!["::/0".into()],
                protocol: "udp".into(),
                ports: vec!["51820".into()],
            },
            CloudFirewallRule {
                name: "fw-intra-zone-ipv6".into(),
                direction: "INGRESS".into(),
                source_ranges_v6: vec!["fd10:100::/64".into()],
                protocol: "all".into(),
                ports: Vec::new(),
            },
        ],
    }
}

/// Builds a scale-to-zero `e2-standard-4` Spot Batch job request for `moiric` CI runs.
pub fn moiric_spot_batch_config(
    project_id: &str,
    job_id: &str,
    container_image: &str,
    commands: Vec<String>,
) -> SpotBatchConfig {
    SpotBatchConfig::e2_standard_4(
        project_id,
        DEFAULT_REGION,
        job_id,
        container_image,
        commands,
        format!("projects/{project_id}/global/networks/green-infra-vpc"),
        format!("projects/{project_id}/regions/{DEFAULT_REGION}/subnetworks/green-infra-ipv6-only"),
    )
}

/// Maps `green-reconciler` auth config into `Nomos`'s [`GcpCloudAdapter`].
pub fn build_gcp_adapter(auth: &GcpAuthConfig) -> CloudResult<GcpCloudAdapter> {
    let mode = match auth.impersonate_service_account.as_ref() {
        Some(sa) => AuthMode::ServiceAccountImpersonation {
            target_service_account: sa.clone(),
        },
        None => AuthMode::Adc,
    };
    let cloud_auth = CloudAuthConfig {
        mode,
        ..CloudAuthConfig::default()
    };
    GcpCloudAdapter::new(GcpTokenProvider::from_config(cloud_auth))
}

/// Renders a human-readable $0 read-only drift plan emitted by `nomos-cloud-gcp`.
pub fn render_cloud_plan(plan: &CloudPlan) -> String {
    let mut out = String::new();
    let mode = if plan.dry_run { "dry-run" } else { "applied" };
    out.push_str(&format!(
        "GCP live diff for project `{}` (mode={mode}, spec={}, pending={}):\n",
        plan.project_id,
        &plan.spec_digest_hex[..plan.spec_digest_hex.len().min(12)],
        plan.pending_changes()
    ));
    for item in &plan.items {
        let tag = match item.status {
            DriftStatus::Match => "MATCH ",
            DriftStatus::Create => "CREATE",
            DriftStatus::Update => "UPDATE",
        };
        out.push_str(&format!(
            "  [{tag}] {}/{} — {}\n",
            item.kind, item.name, item.detail
        ));
    }
    out
}

/// Execution mode for [`CloudReconcilerExecutor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudExecMode {
    /// Converges via `CloudSubstrate::plan_topology` (read-only) without cloud mutations.
    DryRun,
    /// Applies missing/drifted resources via `CloudSubstrate::apply_topology(spec, true)`.
    Apply,
    /// Local loopback/test mode: converges DAG state via WAL without outbound GCP HTTP calls.
    LocalConvergent,
}

/// Tier 3 [`ProviderExecutor`] bridging `green_reconciler::ReconcilerCore` onto `nomos-cloud`.
pub struct CloudReconcilerExecutor<C: CloudSubstrate + 'static = GcpCloudAdapter> {
    spec: TopologySpec,
    adapter: Option<Arc<C>>,
    mode: CloudExecMode,
    cloud_once: OnceCell<Result<CloudPlan, String>>,
}

impl CloudReconcilerExecutor<GcpCloudAdapter> {
    pub fn live(project_id: &str, adapter: GcpCloudAdapter, mode: CloudExecMode) -> Self {
        Self {
            spec: moiric_topology_spec(project_id),
            adapter: Some(Arc::new(adapter)),
            mode,
            cloud_once: OnceCell::new(),
        }
    }

    pub fn local_convergent(project_id: &str) -> Self {
        Self {
            spec: moiric_topology_spec(project_id),
            adapter: None,
            mode: CloudExecMode::LocalConvergent,
            cloud_once: OnceCell::new(),
        }
    }
}

impl<C: CloudSubstrate + 'static> CloudReconcilerExecutor<C> {
    pub fn with_substrate(project_id: &str, adapter: Arc<C>, mode: CloudExecMode) -> Self {
        Self {
            spec: moiric_topology_spec(project_id),
            adapter: Some(adapter),
            mode,
            cloud_once: OnceCell::new(),
        }
    }

    async fn ensure_cloud_converged(&self) -> Result<(), String> {
        let Some(adapter) = &self.adapter else {
            return Ok(());
        };
        if self.mode == CloudExecMode::LocalConvergent {
            return Ok(());
        }
        let res = self
            .cloud_once
            .get_or_init(|| async {
                match self.mode {
                    CloudExecMode::Apply => adapter
                        .apply_topology(&self.spec, true)
                        .await
                        .map_err(|e| e.to_string()),
                    CloudExecMode::DryRun => adapter
                        .plan_topology(&self.spec)
                        .await
                        .map_err(|e| e.to_string()),
                    CloudExecMode::LocalConvergent => unreachable!(),
                }
            })
            .await;
        res.as_ref().map(|_| ()).map_err(Clone::clone)
    }
}

impl<C: CloudSubstrate + 'static> ProviderExecutor for CloudReconcilerExecutor<C> {
    async fn execute(&self, cmd: DomainCommand, cancel: CancellationToken) -> Option<DomainEvent> {
        if cancel.is_cancelled() {
            return None;
        }
        match cmd {
            DomainCommand::ExecuteOp {
                effective_spec_hash,
                ..
            } => match self.ensure_cloud_converged().await {
                Ok(()) => Some(DomainEvent::OpSucceeded {
                    actual_checksum: effective_spec_hash,
                }),
                Err(msg) => Some(DomainEvent::OpFailed {
                    error: msg,
                    retryable: false,
                }),
            },
            DomainCommand::InspectByIdempotencyKey { .. } => {
                match self.ensure_cloud_converged().await {
                    Ok(()) => Some(DomainEvent::InspectConfirmedExists {
                        actual_checksum: [0u8; 32],
                    }),
                    Err(msg) => Some(DomainEvent::InspectTransientError { error: msg }),
                }
            }
            DomainCommand::CancelInFlight => None,
        }
    }
}
