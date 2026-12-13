//! Headless IPv6 Axum HTTP API with scoped bearer auth, off-worker TTL-cached posture
//! probes, SSE event streaming, and optional `--web-assets-dir` hosting.

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use nomos_cipher::SecretsPosture;
use nomos_cloud::{AuthPosture, CloudSubstrate};
use nomos_core::cipher::Secret;
use nomos_core::offload::nar::{CacheTokenScope, MAX_CACHE_LEASE_SECS};
use nomos_core::time::ClockStamp;
use nomos_mesh::{MeshControlPlane, MeshPosture, PeerTelemetry, max_quic_payload};
use nomos_protocol::QuicStats;
use tokio::sync::Semaphore;
use tokio_stream::StreamExt as _;
use tokio_stream::wrappers::BroadcastStream;

use crate::governor_svc::GovernorService;
use crate::lease::{IssueLeaseRequest, LeaseBroker, LeaseRecord, staged_credential_names};
use crate::posture_cache::{
    GuardedSseStream, HealthResponse, LeaseIssuedResponse, PostureCache, VerifyLeaseRequest,
    VerifyLeaseResponse, resolve_cloud_auth_posture, resolve_secrets_posture,
};
use crate::server_auth::{authorize_bearer, authorize_control_admin, serve_web_asset_impl};
use crate::telemetry::{GovernorStatusDto, SampleInputDto, TelemetryResponse};

const DEFAULT_POSTURE_CACHE_TTL: Duration = Duration::from_secs(30);
const MAX_SSE_SUBSCRIBERS: usize = 16;

/// Shared composition-root state backing HTTP routes.
#[derive(Clone)]
pub struct LoomState {
    /// Logical coordinator node name.
    pub node_name: String,
    /// SQLite WAL lease broker.
    pub leases: LeaseBroker,
    /// Stateful PSI/cgroup governor service.
    pub governor: GovernorService,
    /// Optional local age/vTPM cipher vault directory for posture checks.
    pub vault_dir: Option<PathBuf>,
    /// Explicit `--allow-plaintext-key` opt-in for local dev/CI vaults.
    pub allow_plaintext_key: bool,
    /// Optional mesh control-plane adapter for posture reporting.
    pub mesh: Option<Arc<dyn MeshControlPlane + Send + Sync>>,
    /// Optional cloud adapter for auth posture reporting.
    pub cloud: Option<Arc<dyn CloudSubstrate>>,
    /// Snapshot callback returning current QUIC transport counters.
    pub quic_stats: Arc<dyn Fn() -> QuicStats + Send + Sync>,
    /// Optional prebuilt web assets directory (`--web-assets-dir`).
    pub web_assets_dir: Option<PathBuf>,
    /// BLAKE3 digest of operator admin control token (never stored in plaintext).
    control_token_hash: Option<blake3::Hash>,
    /// TTL for off-worker vTPM and GCP posture caches.
    pub posture_cache_ttl: Duration,
    cached_secrets: PostureCache<SecretsPosture>,
    cached_cloud_auth: PostureCache<AuthPosture>,
    sse_permits: Arc<Semaphore>,
}

impl LoomState {
    /// Constructs state from core services and optional web assets root.
    pub fn new(
        node_name: impl Into<String>,
        leases: LeaseBroker,
        governor: GovernorService,
        vault_dir: Option<PathBuf>,
        web_assets_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            node_name: node_name.into(),
            leases,
            governor,
            vault_dir,
            allow_plaintext_key: false,
            mesh: None,
            cloud: None,
            quic_stats: Arc::new(QuicStats::default),
            web_assets_dir,
            control_token_hash: None,
            posture_cache_ttl: DEFAULT_POSTURE_CACHE_TTL,
            cached_secrets: PostureCache::default(),
            cached_cloud_auth: PostureCache::default(),
            sse_permits: Arc::new(Semaphore::new(MAX_SSE_SUBSCRIBERS)),
        }
    }

    /// Configures the operator admin bearer token (hashed immediately with BLAKE3; N8).
    pub fn with_control_token(mut self, token: &Secret<String>) -> Self {
        self.control_token_hash = Some(blake3::hash(token.expose().as_bytes()));
        self
    }

    /// Overrides TTL for off-worker vTPM and GCP posture caches.
    pub fn with_posture_cache_ttl(mut self, ttl: Duration) -> Self {
        self.posture_cache_ttl = ttl;
        self
    }
}

/// Builds the Axum router with scoped bearer auth on control/observability routes,
/// minimal public `/health`, bounded SSE `/v1/events`, and safe `--web-assets-dir`.
pub fn build_router(state: LoomState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/leases", get(list_leases).post(issue_lease))
        .route("/v1/leases/gcs-cache", post(issue_gcs_cache_lease))
        .route("/v1/leases/{id}", delete(revoke_lease))
        .route("/v1/leases/verify", post(verify_lease))
        .route("/v1/governor", get(get_governor))
        .route("/v1/governor/sample", post(post_governor_sample))
        .route("/v1/telemetry", get(get_telemetry))
        .route("/v1/events", get(events_sse))
        .fallback(get(serve_web_asset))
        .with_state(state)
}

async fn health(State(state): State<LoomState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        headless: state.web_assets_dir.is_none(),
    })
}

async fn list_leases(
    State(state): State<LoomState>,
    headers: HeaderMap,
) -> Result<Json<Vec<LeaseRecord>>, (StatusCode, String)> {
    authorize_bearer(
        state.control_token_hash,
        &state.leases,
        &headers,
        &["admin", "control", "observer"],
    )?;
    let leases = state.leases.clone();
    tokio::task::spawn_blocking(move || leases.list_active())
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("lease task join error: {e}"),
            )
        })?
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn issue_lease(
    State(state): State<LoomState>,
    headers: HeaderMap,
    Json(req): Json<IssueLeaseRequest>,
) -> Result<(StatusCode, Json<LeaseIssuedResponse>), (StatusCode, String)> {
    authorize_control_admin(state.control_token_hash, &state.leases, &headers)?;
    if req.scope == "batch" && !state.governor.status().admit_batch {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            "batch lease rejected by PSI governor pressure shedding".to_owned(),
        ));
    }
    let leases = state.leases.clone();
    let issued = tokio::task::spawn_blocking(move || leases.issue(&req))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("lease task join error: {e}"),
            )
        })?
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    state.governor.emit_event(
        "lease_issued",
        format!(
            "id={} subject={} scope={}",
            issued.record.id, issued.record.subject, issued.record.scope
        ),
    );
    let token = issued.token.expose().clone();
    Ok((
        StatusCode::CREATED,
        Json(LeaseIssuedResponse {
            lease: issued.record,
            token,
        }),
    ))
}

/// Request payload for `POST /v1/leases/gcs-cache`.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct GcsCacheLeaseRequest {
    /// Logical subject requesting the read-only cache lease.
    pub subject: String,
    /// Object prefix scope (defaults to `"nix/"`).
    #[serde(default = "default_gcs_cache_prefix")]
    pub prefix: String,
    /// Requested lease TTL in seconds (`1..=900`).
    pub ttl_secs: u64,
}

fn default_gcs_cache_prefix() -> String {
    "nix/".to_owned()
}

/// Response payload for `POST /v1/leases/gcs-cache`.
#[derive(Clone, Debug, serde::Serialize)]
pub struct GcsCacheLeaseResponse {
    /// Persisted lease metadata from `LeaseBroker`.
    pub lease: LeaseRecord,
    /// One-time bearer token for cache proxy / read-only cache access.
    pub token: String,
    /// Validated read-only object prefix (`"nix/"`).
    pub prefix: String,
    /// Hard TTL ceiling enforced by `CacheTokenScope` (`900s`).
    pub max_ttl_secs: u64,
    /// Expiry monotonic boottime nanoseconds from [`ClockStamp`].
    pub expires_boottime_ns: u64,
    /// Expiry Unix epoch seconds from [`ClockStamp`].
    pub expires_wall_epoch_secs: u64,
}

async fn issue_gcs_cache_lease(
    State(state): State<LoomState>,
    headers: HeaderMap,
    Json(req): Json<GcsCacheLeaseRequest>,
) -> Result<(StatusCode, Json<GcsCacheLeaseResponse>), (StatusCode, String)> {
    authorize_control_admin(state.control_token_hash, &state.leases, &headers)?;
    let scope = CacheTokenScope::ReadOnlyPrefix(req.prefix.clone());
    scope
        .validate(req.ttl_secs)
        .map_err(|err| (StatusCode::BAD_REQUEST, err.to_string()))?;

    let lease_req = IssueLeaseRequest {
        subject: req.subject,
        scope: "credential".to_owned(),
        ttl_secs: req.ttl_secs,
    };
    let leases = state.leases.clone();
    let issued = tokio::task::spawn_blocking(move || leases.issue(&lease_req))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("lease task join error: {e}"),
            )
        })?
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

    let expires_clock = ClockStamp {
        boot_id_hash: nomos_core::resource::Digest::from_bytes([0u8; 32]),
        boottime_ns: req.ttl_secs.saturating_mul(1_000_000_000),
        wall_epoch_secs: issued.record.expires_at,
    };

    state.governor.emit_event(
        "gcs_cache_lease_issued",
        format!(
            "id={} subject={} prefix={} ttl_secs={}",
            issued.record.id, issued.record.subject, req.prefix, req.ttl_secs
        ),
    );
    let token = issued.token.expose().clone();
    Ok((
        StatusCode::CREATED,
        Json(GcsCacheLeaseResponse {
            lease: issued.record,
            token,
            prefix: req.prefix,
            max_ttl_secs: MAX_CACHE_LEASE_SECS,
            expires_boottime_ns: expires_clock.boottime_ns,
            expires_wall_epoch_secs: expires_clock.wall_epoch_secs,
        }),
    ))
}

async fn revoke_lease(
    State(state): State<LoomState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<StatusCode, (StatusCode, String)> {
    authorize_control_admin(state.control_token_hash, &state.leases, &headers)?;
    let leases = state.leases.clone();
    let revoked = tokio::task::spawn_blocking(move || leases.revoke(id))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("lease task join error: {e}"),
            )
        })?;
    match revoked {
        Ok(true) => {
            state
                .governor
                .emit_event("lease_revoked", format!("id={id}"));
            Ok(StatusCode::NO_CONTENT)
        }
        Ok(false) => Err((StatusCode::NOT_FOUND, "lease not found".to_owned())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

async fn verify_lease(
    State(state): State<LoomState>,
    headers: HeaderMap,
    Json(req): Json<VerifyLeaseRequest>,
) -> Result<Json<VerifyLeaseResponse>, (StatusCode, String)> {
    authorize_bearer(
        state.control_token_hash,
        &state.leases,
        &headers,
        &["admin", "control", "observer"],
    )?;
    let wrapped = Secret::new(req.token);
    let leases = state.leases.clone();
    let record = tokio::task::spawn_blocking(move || leases.verify_token(&wrapped))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("lease task join error: {e}"),
            )
        })?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(VerifyLeaseResponse {
        valid: record.is_some(),
        lease: record,
    }))
}

async fn get_governor(
    State(state): State<LoomState>,
    headers: HeaderMap,
) -> Result<Json<GovernorStatusDto>, (StatusCode, String)> {
    authorize_bearer(
        state.control_token_hash,
        &state.leases,
        &headers,
        &["admin", "control", "governor", "observer"],
    )?;
    Ok(Json(state.governor.status()))
}

async fn post_governor_sample(
    State(state): State<LoomState>,
    headers: HeaderMap,
    Json(sample): Json<SampleInputDto>,
) -> Result<Json<GovernorStatusDto>, (StatusCode, String)> {
    authorize_bearer(
        state.control_token_hash,
        &state.leases,
        &headers,
        &["admin", "control", "governor"],
    )?;
    state
        .governor
        .observe_dto(&sample)
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn get_telemetry(
    State(state): State<LoomState>,
    headers: HeaderMap,
) -> Result<Json<TelemetryResponse>, (StatusCode, String)> {
    authorize_bearer(
        state.control_token_hash,
        &state.leases,
        &headers,
        &["admin", "control", "governor", "observer"],
    )?;
    let generation = state.governor.generation();
    let leases = state.leases.clone();
    let active_leases = tokio::task::spawn_blocking(move || leases.count_active())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or(0);
    let secrets = resolve_secrets_posture(
        state.vault_dir.as_ref(),
        state.allow_plaintext_key,
        state.posture_cache_ttl,
        &state.cached_secrets,
    )
    .await;
    let mesh = state.mesh.as_ref().and_then(|m| {
        m.observe_peers("wg-nomos").ok().map(|peers| MeshPosture {
            interface: "wg-nomos".to_owned(),
            outer_pmtu: 1420,
            tunnel_mtu: max_quic_payload(1420),
            generation,
            active_peers: peers.len(),
            peers: peers
                .into_iter()
                .map(|p| PeerTelemetry {
                    name: p.node_id,
                    last_handshake_ns: 0,
                    rx_bytes: 0,
                    tx_bytes: 0,
                    rx_packets: 0,
                    tx_packets: 0,
                    tampered_drops: 0,
                })
                .collect(),
        })
    });
    let cloud_auth = resolve_cloud_auth_posture(
        state.cloud.as_ref(),
        generation,
        state.posture_cache_ttl,
        &state.cached_cloud_auth,
    )
    .await;

    Ok(Json(TelemetryResponse {
        node: state.node_name.clone(),
        generation,
        active_leases,
        secrets: secrets.map(Into::into),
        mesh: mesh.map(Into::into),
        quic: (state.quic_stats)().into(),
        cloud_auth: cloud_auth.map(Into::into),
        governor: state.governor.status(),
        staged_credentials: staged_credential_names(),
    }))
}

async fn events_sse(
    State(state): State<LoomState>,
    headers: HeaderMap,
) -> Result<Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, (StatusCode, String)>
{
    authorize_bearer(
        state.control_token_hash,
        &state.leases,
        &headers,
        &["admin", "control", "governor", "observer"],
    )?;
    let permit = Arc::clone(&state.sse_permits)
        .try_acquire_owned()
        .map_err(|_| {
            (
                StatusCode::TOO_MANY_REQUESTS,
                "too many concurrent SSE subscribers".to_owned(),
            )
        })?;
    let rx = state.governor.subscribe();
    let inner = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => Some(Ok(Event::default()
            .event(ev.kind.clone())
            .json_data(&ev)
            .unwrap_or_else(|_| Event::default().data("event")))),
        Err(_) => None,
    });
    let stream = GuardedSseStream { inner, permit };
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

async fn serve_web_asset(State(state): State<LoomState>, uri: Uri) -> Response {
    serve_web_asset_impl(state.web_assets_dir.as_ref(), uri).await
}
