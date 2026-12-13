use crate::local_backend::LocalSubstrateBackend;
use crate::mock_backend::MockBackend;
#[cfg(feature = "quic-remote")]
use crate::quic_backend::RemoteQuicBackend;
use crate::snapshot::ClusterSnapshot;
use std::future::Future;
#[cfg(feature = "sim-live")]
use std::time::Instant;

/// Asynchronous substrate backend contract powering the local UI.
pub trait InfraBackend: Send + Sync {
    fn fetch_snapshot(&self) -> impl Future<Output = Result<ClusterSnapshot, String>> + Send;
    fn run_diff(&self, urn: String)
    -> impl Future<Output = Result<ClusterSnapshot, String>> + Send;
    fn run_reconcile(
        &self,
        urn: String,
    ) -> impl Future<Output = Result<ClusterSnapshot, String>> + Send;
    fn load_runbook(&self, urn: String) -> impl Future<Output = String> + Send;
}

/// Concrete backend dispatcher avoiding dynamic-trait boxing overhead.
#[derive(Clone)]
pub enum AnyBackend {
    Local(LocalSubstrateBackend),
    Remote(RemoteHttpBackend),
    #[cfg(feature = "quic-remote")]
    Quic(RemoteQuicBackend),
    Mock(MockBackend),
}

impl InfraBackend for AnyBackend {
    async fn fetch_snapshot(&self) -> Result<ClusterSnapshot, String> {
        match self {
            Self::Local(b) => b.fetch_snapshot().await,
            Self::Remote(b) => b.fetch_snapshot().await,
            #[cfg(feature = "quic-remote")]
            Self::Quic(b) => b.fetch_snapshot().await,
            Self::Mock(b) => b.fetch_snapshot().await,
        }
    }

    async fn run_diff(&self, urn: String) -> Result<ClusterSnapshot, String> {
        match self {
            Self::Local(b) => b.run_diff(urn).await,
            Self::Remote(b) => b.run_diff(urn).await,
            #[cfg(feature = "quic-remote")]
            Self::Quic(b) => b.run_diff(urn).await,
            Self::Mock(b) => b.run_diff(urn).await,
        }
    }

    async fn run_reconcile(&self, urn: String) -> Result<ClusterSnapshot, String> {
        match self {
            Self::Local(b) => b.run_reconcile(urn).await,
            Self::Remote(b) => b.run_reconcile(urn).await,
            #[cfg(feature = "quic-remote")]
            Self::Quic(b) => b.run_reconcile(urn).await,
            Self::Mock(b) => b.run_reconcile(urn).await,
        }
    }

    async fn load_runbook(&self, urn: String) -> String {
        match self {
            Self::Local(b) => b.load_runbook(urn).await,
            Self::Remote(b) => b.load_runbook(urn).await,
            #[cfg(feature = "quic-remote")]
            Self::Quic(b) => b.load_runbook(urn).await,
            Self::Mock(b) => b.load_runbook(urn).await,
        }
    }
}

/// Remote HTTP/IPv6 client targeting `node-ctrl`'s `/v1/*` control API.
#[cfg(feature = "sim-live")]
#[derive(Clone)]
pub struct RemoteHttpBackend {
    pub endpoint: String,
    client: reqwest::Client,
}

#[cfg(feature = "sim-live")]
impl RemoteHttpBackend {
    pub fn new(endpoint: impl Into<String>) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            endpoint: endpoint.into().trim_end_matches('/').to_owned(),
            client,
        })
    }

    async fn fetch_json(
        &self,
        path: &str,
        post_urn: Option<&str>,
    ) -> Result<ClusterSnapshot, String> {
        let url = format!("{}{path}", self.endpoint);
        let started = Instant::now();
        let req = match post_urn {
            Some(urn) => self
                .client
                .post(&url)
                .json(&serde_json::json!({ "urn": urn })),
            None => self.client.get(&url),
        };
        let resp = req
            .send()
            .await
            .map_err(|e| format!("remote error ({url}): {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("remote HTTP {} on {path}", resp.status()));
        }
        let rtt_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let mut snap: ClusterSnapshot = resp.json().await.map_err(|e| e.to_string())?;
        for t in &mut snap.targets {
            if t.latency_ms.is_none() && post_urn.is_some_and(|u| u == t.urn) {
                t.latency_ms = Some(rtt_ms);
            }
        }
        Ok(snap)
    }
}

#[cfg(feature = "sim-live")]
impl InfraBackend for RemoteHttpBackend {
    async fn fetch_snapshot(&self) -> Result<ClusterSnapshot, String> {
        self.fetch_json("/v1/snapshot", None).await
    }

    async fn run_diff(&self, urn: String) -> Result<ClusterSnapshot, String> {
        self.fetch_json("/v1/diff", Some(&urn)).await
    }

    async fn run_reconcile(&self, urn: String) -> Result<ClusterSnapshot, String> {
        self.fetch_json("/v1/reconcile", Some(&urn)).await
    }

    async fn load_runbook(&self, urn: String) -> String {
        format!(
            "Remote node-ctrl target: {urn}\nEndpoint: {}",
            self.endpoint
        )
    }
}

/// Stub remote HTTP backend when built with `--no-default-features` (without `sim-live`).
#[cfg(not(feature = "sim-live"))]
#[derive(Clone)]
pub struct RemoteHttpBackend {
    pub endpoint: String,
}

#[cfg(not(feature = "sim-live"))]
impl RemoteHttpBackend {
    pub fn new(_endpoint: impl Into<String>) -> Result<Self, String> {
        Err("RemoteHttpBackend requires the `sim-live` feature".into())
    }
}

#[cfg(not(feature = "sim-live"))]
impl InfraBackend for RemoteHttpBackend {
    async fn fetch_snapshot(&self) -> Result<ClusterSnapshot, String> {
        Err("RemoteHttpBackend requires the `sim-live` feature".into())
    }

    async fn run_diff(&self, _urn: String) -> Result<ClusterSnapshot, String> {
        Err("RemoteHttpBackend requires the `sim-live` feature".into())
    }

    async fn run_reconcile(&self, _urn: String) -> Result<ClusterSnapshot, String> {
        Err("RemoteHttpBackend requires the `sim-live` feature".into())
    }

    async fn load_runbook(&self, urn: String) -> String {
        format!(
            "Remote node-ctrl target: {urn}\nEndpoint: {}",
            self.endpoint
        )
    }
}
