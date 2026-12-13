//! Google Cloud Platform adapter implementing [`nomos_cloud::CloudSubstrate`] ([ADR 0021](../../../docs/adr/0021-cloud-substrate-port-and-gcp-adapter.md)).

pub mod access_config;
pub mod auth;
pub mod batch;
pub mod gcs;
pub mod lro;
pub mod rest;
mod rest_diff;
mod rest_types;
mod url_guard;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use nomos_cloud::{
    AuthPosture, BatchJobHandle, CloudOperation, CloudPlan, CloudResult, CloudSubstrate,
    ScopedCloudResource, SpotBatchConfig, SpotWorkerSpec, TopologySpec,
};
use nomos_core::plan::Generation;

pub use auth::{GcpAuthMode, GcpTokenProvider};
pub use gcs::{GcsEndpointConfig, GcsObjectStore};
pub use rest::GcpEndpointConfig;

/// Google Cloud substrate adapter driving Compute Engine and Batch over IPv6 REST APIs.
#[derive(Clone, Debug)]
pub struct GcpCloudAdapter {
    auth: GcpTokenProvider,
    client: reqwest::Client,
    endpoints: GcpEndpointConfig,
}

impl GcpCloudAdapter {
    /// Creates an adapter targeting standard Google Cloud API endpoints.
    pub fn new(auth: GcpTokenProvider) -> CloudResult<Self> {
        Self::with_endpoints(auth, GcpEndpointConfig::default())
    }

    /// Creates an adapter targeting explicit base URLs (for example a mock `[::1]` REST server).
    pub fn with_endpoints(
        auth: GcpTokenProvider,
        endpoints: GcpEndpointConfig,
    ) -> CloudResult<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| nomos_cloud::CloudError::Http(format!("build HTTP client: {e}")))?;
        Ok(Self {
            auth,
            client,
            endpoints,
        })
    }
}

impl CloudSubstrate for GcpCloudAdapter {
    fn auth_posture<'a>(
        &'a self,
        generation: Generation,
    ) -> Pin<Box<dyn Future<Output = CloudResult<AuthPosture>> + Send + 'a>> {
        Box::pin(async move { self.auth.posture(&self.client, generation).await })
    }

    fn plan_topology<'a>(
        &'a self,
        spec: &'a TopologySpec,
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudPlan>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            rest::plan_topology(&self.client, &self.endpoints, &token, spec).await
        })
    }

    fn apply_topology<'a>(
        &'a self,
        spec: &'a TopologySpec,
        confirm_apply: bool,
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudPlan>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            rest::apply_topology(&self.client, &self.endpoints, &token, spec, confirm_apply).await
        })
    }

    fn submit_spot_batch<'a>(
        &'a self,
        config: &'a SpotBatchConfig,
    ) -> Pin<Box<dyn Future<Output = CloudResult<BatchJobHandle>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            batch::submit_spot_batch(&self.client, &self.endpoints, &token, config).await
        })
    }

    fn delete_batch_job<'a>(
        &'a self,
        project_id: &'a str,
        region: &'a str,
        job_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<()>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            batch::delete_batch_job(
                &self.client,
                &self.endpoints,
                &token,
                project_id,
                region,
                job_id,
            )
            .await
        })
    }

    fn create_spot_instance<'a>(
        &'a self,
        spec: &'a SpotWorkerSpec,
        request_id: [u8; 16],
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            rest::create_spot_instance(&self.client, &self.endpoints, &token, spec, request_id)
                .await
        })
    }

    fn delete_spot_instance<'a>(
        &'a self,
        project_id: &'a str,
        zone: &'a str,
        instance_name: &'a str,
        request_id: [u8; 16],
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            rest::delete_spot_instance(
                &self.client,
                &self.endpoints,
                &token,
                project_id,
                zone,
                instance_name,
                request_id,
            )
            .await
        })
    }

    fn poll_operation_once<'a>(
        &'a self,
        operation_link: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            lro::poll_operation_once(&self.client, &self.endpoints, &token, operation_link).await
        })
    }

    fn list_scoped_resources<'a>(
        &'a self,
        project_id: &'a str,
        zone: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<Vec<ScopedCloudResource>>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            rest::list_scoped_resources(&self.client, &self.endpoints, &token, project_id, zone)
                .await
        })
    }

    fn add_ipv4_access_config<'a>(
        &'a self,
        project_id: &'a str,
        zone: &'a str,
        instance_name: &'a str,
        network_interface: &'a str,
        access_config_name: &'a str,
        request_id: [u8; 16],
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            access_config::add_ipv4_access_config(
                &self.client,
                &self.endpoints,
                &token,
                access_config::AccessConfigTarget {
                    project_id,
                    zone,
                    instance_name,
                    network_interface,
                    access_config_name,
                },
                request_id,
            )
            .await
        })
    }

    fn delete_ipv4_access_config<'a>(
        &'a self,
        project_id: &'a str,
        zone: &'a str,
        instance_name: &'a str,
        network_interface: &'a str,
        access_config_name: &'a str,
        request_id: [u8; 16],
    ) -> Pin<Box<dyn Future<Output = CloudResult<CloudOperation>> + Send + 'a>> {
        Box::pin(async move {
            let token = self.auth.bearer_token(&self.client).await?;
            access_config::delete_ipv4_access_config(
                &self.client,
                &self.endpoints,
                &token,
                access_config::AccessConfigTarget {
                    project_id,
                    zone,
                    instance_name,
                    network_interface,
                    access_config_name,
                },
                request_id,
            )
            .await
        })
    }
}
