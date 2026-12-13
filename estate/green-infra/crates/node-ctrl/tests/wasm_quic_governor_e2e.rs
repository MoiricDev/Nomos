#![forbid(unsafe_code)]

use axum::http::{StatusCode, header};
use node_ctrl::governor_dto::{
    GovernorResponse, PressureTierDto, SampleIngestReq, TelemetryResponse,
};
use node_ctrl::lease::LeaseStore;
use node_ctrl::quic_svc::CtrlQuicHandler;
use node_ctrl::server::{CtrlConfig, CtrlState, build_router};
use node_ctrl::snapshot::RemoteClusterSnapshot;
use nomos_protocol::{ControlEnvelope, ControlOp, ControlTransportMetrics, TelemetryDatagram};
use nomos_protocol_quic::{PinnedIdentity, QuicControlNode};
use serde_json::json;
use std::net::{Ipv6Addr, SocketAddrV6};
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::test(flavor = "current_thread")]
async fn leptos_ssr_and_pkg_mtls_quic_reconciler_and_governor_e2e() {
    let state = Arc::new(CtrlState::new(
        CtrlConfig::default(),
        LeaseStore::open_in_memory().unwrap(),
    ));

    // Mandatory mTLS QUIC control-plane node with explicit client pin allowlist.
    let server_id = PinnedIdentity::generate(&["node-ctrl", "localhost", "::1"]).unwrap();
    let client_id = PinnedIdentity::generate(&["cockpit-client", "localhost", "::1"]).unwrap();
    let rogue_id = PinnedIdentity::generate(&["rogue-client", "localhost", "::1"]).unwrap();

    let bind = SocketAddrV6::new(Ipv6Addr::LOCALHOST, 0, 0, 0);
    let q_srv =
        QuicControlNode::bind_ipv6(bind, server_id, vec![client_id.sha256_bytes()]).unwrap();
    let q_addr = q_srv.local_addr().unwrap();
    let q_fp = q_srv.local_fingerprint_hex().to_owned();
    state
        .governor
        .attach_quic_node(Arc::new(q_srv.clone()))
        .await;

    let dg_state = Arc::clone(&state);
    let q_task = tokio::spawn(q_srv.serve(
        Arc::new(CtrlQuicHandler(Arc::clone(&state))),
        move |dgram| CtrlQuicHandler::on_datagram(&dg_state, dgram),
    ));

    let listener = TcpListener::bind("[::1]:0").await.unwrap();
    let http_addr = listener.local_addr().unwrap();
    let base_url = format!("http://[{}]:{}", http_addr.ip(), http_addr.port());
    let h_task =
        tokio::spawn(axum::serve(listener, build_router(Arc::clone(&state))).into_future());

    let http = reqwest::Client::new();

    // 1. Verify Jacquard Leptos hydrate SSR shell + ETag / 304 Not Modified on /pkg/*.
    let idx = http.get(&base_url).send().await.unwrap();
    assert_eq!(idx.status(), StatusCode::OK);
    assert!(idx.headers().contains_key(header::CONTENT_SECURITY_POLICY));
    assert_eq!(idx.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(idx.headers()[header::X_FRAME_OPTIONS], "DENY");
    let html = idx.text().await.unwrap();
    assert!(
        html.contains("/pkg/cockpit_leptos"),
        "SSR shell must embed HydrationScripts"
    );

    let css = http
        .get(format!("{base_url}/app.css"))
        .send()
        .await
        .unwrap();
    assert!(css.status().is_success());
    let pkg_js = http
        .get(format!("{base_url}/pkg/cockpit_leptos.js"))
        .send()
        .await
        .unwrap();
    assert!(pkg_js.status().is_success());
    let js_etag = pkg_js.headers()[header::ETAG].to_str().unwrap().to_owned();
    assert!(pkg_js.headers().contains_key(header::CACHE_CONTROL));
    let pkg_js_304 = http
        .get(format!("{base_url}/pkg/cockpit_leptos.js"))
        .header(header::IF_NONE_MATCH, &js_etag)
        .send()
        .await
        .unwrap();
    assert_eq!(pkg_js_304.status(), StatusCode::NOT_MODIFIED);

    let wasm = http
        .get(format!("{base_url}/pkg/cockpit_leptos_bg.wasm"))
        .send()
        .await
        .unwrap();
    assert_eq!(wasm.headers()[header::CONTENT_TYPE], "application/wasm");
    let wasm_etag = wasm.headers()[header::ETAG].to_str().unwrap().to_owned();
    let wasm_bytes = wasm.bytes().await.unwrap();
    assert!(wasm_bytes.starts_with(b"\0asm"), "valid wasm magic");
    assert!(
        wasm_bytes.len() <= 256_000,
        "hydrate islands WASM must be <= 256KB (got {})",
        wasm_bytes.len()
    );
    let wasm_304 = http
        .get(format!("{base_url}/pkg/cockpit_leptos_bg.wasm"))
        .header(header::IF_NONE_MATCH, &wasm_etag)
        .send()
        .await
        .unwrap();
    assert_eq!(wasm_304.status(), StatusCode::NOT_MODIFIED);

    // 2. Wrong server pin AND rogue unpinned client MUST both be rejected by mandatory mTLS!
    let rogue_node = QuicControlNode::client_ipv6(bind, rogue_id).unwrap();
    let wrong_server_pin = "0".repeat(64);
    assert!(
        rogue_node
            .connect_ipv6(q_addr, "node-ctrl", &wrong_server_pin)
            .await
            .is_err(),
        "wrong server SHA-256 pin must be rejected"
    );
    let rogue_probe = match rogue_node.connect_ipv6(q_addr, "node-ctrl", &q_fp).await {
        Err(_) => Err(()),
        Ok(conn) => conn
            .rpc(&ControlEnvelope {
                op: ControlOp::Status,
                plan_id: None,
                generation: 0,
                canon_digest_hex: "0".repeat(64),
                payload_json: "{}".into(),
            })
            .await
            .map(|_| ())
            .map_err(|_| ()),
    };
    assert!(
        rogue_probe.is_err(),
        "unpinned rogue client must be rejected by server mTLS"
    );

    // 3. Pinned mTLS client -> snapshot, diff, and real ReconcilerCore reconcile!
    let cli_node = QuicControlNode::client_ipv6(bind, client_id).unwrap();
    let conn = cli_node
        .connect_ipv6(q_addr, "node-ctrl", &q_fp)
        .await
        .expect("mTLS QUIC");

    let snap_reply = conn
        .rpc(&ControlEnvelope {
            op: ControlOp::Status,
            plan_id: None,
            generation: 0,
            canon_digest_hex: "0".repeat(64),
            payload_json: r#"{"action":"snapshot"}"#.into(),
        })
        .await
        .unwrap();
    assert!(snap_reply.ok);
    let snap: RemoteClusterSnapshot = serde_json::from_str(&snap_reply.payload_json).unwrap();
    assert_eq!(snap.targets.len(), 26);
    assert!(snap.targets.iter().all(|t| t.status == "Planned"));

    let rec_reply = conn
        .rpc(&ControlEnvelope {
            op: ControlOp::SubmitPlan,
            plan_id: Some("reconcile".into()),
            generation: 1,
            canon_digest_hex: "0".repeat(64),
            payload_json: r#"{"action":"reconcile","urn":"gcp.vm/node-ctrl"}"#.into(),
        })
        .await
        .unwrap();
    assert!(rec_reply.ok);
    let rec: RemoteClusterSnapshot = serde_json::from_str(&rec_reply.payload_json).unwrap();
    assert!(rec.targets.iter().all(|t| t.status == "Converged"));
    assert!(rec.targets.iter().all(|t| t.generation >= 1));

    // 4. Send RFC 9221 TelemetryDatagram over mTLS QUIC.
    conn.send_datagram(&TelemetryDatagram {
        node: "node-ctrl".into(),
        generation: 1,
        seq: 1,
        cpu_pressure_bps: 400,
        memory_pressure_bps: 300,
        io_pressure_bps: 100,
        active_leases: 0,
    })
    .unwrap();

    // 5. Critical pressure triggers proactive 503 lease admission guard via unified nomos-core governor.
    let crit_req = SampleIngestReq {
        timestamp_ns: 5_000_000_000,
        cpu_some_avg10_bps: 8_500,
        memory_used_bytes: 245 * 1024 * 1024,
        memory_total_bytes: 256 * 1024 * 1024,
        ..SampleIngestReq::default()
    };
    let sresp = http
        .post(format!("{base_url}/v1/governor/sample"))
        .json(&crit_req)
        .send()
        .await
        .unwrap();
    assert_eq!(sresp.status(), StatusCode::OK);

    let denied = http
        .post(format!("{base_url}/v1/leases"))
        .json(&json!({ "task_id": "oom-risk", "max_tokens": 128, "ttl_ms": 10000 }))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::SERVICE_UNAVAILABLE);

    // 6. Verify /v1/governor & /v1/telemetry reflect live mTLS QUIC stats & metron:// route.
    let gov: GovernorResponse = http
        .get(format!("{base_url}/v1/governor"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(gov.quic.rpc_calls >= 2);
    assert_eq!(gov.directive.tier, PressureTierDto::Critical);

    let tele: TelemetryResponse = http
        .get(format!("{base_url}/v1/telemetry"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(tele.quic.rpc_calls >= 2);

    let routes: serde_json::Value = http
        .get(format!("{base_url}/v1/ui/routes"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let routes_str = routes.to_string();
    assert!(routes_str.contains("metron://fd10:100::3/sandbox"));
    assert!(!routes_str.contains("bwrap://"));

    q_task.abort();
    h_task.abort();
}
