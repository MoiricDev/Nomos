#![no_std]
//! Cloud substrate port: config-driven topology convergence, auth posture, and Spot Batch.

extern crate alloc;

pub mod object_store;
pub mod spec;
pub mod validation;

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;
use core::future::Future;
use core::pin::Pin;

use nomos_core::plan::Generation;

pub use object_store::{
    ObjectKey, ObjectMeta, ObjectStore, PrefixSummary, validate_bucket_name, validate_object_name,
};
pub use spec::{
    BatchJobHandle, CloudDriftItem, CloudDriftKind, CloudFirewallRule, CloudNodeSpec,
    CloudOperation, CloudPlan, DriftStatus, ScopedCloudResource, SpotBatchConfig, SpotWorkerSpec,
    TopologySpec,
};
pub use validation::{
    validate_firewall_rule, validate_gcp_path_or_uri, validate_gcp_project_id,
    validate_gcp_resource_name, validate_ipv6_cidr,
};

/// Result alias for cloud port operations.
pub type CloudResult<T> = Result<T, CloudError>;

/// Errors returned by cloud substrate adapters without exposing bearer tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloudError {
    /// Topology or Batch specification failed validation.
    InvalidSpec(String),
    /// Cloud authentication failed (`ADC` or impersonation).
    Auth(String),
    /// HTTP/REST transport failure or non-2xx API response.
    Http(String),
    /// Long-running operation reported provider error or failed status.
    OperationFailed(String),
    /// Long-running operation exceeded configured poll limit.
    Timeout(String),
    /// Request or response JSON serialization error.
    Serialization(String),
    /// Unsupported cloud operation.
    Unsupported(String),
}

impl fmt::Display for CloudError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CloudError::InvalidSpec(msg) => write!(f, "invalid cloud topology spec: {msg}"),
            CloudError::Auth(msg) => write!(f, "cloud auth error: {msg}"),
            CloudError::Http(msg) => write!(f, "cloud HTTP error: {msg}"),
            CloudError::OperationFailed(msg) => write!(f, "cloud LRO failed: {msg}"),
            CloudError::Timeout(msg) => write!(f, "cloud LRO timeout: {msg}"),
            CloudError::Serialization(msg) => write!(f, "cloud JSON error: {msg}"),
            CloudError::Unsupported(msg) => write!(f, "unsupported cloud operation: {msg}"),
        }
    }
}

impl core::error::Error for CloudError {}

/// Cloud credential acquisition mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthMode {
    /// Application Default Credentials (`ADC`).
    Adc,
    /// Service account impersonation chained from ADC source credentials.
    ServiceAccountImpersonation {
        /// Target IAM service account email.
        target_service_account: String,
    },
}

/// Caller configuration for cloud credential acquisition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudAuthConfig {
    /// Credential strategy (`Adc` or `ServiceAccountImpersonation`).
    pub mode: AuthMode,
    /// Requested OAuth scopes.
    pub scopes: Vec<String>,
}

impl Default for CloudAuthConfig {
    fn default() -> Self {
        Self {
            mode: AuthMode::Adc,
            scopes: vec!["https://www.googleapis.com/auth/cloud-platform".to_owned()],
        }
    }
}

/// Metadata-only cloud credential posture (never embeds OAuth bearer tokens).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthPosture {
    /// True if credential resolution succeeded.
    pub authenticated: bool,
    /// Active mode description (`adc`, `impersonation`, or `mock`).
    pub mode: String,
    /// Optional non-secret principal label or service account email.
    pub principal_hint: Option<String>,
    /// Authority generation when posture was checked.
    pub generation: u64,
    /// Diagnostic summary (never contains raw tokens).
    pub detail: String,
}

impl AuthPosture {
    /// Typed generation watermark from [`nomos_core::plan::Generation`].
    pub const fn typed_generation(&self) -> Generation {
        Generation(self.generation)
    }
}

/// Driven port abstracting cloud topology convergence and ephemeral Spot Batch compute.
pub trait CloudSubstrate: Send + Sync {
    /// Resolves credentials and returns metadata-only [`AuthPosture`].
    fn auth_posture<'a>(
        &'a self,
        generation: Generation,
    ) -> Pin<Box<dyn Future<Output = CloudResult<AuthPosture>> + Send + 'a>>;

    /// Plans topology drift against live cloud resources without mutating state.
    fn plan_topology<'a>(
        &'a self,
        spec: &'a TopologySpec,
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudPlan>> + Send + 'a>>;

    /// Applies missing or drifted topology resources and polls LRO completion when `confirm_apply` is true.
    fn apply_topology<'a>(
        &'a self,
        spec: &'a TopologySpec,
        confirm_apply: bool,
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudPlan>> + Send + 'a>>;

    /// Submits a Spot Batch workload (`e2-standard-4`, optional `scale_to_zero` cleanup).
    fn submit_spot_batch<'a>(
        &'a self,
        config: &'a SpotBatchConfig,
    ) -> Pin<Box<dyn Future<Output = CloudResult<BatchJobHandle>> + Send + 'a>>;

    /// Deletes an idle or completed Batch job to maintain scale-to-zero hygiene.
    fn delete_batch_job<'a>(
        &'a self,
        project_id: &'a str,
        region: &'a str,
        job_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<()>> + Send + 'a>>;

    /// Issues one `POST` RPC to create a pure-IPv6 Spot VM instance and returns immediately
    /// without polling or sleeping.
    ///
    /// **Cost contract:** performs at most one Compute Engine mutation RPC per call.
    /// Time: $O(\lvert T \rvert + \lvert L \rvert)$ for tags and labels. Auxiliary space: $O(\lvert T \rvert + \lvert L \rvert)$.
    fn create_spot_instance<'a>(
        &'a self,
        spec: &'a SpotWorkerSpec,
        request_id: [u8; 16],
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>>;

    /// Issues one `DELETE` RPC to delete a Spot VM instance and returns immediately
    /// without polling or sleeping.
    ///
    /// **Cost contract:** performs at most one Compute Engine mutation RPC per call.
    /// Time: $O(1)$. Auxiliary space: $O(1)$.
    fn delete_spot_instance<'a>(
        &'a self,
        project_id: &'a str,
        zone: &'a str,
        instance_name: &'a str,
        request_id: [u8; 16],
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>>;

    /// Issues one `GET` RPC to inspect a long-running operation once without sleeping or looping.
    ///
    /// **Cost contract:** performs at most one Compute Engine GET RPC per call.
    /// Time: $O(1)$. Auxiliary space: $O(1)$.
    fn poll_operation_once<'a>(
        &'a self,
        operation_link: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>>;

    /// Issues one `GET` RPC to list instances in `project_id` and `zone` for audit and cleanup.
    ///
    /// **Cost contract:** performs at most one Compute Engine list RPC per call.
    /// Time: $O(\lvert R \rvert)$ in the number of returned resources. Auxiliary space: $O(\lvert R \rvert)$.
    fn list_scoped_resources<'a>(
        &'a self,
        project_id: &'a str,
        zone: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<Vec<ScopedCloudResource>>> + Send + 'a>>;

    /// Issues one `POST` RPC (`addAccessConfig`) to attach a `STANDARD`-tier ephemeral IPv4
    /// access config on `network_interface` and returns immediately without polling.
    ///
    /// **Cost contract:** performs at most one Compute Engine mutation RPC per call.
    /// Time: $O(1)$. Auxiliary space: $O(1)$.
    fn add_ipv4_access_config<'a>(
        &'a self,
        _project_id: &'a str,
        _zone: &'a str,
        _instance_name: &'a str,
        _network_interface: &'a str,
        _access_config_name: &'a str,
        _request_id: [u8; 16],
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
        Box::pin(async {
            Err(CloudError::Unsupported(
                "add_ipv4_access_config not implemented".into(),
            ))
        })
    }

    /// Issues one `POST` RPC (`deleteAccessConfig`) to detach an IPv4 access config
    /// from `network_interface` and returns immediately without polling.
    ///
    /// **Cost contract:** performs at most one Compute Engine mutation RPC per call.
    /// Time: $O(1)$. Auxiliary space: $O(1)$.
    fn delete_ipv4_access_config<'a>(
        &'a self,
        _project_id: &'a str,
        _zone: &'a str,
        _instance_name: &'a str,
        _network_interface: &'a str,
        _access_config_name: &'a str,
        _request_id: [u8; 16],
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
        Box::pin(async {
            Err(CloudError::Unsupported(
                "delete_ipv4_access_config not implemented".into(),
            ))
        })
    }
}
