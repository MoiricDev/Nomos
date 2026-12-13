use crate::ci::{DispatchOutcome, PushTrigger, SpotCiDispatcher};
use crate::governor_svc::{
    GovernorHub, get_events_sse, get_governor, get_telemetry, get_ui_routes, post_governor_sample,
};
use crate::lease::{LeaseError, LeaseStore, MintedLease};
use crate::reconciler_actor::ReconcilerActorHandle;
use crate::snapshot::{RemoteClusterSnapshot, RemoteLogEntry};
use crate::web_head::{get_css, get_index, get_pkg_js, get_pkg_wasm};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use green_reconciler::engine::MonoTime;
use nomos_cloud_gcp::GcpCloudAdapter;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct CtrlConfig {
    pub project_id: String,
    pub credentials_dir: Option<PathBuf>,
    pub llm_credential_name: String,
    pub upstream_llm_url: Option<String>,
    pub wal_path: Option<PathBuf>,
    pub gcp_adapter: Option<Arc<GcpCloudAdapter>>,
}

impl Default for CtrlConfig {
    fn default() -> Self {
        Self {
            project_id: "moiric".into(),
            credentials_dir: std::env::var_os("CREDENTIALS_DIRECTORY").map(PathBuf::from),
            llm_credential_name: "llm-api-key".into(),
            upstream_llm_url: None,
            wal_path: None,
            gcp_adapter: None,
        }
    }
}

pub struct CtrlState {
    pub cfg: CtrlConfig,
    pub leases: LeaseStore,
    pub ci: Mutex<SpotCiDispatcher>,
    pub logs: Mutex<Vec<RemoteLogEntry>>,
    pub reconciler: ReconcilerActorHandle,
    pub governor: GovernorHub,
    pub boot: Instant,
    http: reqwest::Client,
}

impl CtrlState {
    pub fn new(cfg: CtrlConfig, leases: LeaseStore) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("reqwest client");
        let governor = GovernorHub::with_credentials_dir(cfg.credentials_dir.clone());
        let reconciler = ReconcilerActorHandle::spawn(
            cfg.project_id.clone(),
            cfg.wal_path.clone(),
            cfg.gcp_adapter.clone(),
        )
        .expect("spawn ReconcilerCore actor");
        Self {
            cfg,
            leases,
            ci: Mutex::new(SpotCiDispatcher::default()),
            logs: Mutex::new(Vec::new()),
            reconciler,
            governor,
            boot: Instant::now(),
            http,
        }
    }

    pub fn now_mono(&self) -> MonoTime {
        MonoTime(self.boot.elapsed().as_millis().min(u128::from(u64::MAX)) as u64)
    }

    pub async fn build_snapshot_data(&self) -> Result<RemoteClusterSnapshot, String> {
        let logs = self.logs.lock().await.clone();
        self.reconciler.snapshot(logs).await
    }

    pub async fn apply_diff(&self, urn: &str) -> Result<RemoteClusterSnapshot, String> {
        let logs = self.logs.lock().await.clone();
        let (snap, entry) = self
            .reconciler
            .diff(urn.to_owned(), self.now_mono(), logs)
            .await?;
        self.logs.lock().await.push(entry);
        self.governor.emit_event().await;
        Ok(snap)
    }

    pub async fn apply_reconcile(&self, urn: &str) -> Result<RemoteClusterSnapshot, String> {
        let logs = self.logs.lock().await.clone();
        let (snap, entry) = self
            .reconciler
            .reconcile(urn.to_owned(), self.now_mono(), logs)
            .await?;
        self.logs.lock().await.push(entry);
        self.governor.emit_event().await;
        Ok(snap)
    }

    pub async fn apply_ci_push(&self, trigger: PushTrigger) -> DispatchOutcome {
        let outcome = self.ci.lock().await.on_push(trigger);
        self.logs.lock().await.push(RemoteLogEntry {
            timestamp: format!("{}ms", self.now_mono().0),
            urn: "gcp.batch/node-ci-runner".into(),
            level: "CI".into(),
            message: format!(
                "queued {} (superseded: {})",
                outcome.started_job.job_id,
                outcome.cancelled_job_id.as_deref().unwrap_or("none")
            ),
        });
        self.governor.emit_event().await;
        outcome
    }

    /// Reads upstream LLM secret strictly from `$CREDENTIALS_DIRECTORY/<name>` (`LoadCredential=`).
    fn load_upstream_key(&self) -> Result<String, String> {
        let dir = self.cfg.credentials_dir.as_ref().ok_or_else(|| {
            "CREDENTIALS_DIRECTORY not configured (systemd LoadCredential= required)".to_owned()
        })?;
        let path = dir.join(&self.cfg.llm_credential_name);
        let raw = std::fs::read_to_string(&path).map_err(|_| {
            format!(
                "credential file {} unreadable",
                self.cfg.llm_credential_name
            )
        })?;
        let trimmed = raw.trim().to_owned();
        if trimmed.is_empty() {
            return Err("credential file is empty".into());
        }
        Ok(trimmed)
    }
}

#[derive(Deserialize)]
pub struct MintLeaseReq {
    pub task_id: String,
    pub max_tokens: u64,
    pub ttl_ms: u64,
}

#[derive(Deserialize, Serialize)]
pub struct LlmCompleteReq {
    pub prompt: String,
    pub max_tokens: u64,
}

#[derive(Deserialize, Serialize)]
pub struct LlmCompleteResp {
    pub lease_id: String,
    pub remaining_tokens: u64,
    pub completion: String,
}

#[derive(Deserialize)]
struct TargetActionReq {
    urn: String,
}

pub fn build_router(state: Arc<CtrlState>) -> Router {
    Router::new()
        .route("/", get(get_index))
        .route("/app.css", get(get_css))
        .route("/pkg/cockpit_leptos.js", get(get_pkg_js))
        .route("/pkg/cockpit_leptos_bg.wasm", get(get_pkg_wasm))
        .route("/health", get(health))
        .route("/v1/leases", post(mint_lease))
        .route("/v1/leases/{id}", delete(revoke_lease))
        .route("/v1/llm/complete", post(llm_complete))
        .route("/v1/ci/push", post(ci_push))
        .route("/v1/snapshot", get(get_snapshot))
        .route("/v1/diff", post(post_diff))
        .route("/v1/reconcile", post(post_reconcile))
        .route("/v1/governor", get(get_governor))
        .route("/v1/governor/sample", post(post_governor_sample))
        .route("/v1/telemetry", get(get_telemetry))
        .route("/v1/ui/routes", get(get_ui_routes))
        .route("/v1/events", get(get_events_sse))
        .with_state(state)
}

async fn health() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::OK,
        Json(serde_json::json!({ "status": "ok", "node": "node-ctrl" })),
    )
}

async fn mint_lease(
    State(st): State<Arc<CtrlState>>,
    Json(req): Json<MintLeaseReq>,
) -> Result<Json<MintedLease>, (StatusCode, String)> {
    if let Some(reason) = st.governor.agent_admission_blocked().await {
        return Err((StatusCode::SERVICE_UNAVAILABLE, reason));
    }
    let now = st.now_mono();
    let mut entropy = [0u8; 16];
    let nanos = st.boot.elapsed().as_nanos().to_le_bytes();
    entropy.copy_from_slice(&nanos);
    let lease = st
        .leases
        .mint(&req.task_id, req.max_tokens, req.ttl_ms, now, entropy)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(lease))
}

async fn revoke_lease(
    State(st): State<Arc<CtrlState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    let found = st
        .leases
        .revoke(&id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if found {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err((StatusCode::NOT_FOUND, "lease not found".into()))
    }
}

async fn llm_complete(
    State(st): State<Arc<CtrlState>>,
    headers: HeaderMap,
    Json(req): Json<LlmCompleteReq>,
) -> Result<Json<LlmCompleteResp>, (StatusCode, String)> {
    let bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or((
            StatusCode::UNAUTHORIZED,
            "missing Bearer lease token".into(),
        ))?;

    let now = st.now_mono();
    let rec = st
        .leases
        .authorize_and_debit(bearer, req.max_tokens, now)
        .await
        .map_err(|err| match err {
            LeaseError::InvalidToken | LeaseError::Expired(_) | LeaseError::Revoked(_) => {
                (StatusCode::UNAUTHORIZED, err.to_string())
            }
            LeaseError::BudgetExceeded { .. } => (StatusCode::FORBIDDEN, err.to_string()),
            LeaseError::Storage(msg) => (StatusCode::INTERNAL_SERVER_ERROR, msg),
        })?;

    let upstream_key = st
        .load_upstream_key()
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, e))?;

    let completion = match &st.cfg.upstream_llm_url {
        Some(url) => {
            let resp = st
                .http
                .post(url)
                .header("x-upstream-api-key", upstream_key)
                .json(&req)
                .send()
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
            if !resp.status().is_success() {
                return Err((
                    StatusCode::BAD_GATEWAY,
                    format!("upstream HTTP {}", resp.status()),
                ));
            }
            let body: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
            body["completion"].as_str().unwrap_or("ok").to_owned()
        }
        None => {
            let _key_bytes = upstream_key.len();
            format!("brokered-response(prompt_bytes={})", req.prompt.len())
        }
    };

    Ok(Json(LlmCompleteResp {
        lease_id: rec.lease_id,
        remaining_tokens: rec.max_tokens.saturating_sub(rec.used_tokens),
        completion,
    }))
}

async fn ci_push(
    State(st): State<Arc<CtrlState>>,
    Json(trigger): Json<PushTrigger>,
) -> Json<DispatchOutcome> {
    Json(st.apply_ci_push(trigger).await)
}

async fn get_snapshot(
    State(st): State<Arc<CtrlState>>,
) -> Result<Json<RemoteClusterSnapshot>, (StatusCode, String)> {
    st.build_snapshot_data()
        .await
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn post_diff(
    State(st): State<Arc<CtrlState>>,
    Json(req): Json<TargetActionReq>,
) -> Result<Json<RemoteClusterSnapshot>, (StatusCode, String)> {
    st.apply_diff(&req.urn)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn post_reconcile(
    State(st): State<Arc<CtrlState>>,
    Json(req): Json<TargetActionReq>,
) -> Result<Json<RemoteClusterSnapshot>, (StatusCode, String)> {
    st.apply_reconcile(&req.urn)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}
