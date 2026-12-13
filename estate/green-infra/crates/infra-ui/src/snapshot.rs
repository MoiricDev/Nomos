use green_reconciler::topology::ResourceKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetStatus {
    Planned,
    Converged,
    InFlight,
    Drifted,
    Poisoned,
}

impl TargetStatus {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Converged => "*",
            Self::Planned => "o",
            Self::InFlight => "~",
            Self::Drifted | Self::Poisoned => "!",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Planned => "Planned",
            Self::Converged => "Converged",
            Self::InFlight => "Reconciling",
            Self::Drifted => "Drifted",
            Self::Poisoned => "Poisoned",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetGroup {
    All,
    Compute,
    Network,
    Storage,
    WireGuard,
    Iam,
    Apis,
}

impl TargetGroup {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Compute,
        Self::Network,
        Self::Storage,
        Self::WireGuard,
        Self::Iam,
        Self::Apis,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Compute => "compute",
            Self::Network => "network",
            Self::Storage => "storage",
            Self::WireGuard => "wireguard",
            Self::Iam => "iam",
            Self::Apis => "apis",
        }
    }

    pub fn from_kind(kind: ResourceKind) -> Self {
        match kind {
            ResourceKind::ComputeInstance | ResourceKind::BatchJobTemplate => Self::Compute,
            ResourceKind::VpcNetwork
            | ResourceKind::Ipv6Subnet
            | ResourceKind::StaticIpv6Address
            | ResourceKind::FirewallRule => Self::Network,
            ResourceKind::PersistentDisk | ResourceKind::DriveBucketFolder => Self::Storage,
            ResourceKind::WireGuardPeer => Self::WireGuard,
            ResourceKind::ServiceAccount => Self::Iam,
            ResourceKind::EnabledApi => Self::Apis,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetSnapshot {
    pub urn: String,
    pub display_name: String,
    pub kind_label: String,
    pub group: TargetGroup,
    pub status: TargetStatus,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub urn: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterSnapshot {
    pub project_id: String,
    pub source_label: String,
    pub total_monthly_cents: u32,
    pub budget_limit_cents: u32,
    pub targets: Vec<TargetSnapshot>,
    pub logs: Vec<LogEntry>,
}

pub fn human_display_name(urn: &str) -> String {
    if let Some(rest) = urn.strip_prefix("wg.peer/") {
        format!("wg:{rest}")
    } else if urn == "gcp.api/iamcredentials.googleapis.com" {
        "api:iamcreds".to_owned()
    } else if let Some(rest) = urn.strip_prefix("gcp.api/") {
        format!(
            "api:{}",
            rest.strip_suffix(".googleapis.com").unwrap_or(rest)
        )
    } else if let Some(rest) = urn.strip_prefix("gcp.firewall/fw-") {
        format!("fw:{rest}")
    } else {
        urn.rsplit('/').next().unwrap_or(urn).to_owned()
    }
}

pub fn format_cents(cents: u32) -> String {
    format!("${}.{:02}/mo", cents / 100, cents % 100)
}

pub fn format_opt_ms(ms: Option<u64>) -> String {
    match ms {
        Some(v) => format!("{v} ms"),
        None => "—".to_owned(),
    }
}

pub fn format_opt_drift(drift: Option<usize>) -> String {
    match drift {
        Some(0) => "0 resources".to_owned(),
        Some(1) => "1 resource".to_owned(),
        Some(n) => format!("{n} resources"),
        None => "—".to_owned(),
    }
}
