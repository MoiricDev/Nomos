pub mod invariants;
pub mod render;

use crate::types::{EdgeKind, ResourceNode};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use petgraph::stable_graph::{NodeIndex, StableDiGraph};
use thiserror::Error;

pub use invariants::{
    MONTHLY_BUDGET_LIMIT_CENTS, TopologyInvariantError, verify_topology_invariants,
};
pub use render::{render_dot, render_plan};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    EnabledApi,
    VpcNetwork,
    Ipv6Subnet,
    StaticIpv6Address,
    FirewallRule,
    ServiceAccount,
    PersistentDisk,
    ComputeInstance,
    BatchJobTemplate,
    DriveBucketFolder,
    WireGuardPeer,
}

impl ResourceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::EnabledApi => "EnabledApi",
            Self::VpcNetwork => "VpcNetwork",
            Self::Ipv6Subnet => "Ipv6Subnet",
            Self::StaticIpv6Address => "StaticIpv6Address",
            Self::FirewallRule => "FirewallRule",
            Self::ServiceAccount => "ServiceAccount",
            Self::PersistentDisk => "PersistentDisk",
            Self::ComputeInstance => "ComputeInstance",
            Self::BatchJobTemplate => "BatchJobTemplate",
            Self::DriveBucketFolder => "DriveBucketFolder",
            Self::WireGuardPeer => "WireGuardPeer",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceMeta {
    pub urn: String,
    pub kind: ResourceKind,
    pub monthly_cents: u32,
    pub external_ipv6: bool,
    pub allow_llm_secrets: bool,
    pub iam_roles: Vec<&'static str>,
    pub description: String,
}

#[derive(Debug, Clone)]
pub struct ClusterTopology {
    pub project_id: String,
    pub graph: StableDiGraph<ResourceNode, EdgeKind>,
    pub specs: BTreeMap<String, ResourceMeta>,
    pub total_monthly_cents: u32,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TopologyError {
    #[error("project_id must not be empty or contain whitespace")]
    InvalidProjectId,

    #[error("topology invariant failed: {0}")]
    Invariant(#[from] TopologyInvariantError),
}

/// Builds and invariant-checks the Pure-IPv6 `green-infra` cluster topology for `project_id`.
pub fn build_green_infra_topology(project_id: &str) -> Result<ClusterTopology, TopologyError> {
    let project = project_id.trim();
    if project.is_empty() || project.chars().any(char::is_whitespace) {
        return Err(TopologyError::InvalidProjectId);
    }

    let mut b = TopologyBuilder::new(project);
    let api_compute = b.api("gcp.api/compute.googleapis.com", "Compute Engine API");
    let api_iam = b.api("gcp.api/iam.googleapis.com", "IAM API");
    let api_iamcreds = b.api(
        "gcp.api/iamcredentials.googleapis.com",
        "IAM Credentials API",
    );
    let api_batch = b.api("gcp.api/batch.googleapis.com", "Cloud Batch API");
    let api_drive = b.api(
        "gcp.api/drive.googleapis.com",
        "Google Drive API (drive.file)",
    );

    let vpc = b.add(
        "gcp.vpc/green-infra-vpc",
        ResourceKind::VpcNetwork,
        0,
        false,
        false,
        vec![],
        "Custom-mode VPC (ULA IPv6 fd20::/48)",
    );
    b.edge(api_compute, vpc, EdgeKind::HardDependency);

    let subnet = b.add(
        "gcp.subnet/us-central1-a/ipv6-only",
        ResourceKind::Ipv6Subnet,
        0,
        false,
        false,
        vec![],
        "IPV6_ONLY external subnet for node-ctrl in us-central1-a",
    );
    b.edge(vpc, subnet, EdgeKind::OutputBinding);

    let subnet_internal = b.add(
        "gcp.subnet/us-central1-a/ipv6-internal",
        ResourceKind::Ipv6Subnet,
        0,
        false,
        false,
        vec![],
        "IPV6_ONLY internal ULA subnet for internal VMs in us-central1-a",
    );
    b.edge(vpc, subnet_internal, EdgeKind::OutputBinding);

    let ctrl_ext_ipv6 = b.add(
        "gcp.address/ctrl-ext-ipv6",
        ResourceKind::StaticIpv6Address,
        0,
        false,
        false,
        vec![],
        "Static external IPv6 ($0.00/mo)",
    );
    b.edges(
        ctrl_ext_ipv6,
        &[
            (api_compute, EdgeKind::HardDependency),
            (subnet, EdgeKind::OutputBinding),
        ],
    );

    let fw_wg = b.add(
        "gcp.firewall/fw-wg-ingress-ctrl",
        ResourceKind::FirewallRule,
        0,
        false,
        false,
        vec![],
        "UDP WireGuard ingress strictly targeting node-ctrl",
    );
    b.edges(
        fw_wg,
        &[
            (vpc, EdgeKind::HardDependency),
            (ctrl_ext_ipv6, EdgeKind::OutputBinding),
        ],
    );

    let fw_intra = b.add(
        "gcp.firewall/fw-intra-zone-ipv6",
        ResourceKind::FirewallRule,
        0,
        false,
        false,
        vec![],
        "Intra-zone VPC IPv6 traffic between cluster nodes",
    );
    b.edges(
        fw_intra,
        &[
            (vpc, EdgeKind::HardDependency),
            (subnet, EdgeKind::OutputBinding),
            (subnet_internal, EdgeKind::OutputBinding),
        ],
    );

    let sa_ctrl = b.add(
        "gcp.sa/sa-node-ctrl",
        ResourceKind::ServiceAccount,
        0,
        false,
        false,
        vec!["roles/batch.jobsEditor", "roles/logging.logWriter"],
        "Control plane SA",
    );
    b.edges(
        sa_ctrl,
        &[
            (api_iam, EdgeKind::HardDependency),
            (api_iamcreds, EdgeKind::HardDependency),
        ],
    );

    let sa_vcs = b.add(
        "gcp.sa/sa-node-vcs",
        ResourceKind::ServiceAccount,
        0,
        false,
        false,
        vec![],
        "VCS storage SA",
    );
    b.edge(api_iam, sa_vcs, EdgeKind::HardDependency);

    let sa_ci = b.add(
        "gcp.sa/sa-ci-runner",
        ResourceKind::ServiceAccount,
        0,
        false,
        false,
        vec![],
        "Ephemeral Spot CI runner SA",
    );
    b.edge(api_iam, sa_ci, EdgeKind::HardDependency);

    let vcs_disk = b.add(
        "gcp.disk/disk-node-vcs-20g",
        ResourceKind::PersistentDisk,
        200,
        false,
        false,
        vec![],
        "20 GB pd-balanced SSD for SQLite WAL ($2.00/mo)",
    );
    b.edge(api_compute, vcs_disk, EdgeKind::HardDependency);

    let node_ctrl = b.add(
        "gcp.vm/node-ctrl",
        ResourceKind::ComputeInstance,
        1223,
        true,
        true,
        vec![],
        "e2-small WireGuard hub + LLM lease broker + Spot CI ($12.23/mo)",
    );
    b.edges(
        node_ctrl,
        &[
            (subnet, EdgeKind::OutputBinding),
            (ctrl_ext_ipv6, EdgeKind::OutputBinding),
            (fw_wg, EdgeKind::HardDependency),
            (fw_intra, EdgeKind::HardDependency),
            (sa_ctrl, EdgeKind::OutputBinding),
        ],
    );

    let sa_obs = b.add(
        "gcp.sa/sa-node-observability",
        ResourceKind::ServiceAccount,
        0,
        false,
        false,
        vec![],
        "Observability server SA (zero broad IAM roles)",
    );
    b.edge(api_iam, sa_obs, EdgeKind::HardDependency);

    let obs_disk = b.add(
        "gcp.disk/disk-node-observability-30g",
        ResourceKind::PersistentDisk,
        300,
        false,
        false,
        vec![],
        "30 GB pd-balanced SSD for FabricO11y redb/Parquet custody ($3.00/mo)",
    );
    b.edge(api_compute, obs_disk, EdgeKind::HardDependency);

    let node_obs = b.add(
        "gcp.vm/node-observability",
        ResourceKind::ComputeInstance,
        1223,
        false,
        false,
        vec![],
        "e2-small FabricO11y server + spindle canonical receiver ($12.23/mo)",
    );
    b.edges(
        node_obs,
        &[
            (subnet_internal, EdgeKind::OutputBinding),
            (fw_intra, EdgeKind::HardDependency),
            (sa_obs, EdgeKind::OutputBinding),
            (obs_disk, EdgeKind::OutputBinding),
        ],
    );

    let node_vcs = b.add(
        "gcp.vm/node-vcs",
        ResourceKind::ComputeInstance,
        611,
        false,
        false,
        vec![],
        "e2-micro authoritative jj-lib server + SQLite WAL ($6.11/mo)",
    );
    b.edges(
        node_vcs,
        &[
            (subnet_internal, EdgeKind::OutputBinding),
            (fw_intra, EdgeKind::HardDependency),
            (sa_vcs, EdgeKind::OutputBinding),
            (vcs_disk, EdgeKind::OutputBinding),
        ],
    );

    let ci_runner = b.add(
        "gcp.batch/node-ci-runner",
        ResourceKind::BatchJobTemplate,
        60,
        false,
        false,
        vec![],
        "Cloud Batch Spot e2-standard-4 scale-to-0 (~$0.60/mo)",
    );
    b.edges(
        ci_runner,
        &[
            (api_batch, EdgeKind::HardDependency),
            (subnet_internal, EdgeKind::OutputBinding),
            (sa_ci, EdgeKind::OutputBinding),
        ],
    );

    let drive_store = b.add(
        "drive.store/green-infra-packed",
        ResourceKind::DriveBucketFolder,
        0,
        false,
        false,
        vec![],
        "20 TB Google Drive packed Zstd bundles & LTX ($0.00/mo)",
    );
    b.edge(api_drive, drive_store, EdgeKind::HardDependency);

    let wg_ctrl = b.add(
        "wg.peer/node-ctrl",
        ResourceKind::WireGuardPeer,
        0,
        false,
        false,
        vec![],
        "wg0 hub fd10:100::1 (MTU 1360)",
    );
    b.edges(
        wg_ctrl,
        &[
            (node_ctrl, EdgeKind::OutputBinding),
            (ctrl_ext_ipv6, EdgeKind::OutputBinding),
        ],
    );

    let wg_vcs = b.add(
        "wg.peer/node-vcs",
        ResourceKind::WireGuardPeer,
        0,
        false,
        false,
        vec![],
        "wg0 fd10:100::2 -> Drive packed store",
    );
    b.edges(
        wg_vcs,
        &[
            (node_vcs, EdgeKind::OutputBinding),
            (wg_ctrl, EdgeKind::OutputBinding),
            (drive_store, EdgeKind::HardDependency),
        ],
    );

    let wg_cockpit = b.add(
        "wg.peer/node-cockpit",
        ResourceKind::WireGuardPeer,
        0,
        false,
        false,
        vec![],
        "wg0 fd10:100::20 (ephemeral laptop cockpit)",
    );
    b.edge(wg_ctrl, wg_cockpit, EdgeKind::OutputBinding);

    let wg_obs = b.add(
        "wg.peer/node-observability",
        ResourceKind::WireGuardPeer,
        0,
        false,
        false,
        vec![],
        "wg0 fd10:100::4 -> FabricO11y canonical receiver :17440",
    );
    b.edges(
        wg_obs,
        &[
            (node_obs, EdgeKind::OutputBinding),
            (wg_ctrl, EdgeKind::OutputBinding),
        ],
    );

    let topology = b.finish();
    verify_topology_invariants(&topology)?;
    Ok(topology)
}

struct TopologyBuilder {
    project_id: String,
    graph: StableDiGraph<ResourceNode, EdgeKind>,
    specs: BTreeMap<String, ResourceMeta>,
    total_monthly_cents: u32,
}

impl TopologyBuilder {
    fn new(project_id: &str) -> Self {
        Self {
            project_id: String::from(project_id),
            graph: StableDiGraph::new(),
            specs: BTreeMap::new(),
            total_monthly_cents: 0,
        }
    }

    fn api(&mut self, urn: &str, desc: &str) -> NodeIndex {
        self.add(urn, ResourceKind::EnabledApi, 0, false, false, vec![], desc)
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        urn: &str,
        kind: ResourceKind,
        monthly_cents: u32,
        external_ipv6: bool,
        allow_llm_secrets: bool,
        iam_roles: Vec<&'static str>,
        description: &str,
    ) -> NodeIndex {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"green-infra.spec.v1");
        hasher.update(self.project_id.as_bytes());
        hasher.update(urn.as_bytes());
        hasher.update(kind.label().as_bytes());
        hasher.update(&monthly_cents.to_le_bytes());
        hasher.update(&[u8::from(external_ipv6), u8::from(allow_llm_secrets)]);
        for role in &iam_roles {
            hasher.update(role.as_bytes());
        }
        hasher.update(description.as_bytes());

        let idx = self
            .graph
            .add_node(ResourceNode::new(urn, *hasher.finalize().as_bytes()));
        self.total_monthly_cents = self.total_monthly_cents.saturating_add(monthly_cents);
        self.specs.insert(
            String::from(urn),
            ResourceMeta {
                urn: String::from(urn),
                kind,
                monthly_cents,
                external_ipv6,
                allow_llm_secrets,
                iam_roles,
                description: format!("{description} ({})", self.project_id),
            },
        );
        idx
    }

    fn edge(&mut self, from: NodeIndex, to: NodeIndex, kind: EdgeKind) {
        self.graph.add_edge(from, to, kind);
    }

    fn edges(&mut self, to: NodeIndex, parents: &[(NodeIndex, EdgeKind)]) {
        for &(from, kind) in parents {
            self.graph.add_edge(from, to, kind);
        }
    }

    fn finish(self) -> ClusterTopology {
        ClusterTopology {
            project_id: self.project_id,
            graph: self.graph,
            specs: self.specs,
            total_monthly_cents: self.total_monthly_cents,
        }
    }
}
