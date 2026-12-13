use agent_harness::fsm::AgentState;
use agent_harness::runner::{HarnessConfig, execute_task};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use drive_store::catalog::DriveCatalog;
use drive_store::client::{DriveHttpClient, PackedDriveStore};
use drive_store::oauth::SecretString;
use infra_ui::backend::{InfraBackend, RemoteHttpBackend};
use infra_ui::quic_backend::RemoteQuicBackend;
use infra_ui::snapshot::TargetStatus;
use node_ctrl::lease::{LeaseStore, MintedLease};
use node_ctrl::quic_svc::CtrlQuicHandler;
use node_ctrl::server::{CtrlConfig, CtrlState, build_router as build_ctrl_router};
use node_vcs::server::{BlobPutResp, PushResp, VcsServerState, build_router as build_vcs_router};
use node_vcs::store::{CommitRef, VcsStore};
use nomos_protocol::ControlTransportMetrics;
use nomos_protocol_quic::{PinnedIdentity, QuicControlNode};
use serde_json::json;
use std::collections::HashMap;
use std::net::{Ipv6Addr, SocketAddrV6};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

struct MockDrive {
    files: Mutex<HashMap<String, Vec<u8>>>,
    next_id: AtomicUsize,
    list_calls: AtomicUsize,
}

async fn spawn_mock_drive() -> (String, Arc<MockDrive>) {
    let st = Arc::new(MockDrive {
        files: Mutex::new(HashMap::new()),
        next_id: AtomicUsize::new(1),
        list_calls: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route(
            "/upload/drive/v3/files",
            post(|State(s): State<Arc<MockDrive>>| async move {
                let id = s.next_id.fetch_add(1, Ordering::SeqCst);
                let mut h = HeaderMap::new();
                h.insert("location", format!("/upload/session/{id}").parse().unwrap());
                (StatusCode::OK, h)
            }),
        )
        .route(
            "/upload/session/{id}",
            put(
                |Path(id): Path<String>, State(s): State<Arc<MockDrive>>, body: Bytes| async move {
                    let fid = format!("e2e-file-{id}");
                    s.files.lock().unwrap().insert(fid.clone(), body.to_vec());
                    (StatusCode::OK, Json(json!({ "id": fid })))
                },
            ),
        )
        .route(
            "/drive/v3/files/{id}",
            get(
                |Path(id): Path<String>, State(s): State<Arc<MockDrive>>| async move {
                    match s.files.lock().unwrap().get(&id).cloned() {
                        Some(b) => (StatusCode::OK, b),
                        None => (StatusCode::NOT_FOUND, Vec::new()),
                    }
                },
            ),
        )
        .route(
            "/drive/v3/files",
            get(|State(s): State<Arc<MockDrive>>| async move {
                s.list_calls.fetch_add(1, Ordering::SeqCst);
                StatusCode::FORBIDDEN
            }),
        )
        .with_state(Arc::clone(&st));

    let listener = TcpListener::bind("[::1]:0")
        .await
        .expect("bind mock drive IPv6");
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://[{}]:{}", addr.ip(), addr.port()), st)
}

#[tokio::test]
async fn full_ipv6_loopback_substrate_ctrl_vcs_bwrap_and_ui_backend() {
    let tmp = std::env::temp_dir().join(format!("green-infra-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let creds_dir = tmp.join("creds");
    let work_dir = tmp.join("agent-work");
    std::fs::create_dir_all(&creds_dir).unwrap();
    std::fs::write(
        creds_dir.join("llm-api-key"),
        "sk-loadcredential-only-never-leaked\n",
    )
    .unwrap();

    // 1. Start IPv6 mock Drive server.
    let (drive_url, drive_mock) = spawn_mock_drive().await;

    // 2. Start node-ctrl on [::1]:0 with systemd LoadCredential directory.
    let ctrl_state = Arc::new(CtrlState::new(
        CtrlConfig {
            project_id: "moiric".into(),
            credentials_dir: Some(creds_dir),
            llm_credential_name: "llm-api-key".into(),
            upstream_llm_url: None,
            ..CtrlConfig::default()
        },
        LeaseStore::open(tmp.join("leases.sqlite")).unwrap(),
    ));
    let ctrl_listener = TcpListener::bind("[::1]:0").await.unwrap();
    let ctrl_addr = ctrl_listener.local_addr().unwrap();
    let ctrl_url = format!("http://[{}]:{}", ctrl_addr.ip(), ctrl_addr.port());
    tokio::spawn(
        axum::serve(ctrl_listener, build_ctrl_router(Arc::clone(&ctrl_state))).into_future(),
    );

    // 3. Start node-vcs on [::1]:0 wired to PackedDriveStore + node-ctrl CI webhook.
    let catalog = DriveCatalog::open(tmp.join("vcs-catalog.sqlite")).unwrap();
    let drive_http =
        DriveHttpClient::new(&drive_url, SecretString::new("drive-file-token")).unwrap();
    let packed = PackedDriveStore::new(catalog, drive_http, 4 * 1024 * 1024, 7);
    let vcs_store = VcsStore::open(Some(&tmp.join("vcs-refs.sqlite")), packed).unwrap();
    let vcs_state = Arc::new(VcsServerState::new(
        vcs_store,
        Some(format!("{ctrl_url}/v1/ci/push")),
    ));
    let vcs_listener = TcpListener::bind("[::1]:0").await.unwrap();
    let vcs_addr = vcs_listener.local_addr().unwrap();
    let vcs_url = format!("http://[{}]:{}", vcs_addr.ip(), vcs_addr.port());
    tokio::spawn(axum::serve(vcs_listener, build_vcs_router(vcs_state)).into_future());

    let http = reqwest::Client::new();

    // 4. Push >8 KiB blob (packed to Drive) + two rapid commits on same ChangeId -> Spot CI superseding!
    let large_blob = vec![0xABu8; 16 * 1024];
    let put_resp: BlobPutResp = http
        .post(format!("{vcs_url}/v1/blobs"))
        .body(large_blob.clone())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let fetched = http
        .get(format!("{vcs_url}/v1/blobs/{}", put_resp.hash_hex))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(fetched.as_ref(), large_blob.as_slice());
    assert_eq!(drive_mock.list_calls.load(Ordering::SeqCst), 0);

    for commit_id in ["commit-v1", "commit-v2"] {
        let push_resp: PushResp = http
            .post(format!("{vcs_url}/v1/push"))
            .json(&CommitRef {
                repo: "green-infra".into(),
                bookmark: "main".into(),
                change_id: "zrwsxxtx".into(),
                commit_id: commit_id.into(),
                tree_blob_hash: put_resp.hash_hex.clone(),
            })
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(push_resp.accepted && push_resp.ci_notified);
    }
    assert_eq!(
        ctrl_state.ci.lock().await.active_count(),
        1,
        "older Spot job MUST be superseded"
    );

    // 5. Mint lease, run real /usr/bin/bwrap sandboxed agent-harness -> succeeds; revoke -> 401 rejected!
    let lease: MintedLease = http
        .post(format!("{ctrl_url}/v1/leases"))
        .json(&json!({ "task_id": "e2e-task", "max_tokens": 512, "ttl_ms": 60_000 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let mut cfg = HarnessConfig::new(&ctrl_url, &lease.bearer_token, work_dir);
    cfg.trampoline_bin = Some(std::path::PathBuf::from(env!("CARGO_BIN_EXE_metron-jail")));
    let fsm_ok = execute_task(
        &cfg,
        "verify isolated bwrap workspace".into(),
        vec![
            "/bin/sh".into(),
            "-c".into(),
            "pwd && test -z \"$CREDENTIALS_DIRECTORY\"".into(),
        ],
    )
    .await
    .unwrap();
    match &fsm_ok.state {
        AgentState::Completed { summary } => {
            assert!(summary.contains("brokered-response"));
            assert!(!summary.contains("sk-loadcredential"));
        }
        other => panic!("expected Completed agent state, got {other:?}"),
    }

    // Revoke lease and confirm agent receives HTTP 401 failure.
    let del = http
        .delete(format!("{ctrl_url}/v1/leases/{}", lease.lease_id))
        .send()
        .await
        .unwrap();
    assert_eq!(del.status(), StatusCode::NO_CONTENT);
    let fsm_revoked = execute_task(
        &cfg,
        "should reject".into(),
        vec!["/bin/echo".into(), "hi".into()],
    )
    .await
    .unwrap();
    assert!(
        matches!(fsm_revoked.state, AgentState::Failed { ref reason } if reason.contains("401"))
    );

    // 6. Connect infra-ui RemoteHttpBackend to live node-ctrl and assert honest metrics + reconcile.
    let ui_backend = RemoteHttpBackend::new(&ctrl_url).unwrap();
    let snap = ui_backend.fetch_snapshot().await.unwrap();
    assert_eq!(snap.project_id, "moiric");
    assert_eq!(snap.targets.len(), 26);
    assert_eq!(snap.total_monthly_cents, 3617);
    let obs_target = snap
        .targets
        .iter()
        .find(|t| t.urn == "gcp.vm/node-observability")
        .unwrap();
    assert_eq!(obs_target.endpoint.as_deref(), Some("[fd10:100::4]:17440"));
    let ctrl_target = snap
        .targets
        .iter()
        .find(|t| t.urn == "gcp.vm/node-ctrl")
        .unwrap();
    assert_eq!(
        ctrl_target.latency_ms, None,
        "initial snapshot must not fabricate latency"
    );
    assert_eq!(ctrl_target.upstream.len(), 5);
    assert_eq!(ctrl_target.downstream, vec!["wg.peer/node-ctrl"]);

    let diffed = ui_backend
        .run_diff("gcp.vm/node-ctrl".into())
        .await
        .unwrap();
    let ctrl_after_diff = diffed
        .targets
        .iter()
        .find(|t| t.urn == "gcp.vm/node-ctrl")
        .unwrap();
    assert!(
        ctrl_after_diff.latency_ms.is_some(),
        "live probe should record real RTT"
    );

    let reconciled = ui_backend
        .run_reconcile("gcp.vm/node-ctrl".into())
        .await
        .unwrap();
    assert!(
        reconciled
            .targets
            .iter()
            .all(|t| t.status == TargetStatus::Converged)
    );

    // 7. Connect infra-ui RemoteQuicBackend over Nomos mandatory-mTLS IPv6 QUIC with mutual SHA-256 pins.
    let srv_id = PinnedIdentity::generate(&["node-ctrl", "localhost", "::1"]).unwrap();
    let cli_id = PinnedIdentity::generate(&["infra-ui", "localhost", "::1"]).unwrap();
    let q_bind = SocketAddrV6::new(Ipv6Addr::LOCALHOST, 0, 0, 0);
    let q_srv = QuicControlNode::bind_ipv6(q_bind, srv_id, vec![cli_id.sha256_bytes()]).unwrap();
    let q_addr = q_srv.local_addr().unwrap();
    let q_fp = q_srv.local_fingerprint_hex().to_owned();
    ctrl_state
        .governor
        .attach_quic_node(Arc::new(q_srv.clone()))
        .await;
    let dg_state = Arc::clone(&ctrl_state);
    let q_task = tokio::spawn(q_srv.serve(
        Arc::new(CtrlQuicHandler(Arc::clone(&ctrl_state))),
        move |dgram| CtrlQuicHandler::on_datagram(&dg_state, dgram),
    ));

    // Verify missing fp= pin is rejected before dialing!
    assert!(RemoteQuicBackend::new(format!("quic://{q_addr}")).is_err());

    let quic_backend =
        RemoteQuicBackend::new_with_identity(format!("quic://{q_addr}?fp={q_fp}"), cli_id).unwrap();
    let q_snap = quic_backend.fetch_snapshot().await.unwrap();
    assert_eq!(q_snap.targets.len(), 26);
    assert!(
        q_snap
            .targets
            .iter()
            .any(|t| t.urn == "gcp.vm/node-ctrl" && t.latency_ms.is_some())
    );
    q_task.abort();

    let _ = std::fs::remove_dir_all(&tmp);
}
