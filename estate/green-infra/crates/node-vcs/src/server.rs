use crate::store::{CommitRef, VcsStore};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use nomos_protocol::{ControlEnvelope, ControlOp};
use nomos_protocol_quic::{PinnedIdentity, PinnedQuicConnection, QuicControlNode};
use serde::{Deserialize, Serialize};
use std::net::{Ipv6Addr, SocketAddrV6};
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct VcsServerState {
    pub store: VcsStore,
    pub ctrl_ci_webhook_url: Option<String>,
    pub ctrl_quic_addr: Option<SocketAddrV6>,
    pub ctrl_quic_pin_hex: Option<String>,
    quic_identity: PinnedIdentity,
    quic_conn: Mutex<Option<(QuicControlNode, PinnedQuicConnection)>>,
    http: reqwest::Client,
}

impl VcsServerState {
    pub fn new(store: VcsStore, ctrl_ci_webhook_url: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("reqwest client");
        let quic_identity = PinnedIdentity::generate(&["node-vcs", "localhost", "::1"])
            .expect("generate node-vcs Ed25519 mTLS identity");
        Self {
            store,
            ctrl_ci_webhook_url,
            ctrl_quic_addr: None,
            ctrl_quic_pin_hex: None,
            quic_identity,
            quic_conn: Mutex::new(None),
            http,
        }
    }

    /// Configures mandatory-mTLS QUIC control-plane notification target.
    /// Both `addr` AND `expected_server_pin_hex` (64-hex SHA-256) are required.
    pub fn with_ctrl_quic_pinned(
        mut self,
        addr: Option<SocketAddrV6>,
        expected_server_pin_hex: Option<String>,
    ) -> Self {
        self.ctrl_quic_addr = addr;
        self.ctrl_quic_pin_hex = expected_server_pin_hex;
        self
    }

    /// Overrides the Ed25519 mTLS client identity presented to `node-ctrl`.
    pub fn with_quic_identity(mut self, identity: PinnedIdentity) -> Self {
        self.quic_identity = identity;
        self
    }

    /// Returns this node's SHA-256 client certificate pin (for registering on `node-ctrl`).
    pub fn local_quic_fingerprint_hex(&self) -> &str {
        self.quic_identity.fingerprint_hex()
    }

    async fn notify_ctrl_quic(&self, payload_json: &str) -> bool {
        let (Some(addr), Some(pin_hex)) = (self.ctrl_quic_addr, self.ctrl_quic_pin_hex.as_deref())
        else {
            return false;
        };
        let digest_hex = blake3::hash(payload_json.as_bytes()).to_hex().to_string();
        let envelope = ControlEnvelope {
            op: ControlOp::SubmitPlan,
            plan_id: Some("ci-push".into()),
            generation: 0,
            canon_digest_hex: digest_hex,
            payload_json: payload_json.to_owned(),
        };

        let mut slot = self.quic_conn.lock().await;
        if slot.is_none() {
            let bind = SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 0, 0, 0);
            if let Ok(node) = QuicControlNode::client_ipv6(bind, self.quic_identity.clone())
                && let Ok(conn) = node.connect_ipv6(addr, "node-ctrl", pin_hex).await
            {
                *slot = Some((node, conn));
            }
        }
        if let Some((_, conn)) = slot.as_ref() {
            if conn.rpc(&envelope).await.is_ok_and(|reply| reply.ok) {
                return true;
            }
            *slot = None;
        }
        false
    }
}

#[derive(Serialize, Deserialize)]
pub struct BlobPutResp {
    pub hash_hex: String,
    pub bytes: usize,
}

#[derive(Serialize, Deserialize)]
pub struct PushResp {
    pub accepted: bool,
    pub ci_notified: bool,
}

#[derive(Serialize, Deserialize)]
pub struct FlushResp {
    pub flushed_bundle_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct VcsStatsResp {
    pub inline_count: u64,
    pub packed_count: u64,
    pub bundle_count: u64,
    pub pending_bytes: usize,
}

pub fn build_router(state: Arc<VcsServerState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/stats", get(get_stats))
        .route("/v1/flush", post(post_flush))
        .route("/v1/blobs", post(put_blob))
        .route("/v1/blobs/{hash}", get(get_blob))
        .route("/v1/push", post(push_commit))
        .route("/v1/refs/{repo}", get(list_refs))
        .with_state(state)
}

async fn health() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::OK,
        Json(serde_json::json!({ "status": "ok", "node": "node-vcs" })),
    )
}

async fn get_stats(
    State(st): State<Arc<VcsServerState>>,
) -> Result<Json<VcsStatsResp>, (StatusCode, String)> {
    let (inline_count, packed_count, bundle_count, pending_bytes) = st
        .store
        .stats()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(VcsStatsResp {
        inline_count,
        packed_count,
        bundle_count,
        pending_bytes,
    }))
}

async fn post_flush(
    State(st): State<Arc<VcsServerState>>,
) -> Result<Json<FlushResp>, (StatusCode, String)> {
    let flushed_bundle_id = st
        .store
        .flush()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(FlushResp { flushed_bundle_id }))
}

async fn put_blob(
    State(st): State<Arc<VcsServerState>>,
    body: Bytes,
) -> Result<Json<BlobPutResp>, (StatusCode, String)> {
    let len = body.len();
    let hash_hex = st
        .store
        .put_blob(body.to_vec())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(BlobPutResp {
        hash_hex,
        bytes: len,
    }))
}

async fn get_blob(
    State(st): State<Arc<VcsServerState>>,
    Path(hash): Path<String>,
) -> Result<Bytes, (StatusCode, String)> {
    match st.store.get_blob(&hash).await {
        Ok(Some(bytes)) => Ok(Bytes::from(bytes)),
        Ok(None) => Err((StatusCode::NOT_FOUND, "blob not found".into())),
        Err(err) => Err((StatusCode::BAD_REQUEST, err.to_string())),
    }
}

async fn push_commit(
    State(st): State<Arc<VcsServerState>>,
    Json(commit): Json<CommitRef>,
) -> Result<Json<PushResp>, (StatusCode, String)> {
    st.store
        .record_push(&commit)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let trigger_json = serde_json::to_string(&serde_json::json!({
        "action": "ci_push",
        "repo": commit.repo,
        "change_id": commit.change_id,
        "commit_id": commit.commit_id,
    }))
    .unwrap_or_default();

    let mut ci_notified = st.notify_ctrl_quic(&trigger_json).await;
    if !ci_notified
        && let Some(url) = &st.ctrl_ci_webhook_url
        && let Ok(resp) = st
            .http
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(trigger_json)
            .send()
            .await
    {
        ci_notified = resp.status().is_success();
    }
    Ok(Json(PushResp {
        accepted: true,
        ci_notified,
    }))
}

async fn list_refs(
    State(st): State<Arc<VcsServerState>>,
    Path(repo): Path<String>,
) -> Result<Json<Vec<CommitRef>>, (StatusCode, String)> {
    st.store
        .list_refs(&repo)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}
