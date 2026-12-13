//! JSON wire DTOs for GCP Compute Engine REST v1 requests, PATCH updates, and operations.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub(crate) struct GceOperationResponse {
    pub name: Option<String>,
    #[serde(rename = "selfLink")]
    pub self_link: Option<String>,
    pub status: Option<String>,
    pub error: Option<serde_json::Value>,
}

#[derive(Deserialize)]
pub(crate) struct GceSubnetResource {
    pub id: Option<String>,
    pub fingerprint: Option<String>,
    #[serde(rename = "ipv6CidrRange")]
    pub ipv6_cidr_range: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct GceFirewallAllowedResp {
    #[serde(rename = "IPProtocol")]
    pub ip_protocol: String,
    #[serde(default)]
    pub ports: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct GceFirewallResource {
    pub id: Option<String>,
    pub fingerprint: Option<String>,
    pub direction: Option<String>,
    #[serde(rename = "sourceRanges", default)]
    pub source_ranges: Vec<String>,
    #[serde(default)]
    pub allowed: Vec<GceFirewallAllowedResp>,
}

#[derive(Deserialize)]
pub(crate) struct GceInstanceTagsResp {
    #[serde(default)]
    pub items: Vec<String>,
    pub fingerprint: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct GceInstanceResource {
    pub id: Option<String>,
    #[serde(rename = "machineType")]
    pub machine_type: Option<String>,
    pub tags: Option<GceInstanceTagsResp>,
}

#[derive(Serialize)]
pub(crate) struct CreateSubnetBody<'a> {
    pub name: &'a str,
    pub network: String,
    #[serde(rename = "stackType")]
    pub stack_type: &'static str,
    #[serde(rename = "ipv6AccessType")]
    pub ipv6_access_type: &'static str,
    #[serde(rename = "ipv6CidrRange")]
    pub ipv6_cidr_range: &'a str,
}

#[derive(Serialize)]
pub(crate) struct CreateFirewallBody<'a> {
    pub name: &'a str,
    pub network: String,
    pub direction: &'a str,
    #[serde(rename = "sourceRanges")]
    pub source_ranges: &'a [String],
    pub allowed: [FirewallAllowed<'a>; 1],
}

#[derive(Serialize)]
pub(crate) struct PatchFirewallBody<'a> {
    pub direction: &'a str,
    #[serde(rename = "sourceRanges")]
    pub source_ranges: &'a [String],
    pub allowed: [FirewallAllowed<'a>; 1],
}

#[derive(Serialize)]
pub(crate) struct FirewallAllowed<'a> {
    #[serde(rename = "IPProtocol")]
    pub ip_protocol: &'a str,
    pub ports: &'a [String],
}

#[derive(Serialize)]
pub(crate) struct InstanceTags<'a> {
    pub items: &'a [String],
}

#[derive(Serialize)]
pub(crate) struct SetInstanceTagsBody<'a> {
    pub items: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct CreateInstanceBody<'a> {
    pub name: &'a str,
    #[serde(rename = "machineType")]
    pub machine_type: String,
    #[serde(rename = "networkInterfaces")]
    pub network_interfaces: [InstanceNetIf; 1],
    pub disks: [InstanceDisk<'a>; 1],
    pub tags: InstanceTags<'a>,
}

#[derive(Serialize)]
pub(crate) struct InstanceNetIf {
    pub subnetwork: String,
    #[serde(rename = "stackType")]
    pub stack_type: &'static str,
    #[serde(rename = "ipv6Address")]
    pub ipv6_address: String,
}

#[derive(Serialize)]
pub(crate) struct InstanceDisk<'a> {
    pub boot: bool,
    #[serde(rename = "autoDelete")]
    pub auto_delete: bool,
    #[serde(rename = "initializeParams")]
    pub initialize_params: DiskInitParams<'a>,
}

#[derive(Serialize)]
pub(crate) struct DiskInitParams<'a> {
    #[serde(rename = "sourceImage")]
    pub source_image: &'a str,
}

#[derive(Serialize)]
pub(crate) struct SpotCreateInstanceBody<'a> {
    pub name: &'a str,
    #[serde(rename = "machineType")]
    pub machine_type: String,
    #[serde(rename = "networkInterfaces")]
    pub network_interfaces: [SpotNetIf<'a>; 1],
    pub disks: [SpotDisk<'a>; 1],
    pub scheduling: SpotScheduling,
    pub tags: InstanceTags<'a>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<&'a str, &'a str>,
}

#[derive(Serialize)]
pub(crate) struct SpotNetIf<'a> {
    pub subnetwork: &'a str,
    #[serde(rename = "stackType")]
    pub stack_type: &'static str,
    #[serde(rename = "ipv6AccessConfigs", skip_serializing_if = "Option::is_none")]
    pub ipv6_access_configs: Option<[Ipv6AccessConfig; 1]>,
}

#[derive(Serialize)]
pub(crate) struct Ipv6AccessConfig {
    #[serde(rename = "networkTier")]
    pub network_tier: &'static str,
    #[serde(rename = "type")]
    pub kind: &'static str,
}

#[derive(Serialize)]
pub(crate) struct SpotScheduling {
    #[serde(rename = "provisioningModel")]
    pub provisioning_model: &'static str,
    #[serde(rename = "instanceTerminationAction")]
    pub instance_termination_action: &'static str,
    #[serde(rename = "maxRunDuration")]
    pub max_run_duration: MaxRunDuration,
}

#[derive(Serialize)]
pub(crate) struct MaxRunDuration {
    pub seconds: String,
}

#[derive(Serialize)]
pub(crate) struct SpotDisk<'a> {
    pub boot: bool,
    #[serde(rename = "autoDelete")]
    pub auto_delete: bool,
    #[serde(rename = "initializeParams")]
    pub initialize_params: SpotDiskInitParams<'a>,
}

#[derive(Serialize)]
pub(crate) struct SpotDiskInitParams<'a> {
    #[serde(rename = "sourceImage")]
    pub source_image: &'a str,
    #[serde(rename = "diskType", skip_serializing_if = "Option::is_none")]
    pub disk_type: Option<String>,
    #[serde(rename = "diskSizeGb", skip_serializing_if = "Option::is_none")]
    pub disk_size_gb: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct GceInstanceListResponse {
    #[serde(default)]
    pub items: Vec<GceInstanceListItem>,
}

#[derive(Deserialize)]
pub(crate) struct GceInstanceListItem {
    pub name: String,
    pub status: Option<String>,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
}
