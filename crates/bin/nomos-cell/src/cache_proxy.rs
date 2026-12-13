//! Bounded local HTTP binary-cache proxy (`[::1]:7441`) over `nomos_app::offload::CacheProxyService`.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use nomos_app::offload::{CacheProxyError, CacheProxyService};
use nomos_cloud::ObjectStore;
use tokio::net::TcpListener;

/// Default loopback IPv6 bind address for `nomos-cell cache-proxy`.
pub const DEFAULT_CACHE_PROXY_LISTEN: &str = "[::1]:7441";

/// Builds the Axum router serving `/nix-cache-info`, `/{narinfo}`, and `/nar/{file}`
/// backed by [`CacheProxyService`].
///
/// Complexity: $O(1)$ route registration.
pub fn build_cache_proxy_router<S>(service: Arc<CacheProxyService<S>>) -> Router
where
    S: ObjectStore + Send + Sync + 'static,
{
    Router::new()
        .route("/nix-cache-info", get(get_nix_cache_info::<S>))
        .route("/{narinfo}", get(get_narinfo::<S>))
        .route("/nar/{file}", get(get_nar_file::<S>))
        .with_state(service)
}

/// Serves the cache proxy router on an already-bound [`TcpListener`].
///
/// Complexity: $O(1)$ server startup overhead; per-request cost is bounded by [`CacheProxyService`].
pub async fn serve_cache_proxy<S>(
    listener: TcpListener,
    service: Arc<CacheProxyService<S>>,
) -> std::io::Result<()>
where
    S: ObjectStore + Send + Sync + 'static,
{
    let app = build_cache_proxy_router(service);
    axum::serve(listener, app).await
}

/// Parses a socket address string (defaulting to [`DEFAULT_CACHE_PROXY_LISTEN`]).
///
/// Complexity: $O(\lvert A \rvert)$ time in address string length; $O(1)$ auxiliary space.
pub fn parse_listen_addr(addr: &str) -> Result<SocketAddr, String> {
    addr.parse::<SocketAddr>()
        .map_err(|e| format!("invalid cache-proxy listen address `{addr}`: {e}"))
}

async fn get_nix_cache_info<S: ObjectStore + Send + Sync + 'static>(
    State(service): State<Arc<CacheProxyService<S>>>,
) -> Response {
    let body = service.nix_cache_info();
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        )],
        body,
    )
        .into_response()
}

async fn get_narinfo<S: ObjectStore + Send + Sync + 'static>(
    State(service): State<Arc<CacheProxyService<S>>>,
    AxumPath(narinfo): AxumPath<String>,
) -> Response {
    let Some(hash_32) = narinfo.strip_suffix(".narinfo") else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    match service.fetch_narinfo(hash_32).await {
        Ok(body) => (
            StatusCode::OK,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/x-nix-narinfo"),
            )],
            body,
        )
            .into_response(),
        Err(err) => map_proxy_error(err),
    }
}

async fn get_nar_file<S: ObjectStore + Send + Sync + 'static>(
    State(service): State<Arc<CacheProxyService<S>>>,
    AxumPath(file): AxumPath<String>,
) -> Response {
    let content_type = if file.ends_with(".nar.zst") {
        "application/zstd"
    } else {
        "application/x-nix-archive"
    };
    match service.fetch_nar(&file).await {
        Ok(bytes) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, HeaderValue::from_static(content_type))],
            bytes,
        )
            .into_response(),
        Err(err) => map_proxy_error(err),
    }
}

fn map_proxy_error(err: CacheProxyError) -> Response {
    let status = match err {
        CacheProxyError::InvalidHash(_) | CacheProxyError::InvalidNarPath(_) => {
            StatusCode::BAD_REQUEST
        }
        CacheProxyError::NotFound(_) => StatusCode::NOT_FOUND,
        CacheProxyError::PayloadTooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
        CacheProxyError::InvalidNarInfo(_) | CacheProxyError::Cloud(_) => StatusCode::BAD_GATEWAY,
    };
    (status, err.to_string()).into_response()
}
