//! First-class deployed service taxonomy for left-pane navigation and operational dashboards.

use crate::snapshot::{TargetGroup, TargetSnapshot, TargetStatus};

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum DeployedService {
    #[default]
    All,
    ControlPlane,
    FabricO11y,
    Agent,
    WireGuard,
    Ci,
    VcsStorage,
    StorageMem,
}

impl DeployedService {
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::ControlPlane,
        Self::FabricO11y,
        Self::Agent,
        Self::WireGuard,
        Self::Ci,
        Self::VcsStorage,
        Self::StorageMem,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Overview",
            Self::ControlPlane => "Control Plane",
            Self::FabricO11y => "FabricO11y",
            Self::Agent => "Agent",
            Self::WireGuard => "WireGuard",
            Self::Ci => "Spot CI",
            Self::VcsStorage => "VCS & Drive",
            Self::StorageMem => "Storage & Mem",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::ControlPlane => "CTRL",
            Self::FabricO11y => "O11Y",
            Self::Agent => "AGENT",
            Self::WireGuard => "WG0",
            Self::Ci => "CI",
            Self::VcsStorage => "VCS",
            Self::StorageMem => "STORE",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::All => "Full cluster inventory, live proof, and health across all services",
            Self::ControlPlane => "External IPv6 hub, LoadCredential= LLM broker & task lease DB",
            Self::FabricO11y => {
                "node-observability [fd10:100::4]:17440 canonical custody & PSI/drift"
            }
            Self::Agent => "Zero-trust Sans-IO agent FSM inside /usr/bin/bwrap sandbox",
            Self::WireGuard => "Encrypted IPv6 WireGuard wg0 mesh (fd10:100::/64 · MTU 1360)",
            Self::Ci => "Cloud Batch Spot e2-standard-4 scale-to-0 superseding runner",
            Self::VcsStorage => "Authoritative jj-lib WAL server & 20 TB packed Drive Zstd bundles",
            Self::StorageMem => "Host mounted filesystems and zram compressed swap pools",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "all" | "overview" => Some(Self::All),
            "ctrl" | "control" | "control-plane" => Some(Self::ControlPlane),
            "o11y" | "fabrico11y" | "observability" => Some(Self::FabricO11y),
            "agent" | "agent-harness" => Some(Self::Agent),
            "wg" | "wg0" | "wireguard" => Some(Self::WireGuard),
            "ci" | "spot-ci" => Some(Self::Ci),
            "vcs" | "drive" | "vcs-drive" => Some(Self::VcsStorage),
            "store" | "storage" | "storage-mem" => Some(Self::StorageMem),
            _ => None,
        }
    }

    pub fn matches_target(self, t: &TargetSnapshot) -> bool {
        let u = t.urn.as_str();
        match self {
            Self::All => true,
            Self::ControlPlane => {
                u.contains("node-ctrl")
                    || u.contains("ctrl-ext-ipv6")
                    || u.contains("fw-wg-ingress-ctrl")
                    || u == "gcp.api/compute.googleapis.com"
                    || u == "gcp.api/iam.googleapis.com"
                    || u == "gcp.api/iamcredentials.googleapis.com"
            }
            Self::FabricO11y => {
                u.contains("node-observability")
                    || u.contains("fabric_daemon")
                    || u.contains("spindle_custody")
                    || u.contains("fabric_server")
                    || u.contains("fabrico11y")
            }
            Self::Agent => {
                u.contains("agent-harness")
                    || u.contains("agent_slice")
                    || u.contains("agent_")
                    || u.contains("antigravity")
                    || u.contains("codex")
            }
            Self::WireGuard => {
                (t.group == TargetGroup::WireGuard && !u.contains("spindle"))
                    || u.starts_with("gcp.vpc/")
                    || u.starts_with("gcp.subnet/")
                    || u.starts_with("gcp.firewall/")
            }
            Self::Ci => u.contains("ci-runner") || u.contains("batch.googleapis.com"),
            Self::VcsStorage => {
                u.contains("node-vcs")
                    || u.starts_with("drive.store/")
                    || u.contains("drive.googleapis.com")
            }
            Self::StorageMem => u.starts_with("mnt_") || u.starts_with("zram"),
        }
    }

    pub fn available_for(targets: &[TargetSnapshot]) -> Vec<Self> {
        let mut out = vec![Self::All];
        for svc in Self::ALL.into_iter().skip(1) {
            if targets.iter().any(|t| svc.matches_target(t)) {
                out.push(svc);
            }
        }
        out
    }

    pub fn primary_urn(self, targets: &[TargetSnapshot]) -> Option<String> {
        let preferred: &[&str] = match self {
            Self::All => &["gcp.vm/node-ctrl", "fabric_daemon"],
            Self::ControlPlane => &["gcp.vm/node-ctrl"],
            Self::FabricO11y => &["gcp.vm/node-observability", "fabric_daemon"],
            Self::Agent => &[
                "gcp.vm/node-agent-harness",
                "slice_agent_slice",
                "antigravity",
            ],
            Self::WireGuard => &["wg.peer/node-ctrl"],
            Self::Ci => &["gcp.batch/node-ci-runner"],
            Self::VcsStorage => &["gcp.vm/node-vcs"],
            Self::StorageMem => &["mnt_root", "zram_swap"],
        };
        for cand in preferred {
            if let Some(hit) = targets
                .iter()
                .find(|t| t.urn == *cand || t.urn.contains(cand))
            {
                return Some(hit.urn.clone());
            }
        }
        targets
            .iter()
            .find(|t| self.matches_target(t))
            .map(|t| t.urn.clone())
    }

    pub fn health_and_cost(self, targets: &[TargetSnapshot]) -> (usize, usize, u32) {
        let mut total = 0usize;
        let mut healthy = 0usize;
        let mut cents = 0u32;
        for t in targets {
            if self.matches_target(t) {
                total += 1;
                if !matches!(t.status, TargetStatus::Drifted | TargetStatus::Poisoned) {
                    healthy += 1;
                }
                cents = cents.saturating_add(t.monthly_cents);
            }
        }
        (healthy, total, cents)
    }
}
