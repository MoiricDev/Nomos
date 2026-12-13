#![forbid(unsafe_code)]

use axum::http::{StatusCode, header};
use node_ctrl::lease::LeaseStore;
use node_ctrl::server::{CtrlConfig, CtrlState, build_router};
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::test(flavor = "current_thread")]
async fn node_ctrl_serves_leptos_ssr_css_and_pkg_wasm_with_strict_csp() {
    let state = Arc::new(CtrlState::new(
        CtrlConfig::default(),
        LeaseStore::open_in_memory().expect("in-memory lease store"),
    ));
    let listener = TcpListener::bind("[::1]:0").await.expect("bind tcp");
    let addr = listener.local_addr().expect("local addr");
    let base = format!("http://[{}]:{}", addr.ip(), addr.port());
    let server = tokio::spawn(axum::serve(listener, build_router(state)).into_future());

    let http = reqwest::Client::new();

    let idx = http.get(&base).send().await.expect("GET /");
    assert_eq!(idx.status(), StatusCode::OK);
    let csp = idx.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    assert!(csp.contains("wasm-unsafe-eval"));
    assert!(csp.contains("style-src 'self'"));
    let html = idx.text().await.expect("index html");
    assert!(html.contains("id=\"cockpit-root\""));
    assert!(html.contains("/app.css"));
    assert!(
        html.contains("/pkg/cockpit_leptos.js"),
        "SSR shell must include Leptos <HydrationScripts options islands=true/>"
    );
    assert!(html.contains("<nav"));
    assert!(html.contains("<main"));
    assert!(html.contains("<aside"));

    let css = http
        .get(format!("{base}/app.css"))
        .send()
        .await
        .expect("GET /app.css");
    assert_eq!(css.status(), StatusCode::OK);
    let css_text = css.text().await.expect("css text");
    assert!(css_text.contains("@layer reset, tokens, base, layout, components, utilities;"));
    assert!(css_text.contains("@layer layout"));
    assert!(css_text.contains("@layer components"));

    let pkg_js = http
        .get(format!("{base}/pkg/cockpit_leptos.js"))
        .send()
        .await
        .expect("GET /pkg/cockpit_leptos.js");
    assert_eq!(pkg_js.status(), StatusCode::OK);
    let js_etag = pkg_js.headers()[header::ETAG].to_str().unwrap().to_owned();
    assert!(js_etag.starts_with('"') && js_etag.ends_with('"') && js_etag.len() == 66);
    assert!(pkg_js.headers().contains_key(header::CACHE_CONTROL));
    assert!(pkg_js.text().await.unwrap().contains("__wbg_init"));

    let pkg_js_304 = http
        .get(format!("{base}/pkg/cockpit_leptos.js"))
        .header(header::IF_NONE_MATCH, &js_etag)
        .send()
        .await
        .expect("conditional GET /pkg/cockpit_leptos.js");
    assert_eq!(pkg_js_304.status(), StatusCode::NOT_MODIFIED);

    let pkg_wasm = http
        .get(format!("{base}/pkg/cockpit_leptos_bg.wasm"))
        .send()
        .await
        .expect("GET /pkg/cockpit_leptos_bg.wasm");
    assert_eq!(pkg_wasm.status(), StatusCode::OK);
    assert_eq!(pkg_wasm.headers()[header::CONTENT_TYPE], "application/wasm");
    let wasm_etag = pkg_wasm.headers()[header::ETAG]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(wasm_etag.starts_with('"') && wasm_etag.ends_with('"') && wasm_etag.len() == 66);
    assert!(pkg_wasm.headers().contains_key(header::CACHE_CONTROL));
    let bytes = pkg_wasm.bytes().await.expect("wasm bytes");
    assert!(bytes.starts_with(b"\0asm"), "valid wasm magic");
    assert!(
        bytes.len() > 100_000 && bytes.len() <= 256_000,
        "expected hydrate islands wasm bundle (100KB..=256KB), got {} B",
        bytes.len()
    );

    let pkg_wasm_304 = http
        .get(format!("{base}/pkg/cockpit_leptos_bg.wasm"))
        .header(header::IF_NONE_MATCH, &wasm_etag)
        .send()
        .await
        .expect("conditional GET /pkg/cockpit_leptos_bg.wasm");
    assert_eq!(pkg_wasm_304.status(), StatusCode::NOT_MODIFIED);

    server.abort();
}
