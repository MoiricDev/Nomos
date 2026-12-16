//! Config-driven cloud topology specification and Spot Batch request types.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use nomos_canon::sha256::Sha256;
use nomos_core::resource::Digest;

use crate::validation::{
    validate_firewall_rule, validate_gcp_path_or_uri, validate_gcp_project_id,
    validate_gcp_resource_name, validate_ipv6_cidr,
};
use crate::{CloudError, CloudResult};

/// Desired pure-IPv6 cloud VM node specification supplied by operator config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudNodeSpec {
    /// Instance hostname inside the project zone.
    pub name: String,
    /// Compute zone (for example `us-central1-a`).
    pub zone: String,
    /// Machine type (for example `e2-standard-2`).
    pub machine_type: String,
    /// Assigned pure-IPv6 CIDR address (for example `2001:db8:1::10/96`).
    pub ipv6_cidr: String,
    /// Network tags applied for firewall matching.
    pub tags: Vec<String>,
    /// Source boot image self-link or family path.
    pub source_image: String,
}

/// Desired ingress/egress pure-IPv6 cloud firewall rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudFirewallRule {
    /// Firewall resource name.
    pub name: String,
    /// Traffic direction (`INGRESS` or `EGRESS`).
    pub direction: String,
    /// Source pure-IPv6 CIDR blocks.
    pub source_ranges_v6: Vec<String>,
    /// IP protocol (for example `tcp` or `udp`).
    pub protocol: String,
    /// Allowed ports or port ranges (for example `51820`).
    pub ports: Vec<String>,
}

/// Complete caller-provided cloud infrastructure topology (zero hardcoded project constants).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopologySpec {
    /// Cloud project identifier (for example `example-project`).
    pub project_id: String,
    /// Regional deployment identifier (for example `us-central1`).
    pub region: String,
    /// VPC network name.
    pub network_name: String,
    /// IPv6-capable subnetwork name.
    pub subnet_name: String,
    /// Subnetwork pure-IPv6 CIDR allocation (`2001:db8::/64`).
    pub subnet_ipv6_cidr: String,
    /// Managed virtual machine nodes.
    pub nodes: Vec<CloudNodeSpec>,
    /// Managed firewall rules.
    pub firewall_rules: Vec<CloudFirewallRule>,
}

impl TopologySpec {
    /// Validates project, GCP resource naming grammars, IPv6 CIDRs, paths, and returns digest.
    pub fn validate(&self) -> CloudResult<Digest> {
        validate_gcp_project_id(&self.project_id)?;
        validate_gcp_resource_name("region", &self.region)?;
        validate_gcp_resource_name("network_name", &self.network_name)?;
        validate_gcp_resource_name("subnet_name", &self.subnet_name)?;
        validate_ipv6_cidr("subnet_ipv6_cidr", &self.subnet_ipv6_cidr)?;
        for node in &self.nodes {
            validate_gcp_resource_name("node.name", &node.name)?;
            validate_gcp_resource_name("node.zone", &node.zone)?;
            validate_gcp_resource_name("node.machine_type", &node.machine_type)?;
            validate_ipv6_cidr("node.ipv6_cidr", &node.ipv6_cidr)?;
            validate_gcp_path_or_uri("node.source_image", &node.source_image)?;
            for tag in &node.tags {
                validate_gcp_resource_name("node.tag", tag)?;
            }
        }
        for fw in &self.firewall_rules {
            validate_firewall_rule(fw)?;
        }
        Ok(self.spec_digest())
    }

    /// Computes deterministic 32-byte SHA-256 digest across ALL topology fields.
    pub fn spec_digest(&self) -> Digest {
        let mut hasher = Sha256::new();
        let feed_str = |h: &mut Sha256, s: &str| {
            h.update(&(s.len() as u64).to_le_bytes());
            h.update(s.as_bytes());
        };
        hasher.update(b"nomos/topology-spec/v1");
        feed_str(&mut hasher, &self.project_id);
        feed_str(&mut hasher, &self.region);
        feed_str(&mut hasher, &self.network_name);
        feed_str(&mut hasher, &self.subnet_name);
        feed_str(&mut hasher, &self.subnet_ipv6_cidr);

        hasher.update(&(self.nodes.len() as u64).to_le_bytes());
        for node in &self.nodes {
            feed_str(&mut hasher, &node.name);
            feed_str(&mut hasher, &node.zone);
            feed_str(&mut hasher, &node.machine_type);
            feed_str(&mut hasher, &node.ipv6_cidr);
            feed_str(&mut hasher, &node.source_image);
            hasher.update(&(node.tags.len() as u64).to_le_bytes());
            for tag in &node.tags {
                feed_str(&mut hasher, tag);
            }
        }

        hasher.update(&(self.firewall_rules.len() as u64).to_le_bytes());
        for fw in &self.firewall_rules {
            feed_str(&mut hasher, &fw.name);
            feed_str(&mut hasher, &fw.direction);
            feed_str(&mut hasher, &fw.protocol);
            hasher.update(&(fw.source_ranges_v6.len() as u64).to_le_bytes());
            for range in &fw.source_ranges_v6 {
                feed_str(&mut hasher, range);
            }
            hasher.update(&(fw.ports.len() as u64).to_le_bytes());
            for port in &fw.ports {
                feed_str(&mut hasher, port);
            }
        }

        Digest::from_bytes(hasher.finish())
    }
}

/// Convergence action state for a cloud resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriftStatus {
    /// Cloud resource is absent and will be created.
    Create,
    /// Cloud resource exists with differing configuration.
    Update,
    /// Cloud resource matches [`TopologySpec`].
    Match,
}

/// Cloud resource kind evaluated inside [`CloudDriftItem`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudDriftKind {
    /// IPv6-capable VPC subnetwork.
    Subnetwork,
    /// VPC firewall rule.
    Firewall,
    /// Compute VM instance.
    Instance,
}

impl CloudDriftKind {
    /// Canonical lowercase identifier for this resource kind.
    pub const fn as_str(self) -> &'static str {
        match self {
            CloudDriftKind::Subnetwork => "subnetwork",
            CloudDriftKind::Firewall => "firewall",
            CloudDriftKind::Instance => "instance",
        }
    }
}

impl fmt::Display for CloudDriftKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Single resource evaluation inside [`CloudPlan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudDriftItem {
    /// Resource kind (`Subnetwork`, `Firewall`, or `Instance`).
    pub kind: CloudDriftKind,
    /// Resource name inside cloud project.
    pub name: String,
    /// Drift classification.
    pub status: DriftStatus,
    /// Non-secret explanation.
    pub detail: String,
}

/// Result of planning or applying [`TopologySpec`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudPlan {
    /// Target cloud project ID.
    pub project_id: String,
    /// Hex representation of [`TopologySpec::spec_digest`].
    pub spec_digest_hex: String,
    /// True when no write mutations ran.
    pub dry_run: bool,
    /// Resource diffs evaluated in deterministic order.
    pub items: Vec<CloudDriftItem>,
}

impl CloudPlan {
    /// Number of non-matching resources (`Create` or `Update`).
    pub fn pending_changes(&self) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i.status, DriftStatus::Create | DriftStatus::Update))
            .count()
    }
}

/// Scale-to-zero Spot Batch execution parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotBatchConfig {
    /// Target project ID.
    pub project_id: String,
    /// Region hosting the Batch job.
    pub region: String,
    /// Unique job identifier.
    pub job_id: String,
    /// Compute machine type (defaults to `e2-standard-4`).
    pub machine_type: String,
    /// Maximum runtime in seconds before automatic termination.
    pub max_run_secs: u64,
    /// Container image executed on the Spot worker.
    pub container_image: String,
    /// Entrypoint command arguments.
    pub commands: Vec<String>,
    /// VPC network self-link or short name.
    pub network_uri: String,
    /// IPv6 subnetwork URI.
    pub subnetwork_uri: String,
    /// Automatically delete completed/idle Batch job (`scale_to_zero`).
    pub scale_to_zero: bool,
}

impl SpotBatchConfig {
    /// Validates Spot Batch project/region/job identifiers and network/container specs.
    pub fn validate(&self) -> CloudResult<()> {
        validate_gcp_project_id(&self.project_id)?;
        validate_gcp_resource_name("region", &self.region)?;
        validate_gcp_resource_name("job_id", &self.job_id)?;
        validate_gcp_resource_name("machine_type", &self.machine_type)?;
        validate_gcp_path_or_uri("network_uri", &self.network_uri)?;
        validate_gcp_path_or_uri("subnetwork_uri", &self.subnetwork_uri)?;
        if self.container_image.is_empty()
            || self
                .container_image
                .bytes()
                .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        {
            return Err(CloudError::InvalidSpec(format!(
                "invalid container_image `{}`",
                self.container_image
            )));
        }
        if self.max_run_secs == 0 {
            return Err(CloudError::InvalidSpec(
                "max_run_secs must be greater than zero".into(),
            ));
        }
        Ok(())
    }

    /// Builds an `e2-standard-4` Spot Batch configuration defaulting to `scale_to_zero = true`.
    pub fn e2_standard_4(
        project_id: impl Into<String>,
        region: impl Into<String>,
        job_id: impl Into<String>,
        container_image: impl Into<String>,
        commands: Vec<String>,
        network_uri: impl Into<String>,
        subnetwork_uri: impl Into<String>,
    ) -> Self {
        Self {
            project_id: project_id.into(),
            region: region.into(),
            job_id: job_id.into(),
            machine_type: "e2-standard-4".to_owned(),
            max_run_secs: 1800,
            container_image: container_image.into(),
            commands,
            network_uri: network_uri.into(),
            subnetwork_uri: subnetwork_uri.into(),
            scale_to_zero: true,
        }
    }
}

/// Handle referencing an active or finished cloud Batch job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchJobHandle {
    /// Fully qualified job resource name.
    pub name: String,
    /// Unique job UID assigned by the provider.
    pub uid: String,
    /// Provider status state string (for example `QUEUED`, `RUNNING`, `SUCCEEDED`).
    pub state: String,
}

/// Pure-IPv6 ephemeral Spot VM specification for single-RPC creation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotWorkerSpec {
    /// Target GCP project identifier.
    pub project_id: String,
    /// Compute zone (for example `us-central1-a`).
    pub zone: String,
    /// Instance resource name.
    pub instance_name: String,
    /// Machine type (for example `c3d-highmem-8-lssd`).
    pub machine_type: String,
    /// Subnetwork URI or relative path (`projects/.../regions/.../subnetworks/...`).
    pub subnetwork_uri: String,
    /// Boot disk source image URI or family path.
    pub source_image: String,
    /// Maximum runtime in seconds before GCP deletes the Spot VM (`maxRunDuration`).
    pub max_run_secs: u64,
    /// Boot disk type (for example `pd-balanced` or `hyperdisk-balanced`).
    pub disk_type: String,
    /// Optional boot disk size in GiB (`None` uses image default).
    pub disk_size_gb: Option<u32>,
    /// Network tags applied to the instance.
    pub tags: Vec<String>,
    /// Key-value labels attached to the instance for ownership and cleanup.
    pub labels: Vec<(String, String)>,
    /// When `true`, attaches `ipv6AccessConfigs` with `STANDARD` network tier and `DIRECT_IPV6`.
    pub enable_standard_ipv6_access: bool,
}

impl SpotWorkerSpec {
    /// Validates project, zone, instance name, machine type, subnetwork, image, runtime, and tags.
    ///
    /// Time: $O(\lvert T \rvert + \lvert L \rvert)$ where $\lvert T \rvert$ is tag count and
    /// $\lvert L \rvert$ is label count. Auxiliary space: $O(1)$.
    pub fn validate(&self) -> CloudResult<()> {
        validate_gcp_project_id(&self.project_id)?;
        validate_gcp_resource_name("zone", &self.zone)?;
        validate_gcp_resource_name("instance_name", &self.instance_name)?;
        validate_gcp_resource_name("machine_type", &self.machine_type)?;
        validate_gcp_path_or_uri("subnetwork_uri", &self.subnetwork_uri)?;
        validate_gcp_path_or_uri("source_image", &self.source_image)?;
        if self.max_run_secs == 0 {
            return Err(CloudError::InvalidSpec(
                "max_run_secs must be greater than zero".into(),
            ));
        }
        if !self.disk_type.is_empty() {
            validate_gcp_resource_name("disk_type", &self.disk_type)?;
        }
        for tag in &self.tags {
            validate_gcp_resource_name("tag", tag)?;
        }
        for (k, v) in &self.labels {
            validate_gcp_resource_name("label.key", k)?;
            if v.is_empty() || v.len() > 63 {
                return Err(CloudError::InvalidSpec(format!(
                    "invalid GCP label.value `{v}`"
                )));
            }
        }
        Ok(())
    }
}

/// Single-RPC handle and status for a cloud long-running operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudOperation {
    /// Operation name reported by the provider.
    pub name: String,
    /// Relative or origin-pinned operation link for [`crate::CloudSubstrate::poll_operation_once`].
    pub self_link: String,
    /// Provider status string (for example `PENDING`, `RUNNING`, or `DONE`).
    pub status: String,
    /// True when the operation has reached a terminal `DONE` state without error.
    pub done: bool,
}

/// Cloud resource metadata returned by [`crate::CloudSubstrate::list_scoped_resources`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedCloudResource {
    /// Resource kind.
    pub kind: CloudDriftKind,
    /// Resource name inside the project/zone.
    pub name: String,
    /// Zone or region hosting the resource.
    pub location: String,
    /// Provider lifecycle status (for example `RUNNING` or `STAGING`).
    pub status: String,
    /// Resource labels attached by the caller for ownership and cleanup filtering.
    pub labels: Vec<(String, String)>,
}
