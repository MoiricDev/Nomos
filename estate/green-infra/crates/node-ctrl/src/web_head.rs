//! Jacquard Leptos 0.8 (`hydrate` Islands) SSR web head with strong BLAKE3 `ETag`,
//! `304 Not Modified`, `Cache-Control`, and strict security headers.

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::sync::LazyLock;

static APP_CSS_BUNDLE: LazyLock<String> = LazyLock::new(cockpit_leptos::bundled_stylesheet);
static APP_CSS_ETAG: LazyLock<HeaderValue> =
    LazyLock::new(|| blake3_etag(APP_CSS_BUNDLE.as_bytes()));

static PKG_JS: &str = include_str!("../assets/pkg/cockpit_leptos.js");
static PKG_JS_ETAG: LazyLock<HeaderValue> = LazyLock::new(|| blake3_etag(PKG_JS.as_bytes()));

static PKG_WASM: &[u8] = include_bytes!("../assets/pkg/cockpit_leptos_bg.wasm");
static PKG_WASM_ETAG: LazyLock<HeaderValue> = LazyLock::new(|| blake3_etag(PKG_WASM));

const CSP_POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'unsafe-inline'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'";
const CACHE_CONTROL_PKG: &str = "public, max-age=3600, must-revalidate";

fn blake3_etag(bytes: &[u8]) -> HeaderValue {
    let hex = blake3::hash(bytes).to_hex();
    HeaderValue::from_str(&format!("\"{hex}\"")).expect("valid ASCII ETag")
}

fn base_security_headers(content_type: &'static str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP_POLICY),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), geolocation=(), microphone=()"),
    );
    headers
}

fn etag_matches(req_headers: &HeaderMap, current: &HeaderValue) -> bool {
    let Ok(cur_str) = current.to_str() else {
        return false;
    };
    let Some(inm) = req_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    inm.split(',')
        .map(str::trim)
        .any(|tag| tag == "*" || tag == cur_str || tag.strip_prefix("W/") == Some(cur_str))
}

fn cached_asset_response(
    req_headers: &HeaderMap,
    content_type: &'static str,
    etag: &HeaderValue,
    body: impl IntoResponse,
) -> Response {
    let mut headers = base_security_headers(content_type);
    headers.insert(header::ETAG, etag.clone());
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(CACHE_CONTROL_PKG),
    );
    if etag_matches(req_headers, etag) {
        return (StatusCode::NOT_MODIFIED, headers).into_response();
    }
    (StatusCode::OK, headers, body).into_response()
}

pub(crate) async fn get_index() -> Response {
    let mut headers = base_security_headers("text/html; charset=utf-8");
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    (
        StatusCode::OK,
        headers,
        cockpit_leptos::render_ssr_shell_html(),
    )
        .into_response()
}

pub(crate) async fn get_css(req_headers: HeaderMap) -> Response {
    cached_asset_response(
        &req_headers,
        "text/css; charset=utf-8",
        &APP_CSS_ETAG,
        APP_CSS_BUNDLE.as_str(),
    )
}

pub(crate) async fn get_pkg_js(req_headers: HeaderMap) -> Response {
    cached_asset_response(
        &req_headers,
        "application/javascript; charset=utf-8",
        &PKG_JS_ETAG,
        PKG_JS,
    )
}

pub(crate) async fn get_pkg_wasm(req_headers: HeaderMap) -> Response {
    cached_asset_response(&req_headers, "application/wasm", &PKG_WASM_ETAG, PKG_WASM)
}
