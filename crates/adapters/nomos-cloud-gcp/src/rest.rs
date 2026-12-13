//! Pure-IPv6 GCP Compute REST v1 client, drift planner, and `PATCH` reconciliation.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use nomos_cloud::{
    CloudDriftKind, CloudError, CloudOperation, CloudPlan, CloudResult, DriftStatus,
    ScopedCloudResource, SpotWorkerSpec, TopologySpec, validate_gcp_project_id,
    validate_gcp_resource_name,
};
use nomos_core::cipher::Secret;
use nomos_core::resource::Digest;

use crate::lro::{
    decode_operation_status, deterministic_request_id, format_non_zero_request_id,
    patch_and_wait_lro, post_and_wait_lro,
};
use crate::rest_diff::{ObservedDrift, check_firewall, check_instance, check_subnet};
use crate::rest_types::{
    CreateFirewallBody, CreateInstanceBody, CreateSubnetBody, DiskInitParams, FirewallAllowed,
    GceInstanceListResponse, GceOperationResponse, InstanceDisk, InstanceNetIf, InstanceTags,
    Ipv6AccessConfig, MaxRunDuration, PatchFirewallBody, SetInstanceTagsBody,
    SpotCreateInstanceBody, SpotDisk, SpotDiskInitParams, SpotNetIf, SpotScheduling,
};
use crate::url_guard::build_gcp_url;

static APPLY_EXECUTION_SEQ: AtomicU64 = AtomicU64::new(1);

/// Configurable API base URLs and LRO poll limits (defaults to live GCP endpoints).
#[derive(Clone, Debug)]
pub struct GcpEndpointConfig {
    /// Compute Engine REST v1 base URL (no trailing slash).
    pub compute_base_url: String,
    /// Cloud Batch REST v1 base URL (no trailing slash).
    pub batch_base_url: String,
    /// Base delay between LRO / Batch status polls.
    pub lro_poll_interval: Duration,
    /// Maximum LRO / Batch polls before returning [`nomos_cloud::CloudError::Timeout`].
    pub lro_max_polls: usize,
}

impl Default for GcpEndpointConfig {
    fn default() -> Self {
        Self {
            compute_base_url: "https://compute.googleapis.com/compute/v1".to_owned(),
            batch_base_url: "https://batch.googleapis.com/v1".to_owned(),
            lro_poll_interval: Duration::from_millis(250),
            lro_max_polls: 120,
        }
    }
}

fn compute_url(cfg: &GcpEndpointConfig, segs: &[&str]) -> CloudResult<String> {
    build_gcp_url(&cfg.compute_base_url, "compute_base_url", segs, &[])
}

fn repair_request_id(
    op_kind: &str,
    project_id: &str,
    resource_name: &str,
    spec_digest_hex: &str,
    state_token: &str,
    epoch: u64,
) -> String {
    deterministic_request_id(
        op_kind,
        &format!("{project_id}/{resource_name}/{spec_digest_hex}/{state_token}/{epoch}"),
    )
}

async fn evaluate_topology(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &TopologySpec,
) -> CloudResult<(CloudPlan, Vec<ObservedDrift>)> {
    let digest = spec.validate()?;
    let mut observed = Vec::new();

    let subnet_url = compute_url(
        cfg,
        &[
            "projects",
            &spec.project_id,
            "regions",
            &spec.region,
            "subnetworks",
            &spec.subnet_name,
        ],
    )?;
    observed.push(check_subnet(client, token, &subnet_url, spec).await?);

    for fw in &spec.firewall_rules {
        let fw_url = compute_url(
            cfg,
            &[
                "projects",
                &spec.project_id,
                "global",
                "firewalls",
                &fw.name,
            ],
        )?;
        observed.push(check_firewall(client, token, &fw_url, fw).await?);
    }

    for node in &spec.nodes {
        let vm_url = compute_url(
            cfg,
            &[
                "projects",
                &spec.project_id,
                "zones",
                &node.zone,
                "instances",
                &node.name,
            ],
        )?;
        observed.push(check_instance(client, token, &vm_url, node).await?);
    }

    let items = observed.iter().map(|o| o.item.clone()).collect();
    let plan = CloudPlan {
        project_id: spec.project_id.clone(),
        spec_digest_hex: digest_hex(&digest),
        dry_run: true,
        items,
    };
    Ok((plan, observed))
}

/// Evaluates [`TopologySpec`] against live GCE resources without issuing mutations.
pub async fn plan_topology(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &TopologySpec,
) -> CloudResult<CloudPlan> {
    let (plan, _) = evaluate_topology(client, cfg, token, spec).await?;
    Ok(plan)
}

/// Applies `Create` and `Update` (`PATCH` / `setTags`) changes from `spec` with
/// state- and execution-scoped UUIDv5 `?requestId=` and polls every returned LRO to `DONE`.
pub async fn apply_topology(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &TopologySpec,
    confirm_apply: bool,
) -> CloudResult<CloudPlan> {
    let epoch = APPLY_EXECUTION_SEQ.fetch_add(1, Ordering::Relaxed);
    apply_topology_with_epoch(client, cfg, token, spec, confirm_apply, epoch).await
}

/// Executes [`apply_topology`] with an explicit monotonic `execution_epoch` mixed into `?requestId=`.
pub async fn apply_topology_with_epoch(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &TopologySpec,
    confirm_apply: bool,
    execution_epoch: u64,
) -> CloudResult<CloudPlan> {
    let (mut plan, observed) = evaluate_topology(client, cfg, token, spec).await?;
    if !confirm_apply {
        return Ok(plan);
    }
    plan.dry_run = false;

    for obs in &observed {
        match (obs.item.kind, obs.item.status) {
            (CloudDriftKind::Subnetwork, DriftStatus::Create) => {
                apply_subnet_create(
                    client,
                    cfg,
                    token,
                    spec,
                    &plan.spec_digest_hex,
                    obs,
                    execution_epoch,
                )
                .await?;
            }
            (CloudDriftKind::Firewall, DriftStatus::Create) => {
                apply_firewall_create(
                    client,
                    cfg,
                    token,
                    spec,
                    &plan.spec_digest_hex,
                    obs,
                    execution_epoch,
                )
                .await?;
            }
            (CloudDriftKind::Firewall, DriftStatus::Update) => {
                apply_firewall_update(
                    client,
                    cfg,
                    token,
                    spec,
                    &plan.spec_digest_hex,
                    obs,
                    execution_epoch,
                )
                .await?;
            }
            (CloudDriftKind::Instance, DriftStatus::Create) => {
                apply_instance_create(
                    client,
                    cfg,
                    token,
                    spec,
                    &plan.spec_digest_hex,
                    obs,
                    execution_epoch,
                )
                .await?;
            }
            (CloudDriftKind::Instance, DriftStatus::Update) => {
                apply_instance_update(
                    client,
                    cfg,
                    token,
                    spec,
                    &plan.spec_digest_hex,
                    obs,
                    execution_epoch,
                )
                .await?;
            }
            _ => {}
        }
    }

    Ok(plan)
}

async fn apply_subnet_create(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &TopologySpec,
    spec_digest_hex: &str,
    obs: &ObservedDrift,
    execution_epoch: u64,
) -> CloudResult<()> {
    let url = compute_url(
        cfg,
        &[
            "projects",
            &spec.project_id,
            "regions",
            &spec.region,
            "subnetworks",
        ],
    )?;
    let req_id = repair_request_id(
        "create-subnet",
        &spec.project_id,
        &spec.subnet_name,
        spec_digest_hex,
        &obs.state_token,
        execution_epoch,
    );
    let body = CreateSubnetBody {
        name: &spec.subnet_name,
        network: format!(
            "projects/{}/global/networks/{}",
            spec.project_id, spec.network_name
        ),
        stack_type: "IPV6_ONLY",
        ipv6_access_type: "EXTERNAL",
        ipv6_cidr_range: &spec.subnet_ipv6_cidr,
    };
    post_and_wait_lro(client, cfg, token, &url, &req_id, &body).await
}

async fn apply_firewall_create(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &TopologySpec,
    spec_digest_hex: &str,
    obs: &ObservedDrift,
    execution_epoch: u64,
) -> CloudResult<()> {
    let Some(fw) = spec.firewall_rules.iter().find(|r| r.name == obs.item.name) else {
        return Ok(());
    };
    let url = compute_url(cfg, &["projects", &spec.project_id, "global", "firewalls"])?;
    let req_id = repair_request_id(
        "create-firewall",
        &spec.project_id,
        &fw.name,
        spec_digest_hex,
        &obs.state_token,
        execution_epoch,
    );
    let body = CreateFirewallBody {
        name: &fw.name,
        network: format!(
            "projects/{}/global/networks/{}",
            spec.project_id, spec.network_name
        ),
        direction: &fw.direction,
        source_ranges: &fw.source_ranges_v6,
        allowed: [FirewallAllowed {
            ip_protocol: &fw.protocol,
            ports: &fw.ports,
        }],
    };
    post_and_wait_lro(client, cfg, token, &url, &req_id, &body).await
}

async fn apply_firewall_update(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &TopologySpec,
    spec_digest_hex: &str,
    obs: &ObservedDrift,
    execution_epoch: u64,
) -> CloudResult<()> {
    let Some(fw) = spec.firewall_rules.iter().find(|r| r.name == obs.item.name) else {
        return Ok(());
    };
    let url = compute_url(
        cfg,
        &[
            "projects",
            &spec.project_id,
            "global",
            "firewalls",
            &fw.name,
        ],
    )?;
    let req_id = repair_request_id(
        "patch-firewall",
        &spec.project_id,
        &fw.name,
        spec_digest_hex,
        &obs.state_token,
        execution_epoch,
    );
    let body = PatchFirewallBody {
        direction: &fw.direction,
        source_ranges: &fw.source_ranges_v6,
        allowed: [FirewallAllowed {
            ip_protocol: &fw.protocol,
            ports: &fw.ports,
        }],
    };
    patch_and_wait_lro(client, cfg, token, &url, &req_id, &body).await
}

async fn apply_instance_create(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &TopologySpec,
    spec_digest_hex: &str,
    obs: &ObservedDrift,
    execution_epoch: u64,
) -> CloudResult<()> {
    let Some(node) = spec.nodes.iter().find(|n| n.name == obs.item.name) else {
        return Ok(());
    };
    let url = compute_url(
        cfg,
        &[
            "projects",
            &spec.project_id,
            "zones",
            &node.zone,
            "instances",
        ],
    )?;
    let req_id = repair_request_id(
        "create-instance",
        &spec.project_id,
        &node.name,
        spec_digest_hex,
        &obs.state_token,
        execution_epoch,
    );
    let ipv6_only = node.ipv6_cidr.split('/').next().unwrap_or(&node.ipv6_cidr);
    let body = CreateInstanceBody {
        name: &node.name,
        machine_type: format!("zones/{}/machineTypes/{}", node.zone, node.machine_type),
        network_interfaces: [InstanceNetIf {
            subnetwork: format!(
                "projects/{}/regions/{}/subnetworks/{}",
                spec.project_id, spec.region, spec.subnet_name
            ),
            stack_type: "IPV6_ONLY",
            ipv6_address: ipv6_only.to_owned(),
        }],
        disks: [InstanceDisk {
            boot: true,
            auto_delete: true,
            initialize_params: DiskInitParams {
                source_image: &node.source_image,
            },
        }],
        tags: InstanceTags { items: &node.tags },
    };
    post_and_wait_lro(client, cfg, token, &url, &req_id, &body).await
}

async fn apply_instance_update(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &TopologySpec,
    spec_digest_hex: &str,
    obs: &ObservedDrift,
    execution_epoch: u64,
) -> CloudResult<()> {
    let Some(node) = spec.nodes.iter().find(|n| n.name == obs.item.name) else {
        return Ok(());
    };
    let url = compute_url(
        cfg,
        &[
            "projects",
            &spec.project_id,
            "zones",
            &node.zone,
            "instances",
            &node.name,
            "setTags",
        ],
    )?;
    let req_id = repair_request_id(
        "patch-instance-tags",
        &spec.project_id,
        &node.name,
        spec_digest_hex,
        &obs.state_token,
        execution_epoch,
    );
    let body = SetInstanceTagsBody {
        items: &node.tags,
        fingerprint: obs.tags_fingerprint.clone(),
    };
    post_and_wait_lro(client, cfg, token, &url, &req_id, &body).await
}

/// Issues a single `POST` RPC to create a pure-IPv6 Spot VM instance with `?requestId=`.
///
/// Time: $O(\lvert T \rvert + \lvert L \rvert)$ for tags and labels. Auxiliary space: $O(\lvert T \rvert + \lvert L \rvert)$.
pub async fn create_spot_instance(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    spec: &SpotWorkerSpec,
    request_id: [u8; 16],
) -> CloudResult<CloudOperation> {
    spec.validate()?;
    let req_id = format_non_zero_request_id(request_id)?;
    let url = build_gcp_url(
        &cfg.compute_base_url,
        "compute_base_url",
        &[
            "projects",
            &spec.project_id,
            "zones",
            &spec.zone,
            "instances",
        ],
        &[("requestId", &req_id)],
    )?;
    let ipv6_access_configs = if spec.enable_standard_ipv6_access {
        Some([Ipv6AccessConfig {
            network_tier: "STANDARD",
            kind: "DIRECT_IPV6",
        }])
    } else {
        None
    };
    let disk_type = if spec.disk_type.is_empty() {
        None
    } else {
        Some(format!("zones/{}/diskTypes/{}", spec.zone, spec.disk_type))
    };
    let mut labels = BTreeMap::new();
    for (k, v) in &spec.labels {
        labels.insert(k.as_str(), v.as_str());
    }
    let body = SpotCreateInstanceBody {
        name: &spec.instance_name,
        machine_type: format!("zones/{}/machineTypes/{}", spec.zone, spec.machine_type),
        network_interfaces: [SpotNetIf {
            subnetwork: &spec.subnetwork_uri,
            stack_type: "IPV6_ONLY",
            ipv6_access_configs,
        }],
        disks: [SpotDisk {
            boot: true,
            auto_delete: true,
            initialize_params: SpotDiskInitParams {
                source_image: &spec.source_image,
                disk_type,
                disk_size_gb: spec.disk_size_gb.map(|gb| gb.to_string()),
            },
        }],
        scheduling: SpotScheduling {
            provisioning_model: "SPOT",
            instance_termination_action: "DELETE",
            max_run_duration: MaxRunDuration {
                seconds: spec.max_run_secs.to_string(),
            },
        },
        tags: InstanceTags { items: &spec.tags },
        labels,
    };
    let resp = client
        .post(&url)
        .bearer_auth(token.expose())
        .json(&body)
        .send()
        .await
        .map_err(|e| CloudError::Http(format!("POST `{url}`: {e}")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CloudError::Http(format!(
            "POST `{url}` HTTP {status}: {text}"
        )));
    }
    let op: GceOperationResponse = resp
        .json()
        .await
        .map_err(|e| CloudError::Serialization(format!("decode Spot create LRO: {e}")))?;
    decode_operation_status(op, &url)
}

/// Issues a single `DELETE` RPC to delete a Spot VM instance with `?requestId=`.
///
/// Time: $O(1)$. Auxiliary space: $O(1)$.
pub async fn delete_spot_instance(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    project_id: &str,
    zone: &str,
    instance_name: &str,
    request_id: [u8; 16],
) -> CloudResult<CloudOperation> {
    validate_gcp_project_id(project_id)?;
    validate_gcp_resource_name("zone", zone)?;
    validate_gcp_resource_name("instance_name", instance_name)?;
    let req_id = format_non_zero_request_id(request_id)?;
    let url = build_gcp_url(
        &cfg.compute_base_url,
        "compute_base_url",
        &[
            "projects",
            project_id,
            "zones",
            zone,
            "instances",
            instance_name,
        ],
        &[("requestId", &req_id)],
    )?;
    let resp = client
        .delete(&url)
        .bearer_auth(token.expose())
        .send()
        .await
        .map_err(|e| CloudError::Http(format!("DELETE `{url}`: {e}")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CloudError::Http(format!(
            "DELETE `{url}` HTTP {status}: {text}"
        )));
    }
    let op: GceOperationResponse = resp
        .json()
        .await
        .map_err(|e| CloudError::Serialization(format!("decode Spot delete LRO: {e}")))?;
    decode_operation_status(op, &url)
}

/// Issues a single `GET` RPC to list instances in `project_id` and `zone`.
///
/// Time: $O(\lvert R \rvert)$ in the number of returned instances. Auxiliary space: $O(\lvert R \rvert)$.
pub async fn list_scoped_resources(
    client: &reqwest::Client,
    cfg: &GcpEndpointConfig,
    token: &Secret<String>,
    project_id: &str,
    zone: &str,
) -> CloudResult<Vec<ScopedCloudResource>> {
    validate_gcp_project_id(project_id)?;
    validate_gcp_resource_name("zone", zone)?;
    let url = compute_url(cfg, &["projects", project_id, "zones", zone, "instances"])?;
    let resp = client
        .get(&url)
        .bearer_auth(token.expose())
        .send()
        .await
        .map_err(|e| CloudError::Http(format!("GET `{url}`: {e}")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CloudError::Http(format!(
            "GET `{url}` HTTP {status}: {text}"
        )));
    }
    let parsed: GceInstanceListResponse = resp
        .json()
        .await
        .map_err(|e| CloudError::Serialization(format!("decode instance list: {e}")))?;
    Ok(parsed
        .items
        .into_iter()
        .map(|item| ScopedCloudResource {
            kind: CloudDriftKind::Instance,
            name: item.name,
            location: zone.to_owned(),
            status: item.status.unwrap_or_else(|| "UNKNOWN".to_owned()),
            labels: item.labels.into_iter().collect(),
        })
        .collect())
}

fn digest_hex(digest: &Digest) -> String {
    let mut out = String::with_capacity(64);
    for b in digest.as_bytes() {
        use core::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
