//! Local IPv6 `[::1]` daemon harness servers and optional live `spindle status` probe.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use drive_store::catalog::DriveCatalog;
use drive_store::client::{DriveHttpClient, PackedDriveStore};
use drive_store::oauth::SecretString;
use node_ctrl::lease::LeaseStore;
use node_ctrl::server::{CtrlConfig, CtrlState, build_router as build_ctrl_router};
use node_vcs::server::{VcsServerState, build_router as build_vcs_router};
use node_vcs::store::VcsStore;
use serde_json::json;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path as FsPath, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

struct MockObsState {
    records: AtomicU64,
    origins: Mutex<BTreeSet<String>>,
}

struct MockDrive {
    files: Mutex<HashMap<String, Vec<u8>>>,
    next_id: AtomicUsize,
    list_calls: Arc<AtomicUsize>,
}

pub(crate) struct SpawnedCluster {
    pub ctrl_url: String,
    pub vcs_url: String,
    pub obs_url: String,
    pub drive_list_calls: Arc<AtomicUsize>,
    pub server_tasks: Vec<JoinHandle<()>>,
}

pub(crate) async fn spawn_mock_servers(
    root: &FsPath,
    creds_dir: PathBuf,
) -> Result<SpawnedCluster, String> {
    let mut server_tasks = Vec::with_capacity(4);

    let list_calls = Arc::new(AtomicUsize::new(0));
    let drive_state = Arc::new(MockDrive {
        files: Mutex::new(HashMap::new()),
        next_id: AtomicUsize::new(1),
        list_calls: Arc::clone(&list_calls),
    });
    let drive_app = Router::new()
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
                    let fid = format!("sim-gd-{id}");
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
        .with_state(drive_state);

    let d_listener = TcpListener::bind("[::1]:0")
        .await
        .map_err(|e| e.to_string())?;
    let d_addr = d_listener.local_addr().map_err(|e| e.to_string())?;
    let drive_url = format!("http://[{}]:{}", d_addr.ip(), d_addr.port());
    server_tasks.push(tokio::spawn(async move {
        let _ = axum::serve(d_listener, drive_app).await;
    }));

    let leases = LeaseStore::open(root.join("leases.sqlite")).map_err(|e| e.to_string())?;
    let ctrl_state = Arc::new(CtrlState::new(
        CtrlConfig {
            project_id: "moiric".into(),
            credentials_dir: Some(creds_dir),
            llm_credential_name: "llm-api-key".into(),
            upstream_llm_url: None,
            ..CtrlConfig::default()
        },
        leases,
    ));
    let c_listener = TcpListener::bind("[::1]:0")
        .await
        .map_err(|e| e.to_string())?;
    let c_addr = c_listener.local_addr().map_err(|e| e.to_string())?;
    let ctrl_url = format!("http://[{}]:{}", c_addr.ip(), c_addr.port());
    server_tasks.push(tokio::spawn(async move {
        let _ = axum::serve(c_listener, build_ctrl_router(ctrl_state)).await;
    }));

    let catalog = DriveCatalog::open(root.join("vcs-catalog.sqlite")).map_err(|e| e.to_string())?;
    let d_http = DriveHttpClient::new(&drive_url, SecretString::new("sim-drive-token"))
        .map_err(|e| e.to_string())?;
    let packed = PackedDriveStore::new(catalog, d_http, 4 * 1024 * 1024, 17);
    let vcs_store =
        VcsStore::open(Some(&root.join("vcs-refs.sqlite")), packed).map_err(|e| e.to_string())?;
    let vcs_state = Arc::new(VcsServerState::new(
        vcs_store,
        Some(format!("{ctrl_url}/v1/ci/push")),
    ));
    let v_listener = TcpListener::bind("[::1]:0")
        .await
        .map_err(|e| e.to_string())?;
    let v_addr = v_listener.local_addr().map_err(|e| e.to_string())?;
    let vcs_url = format!("http://[{}]:{}", v_addr.ip(), v_addr.port());
    server_tasks.push(tokio::spawn(async move {
        let _ = axum::serve(v_listener, build_vcs_router(vcs_state)).await;
    }));

    let obs_state = Arc::new(MockObsState {
        records: AtomicU64::new(0),
        origins: Mutex::new(BTreeSet::new()),
    });
    let obs_app = Router::new()
        .route(
            "/v1/custody/ingest",
            post(|State(s): State<Arc<MockObsState>>, Json(v): Json<serde_json::Value>| async move {
                if let Some(o) = v.get("origin").and_then(|x| x.as_str()) {
                    s.origins.lock().unwrap().insert(o.to_owned());
                }
                let seq = s.records.fetch_add(1, Ordering::SeqCst) + 1;
                (StatusCode::OK, Json(json!({ "canonical_through": seq, "lag": 0 })))
            }),
        )
        .route(
            "/v1/custody/status",
            get(|State(s): State<Arc<MockObsState>>| async move {
                let rec = s.records.load(Ordering::SeqCst);
                let origins = s.origins.lock().unwrap().len();
                (
                    StatusCode::OK,
                    Json(json!({ "records": rec, "canonical_through": rec, "lag": 0, "origins": origins })),
                )
            }),
        )
        .with_state(obs_state);
    let o_listener = TcpListener::bind("[::1]:0")
        .await
        .map_err(|e| e.to_string())?;
    let o_addr = o_listener.local_addr().map_err(|e| e.to_string())?;
    let obs_url = format!("http://[{}]:{}", o_addr.ip(), o_addr.port());
    server_tasks.push(tokio::spawn(async move {
        let _ = axum::serve(o_listener, obs_app).await;
    }));

    Ok(SpawnedCluster {
        ctrl_url,
        vcs_url,
        obs_url,
        drive_list_calls: list_calls,
        server_tasks,
    })
}

/// Optional non-fatal live `spindle status <socket>` probe when `spindle` is present on PATH/HOME.
pub(crate) async fn probe_live_spindle() -> Option<String> {
    let bin = resolve_spindle_bin()?;
    let sock = resolve_spindle_socket()?;
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg("status")
        .arg(&sock)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = tokio::time::timeout(Duration::from_secs(2), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let st = v.get("status")?;
    let origin = st
        .get("origin")
        .and_then(|x| x.as_str())
        .unwrap_or("spindle");
    let origin_short: String = origin.chars().take(20).collect();
    let records = st.get("records").and_then(|x| x.as_u64()).unwrap_or(0);
    let highest = st
        .get("highest_record_id")
        .and_then(|x| x.as_u64())
        .unwrap_or(records);
    let canonical = st
        .get("canonical_through")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let lag = highest.saturating_sub(canonical);
    Some(format!(
        "Live spindle status ({origin_short}): {records} rec, canonical={canonical}, lag={lag}"
    ))
}

fn resolve_spindle_bin() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("SPINDLE_BIN") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join("spindle");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let local = PathBuf::from(home).join(".local/bin/spindle");
        if local.is_file() {
            return Some(local);
        }
    }
    None
}

fn resolve_spindle_socket() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("SPINDLE_SOCKET") {
        let p = PathBuf::from(explicit);
        if p.exists() {
            return Some(p);
        }
    }
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        let cand = PathBuf::from(runtime).join("spindle/spindle.sock");
        if cand.exists() {
            return Some(cand);
        }
    }
    None
}
