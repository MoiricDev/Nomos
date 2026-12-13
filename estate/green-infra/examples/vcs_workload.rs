#![forbid(unsafe_code)]

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use node_ctrl::lease::LeaseStore;
use node_ctrl::server::{CtrlConfig, CtrlState, build_router as build_ctrl_router};
use node_vcs::server::{BlobPutResp, PushResp};
use node_vcs::store::CommitRef;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path as FsPath, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;

struct MockDrive {
    files: Mutex<HashMap<String, Vec<u8>>>,
    bundle_sizes: Mutex<Vec<usize>>,
    next_id: AtomicUsize,
    list_calls: AtomicUsize,
    downloads: AtomicUsize,
    downloaded_bytes: AtomicUsize,
    grnb0002_count: AtomicUsize,
}

async fn spawn_mock_drive() -> (String, Arc<MockDrive>) {
    let st = Arc::new(MockDrive {
        files: Mutex::new(HashMap::new()),
        bundle_sizes: Mutex::new(Vec::new()),
        next_id: AtomicUsize::new(1),
        list_calls: AtomicUsize::new(0),
        downloads: AtomicUsize::new(0),
        downloaded_bytes: AtomicUsize::new(0),
        grnb0002_count: AtomicUsize::new(0),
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
                    let fid = format!("vcs-bundle-{id}");
                    if body.starts_with(b"GRNB0002") {
                        s.grnb0002_count.fetch_add(1, Ordering::SeqCst);
                    }
                    s.bundle_sizes.lock().unwrap().push(body.len());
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
                        Some(b) => {
                            s.downloads.fetch_add(1, Ordering::SeqCst);
                            s.downloaded_bytes.fetch_add(b.len(), Ordering::SeqCst);
                            (StatusCode::OK, b)
                        }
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
    let l = TcpListener::bind("[::1]:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    (format!("http://[{}]:{}", a.ip(), a.port()), st)
}

fn arg_val(flag: &str) -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == flag
            && let Some(v) = args.next()
        {
            return PathBuf::from(v);
        }
    }
    panic!("missing required flag {flag}");
}

fn pct(sorted: &[u64], num: usize, den: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) * num) / den;
    sorted[idx]
}

fn stats_json(vals: &mut [u64]) -> Value {
    vals.sort_unstable();
    let sum: u128 = vals.iter().map(|&v| u128::from(v)).sum();
    let avg = if vals.is_empty() {
        0
    } else {
        (sum / vals.len() as u128) as u64
    };
    json!({
        "count": vals.len(), "avg_us": avg / 1000,
        "p50_us": pct(vals, 50, 100) / 1000, "p95_us": pct(vals, 95, 100) / 1000,
        "p99_us": pct(vals, 99, 100) / 1000, "max_us": vals.last().copied().unwrap_or(0) / 1000
    })
}

fn emit_obs(obs_path: &FsPath, op: &str, status: &str, dur_ns: u64, bytes: usize, extra: Value) {
    let ts_ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let rec = json!({ "ts_unix_ns": ts_ns, "op": op, "status": status, "duration_ns": dur_ns, "bytes": bytes, "extra": extra });
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(obs_path) {
        let _ = writeln!(f, "{rec}");
    }
}

fn read_proc_kv(path: &str) -> BTreeMap<String, u64> {
    let mut m = BTreeMap::new();
    if let Ok(raw) = std::fs::read_to_string(path) {
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once(':') {
                let num = v
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok());
                if let Some(n) = num {
                    m.insert(k.trim().to_owned(), n);
                }
            }
        }
    }
    m
}

fn jj_show(repo: &FsPath, rev: &str, file: &str) -> Vec<u8> {
    let out = Command::new("jj")
        .current_dir(repo)
        .args(["file", "show", "--ignore-working-copy", "-r", rev, file])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "jj file show {rev}:{file} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

#[tokio::main]
async fn main() {
    let repo_dir = arg_val("--repo");
    let commits_path = arg_val("--commits");
    let data_dir = arg_val("--data-dir");
    let vcs_bin = arg_val("--vcs-bin");
    let report_path = arg_val("--report");
    let obs_path = arg_val("--obs-log");
    let _ = std::fs::remove_file(&obs_path);
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();

    let (drive_url, drive_st) = spawn_mock_drive().await;
    let ctrl_state = Arc::new(CtrlState::new(
        CtrlConfig::default(),
        LeaseStore::open(data_dir.join("ctrl-leases.sqlite")).unwrap(),
    ));
    let ctrl_l = TcpListener::bind("[::1]:0").await.unwrap();
    let ctrl_url = format!(
        "http://[{}]:{}",
        ctrl_l.local_addr().unwrap().ip(),
        ctrl_l.local_addr().unwrap().port()
    );
    tokio::spawn(async move {
        let _ = axum::serve(ctrl_l, build_ctrl_router(ctrl_state)).await;
    });

    let probe_l = std::net::TcpListener::bind("[::1]:0").unwrap();
    let vcs_port = probe_l.local_addr().unwrap().port();
    drop(probe_l);
    let vcs_url = format!("http://[::1]:{vcs_port}");
    let mut vcs_child = Command::new(&vcs_bin)
        .args([
            "--bind",
            &format!("[::1]:{vcs_port}"),
            "--data-dir",
            data_dir.to_str().unwrap(),
            "--drive-url",
            &drive_url,
            "--ctrl-ci-webhook",
            &format!("{ctrl_url}/v1/ci/push"),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn node-vcs");

    let http = reqwest::Client::new();
    let boot_t0 = Instant::now();
    loop {
        if let Ok(r) = http.get(format!("{vcs_url}/health")).send().await
            && r.status().is_success()
        {
            break;
        }
        assert!(
            boot_t0.elapsed() < Duration::from_secs(5),
            "node-vcs health timeout"
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    let boot_ns = boot_t0.elapsed().as_nanos() as u64;

    let raw_commits = std::fs::read_to_string(&commits_path).unwrap();
    let commits: Vec<Value> = raw_commits
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    let mut content_cache: HashMap<Vec<u8>, String> = HashMap::new();
    let mut path_latest: HashMap<String, (Vec<u8>, String)> = HashMap::new();
    let mut put_ns_inline = Vec::new();
    let mut put_ns_packed = Vec::new();
    let mut push_ns = Vec::new();
    let mut unique_raw_bytes = 0usize;
    let mut inline_raw_bytes = 0usize;
    let mut packed_raw_bytes = 0usize;
    let mut total_pushes = 0usize;

    for (idx, c) in commits.iter().enumerate() {
        let rev = c["commit_id"].as_str().unwrap();
        let ch = c["change_id"].as_str().unwrap();
        let bm = c["bookmark"].as_str().unwrap();
        let mut tree: BTreeMap<String, String> = BTreeMap::new();
        for fval in c["files"].as_array().unwrap() {
            let fpath = fval.as_str().unwrap();
            let bytes = jj_show(&repo_dir, rev, fpath);
            let hash_hex = if let Some(existing) = content_cache.get(&bytes) {
                existing.clone()
            } else {
                let t0 = Instant::now();
                let resp: BlobPutResp = http
                    .post(format!("{vcs_url}/v1/blobs"))
                    .body(bytes.clone())
                    .send()
                    .await
                    .unwrap()
                    .json()
                    .await
                    .unwrap();
                let ns = t0.elapsed().as_nanos() as u64;
                unique_raw_bytes += bytes.len();
                if bytes.len() <= 8192 {
                    put_ns_inline.push(ns);
                    inline_raw_bytes += bytes.len();
                } else {
                    put_ns_packed.push(ns);
                    packed_raw_bytes += bytes.len();
                }
                emit_obs(
                    &obs_path,
                    "put_blob",
                    "ok",
                    ns,
                    bytes.len(),
                    json!({"file": fpath, "tier": if bytes.len() <= 8192 { "inline" } else { "packed" }}),
                );
                content_cache.insert(bytes.clone(), resp.hash_hex.clone());
                resp.hash_hex
            };
            path_latest.insert(fpath.to_owned(), (bytes, hash_hex.clone()));
            tree.insert(fpath.to_owned(), hash_hex);
        }
        let tree_bytes = serde_json::to_vec(&tree).unwrap();
        let t_tree = Instant::now();
        let tree_resp: BlobPutResp = http
            .post(format!("{vcs_url}/v1/blobs"))
            .body(tree_bytes.clone())
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        put_ns_inline.push(t_tree.elapsed().as_nanos() as u64);
        unique_raw_bytes += tree_bytes.len();
        inline_raw_bytes += tree_bytes.len();

        let seq: Vec<String> = if idx == 1 {
            vec![format!("{rev}-draft1"), rev.to_owned()]
        } else {
            vec![rev.to_owned()]
        };
        for cm_id in seq {
            let tp = Instant::now();
            let p_resp: PushResp = http
                .post(format!("{vcs_url}/v1/push"))
                .json(&CommitRef {
                    repo: "throwaway-vcs-repo".into(),
                    bookmark: bm.into(),
                    change_id: ch.into(),
                    commit_id: cm_id.clone(),
                    tree_blob_hash: tree_resp.hash_hex.clone(),
                })
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            assert!(p_resp.accepted && p_resp.ci_notified);
            let ns = tp.elapsed().as_nanos() as u64;
            push_ns.push(ns);
            total_pushes += 1;
            emit_obs(
                &obs_path,
                "push_commit",
                "ok",
                ns,
                tree_bytes.len(),
                json!({"bookmark": bm, "change_id": ch, "commit_id": cm_id}),
            );
        }
    }

    // Phase B: Re-push dedup test (4 inline + 4 packed)
    let up_before_inline = drive_st.bundle_sizes.lock().unwrap().len();
    for k in ["Cargo.toml", "README.md", "src/lib.rs", "src/main.rs"] {
        let (b, h) = &path_latest[k];
        let r: BlobPutResp = http
            .post(format!("{vcs_url}/v1/blobs"))
            .body(b.clone())
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(&r.hash_hex, h);
    }
    let up_after_inline = drive_st.bundle_sizes.lock().unwrap().len();
    for k in [
        "src/table.rs",
        "assets/events.jsonl",
        "assets/trace_128k.log",
        "assets/structured_256k.bin",
    ] {
        let (b, h) = &path_latest[k];
        let r: BlobPutResp = http
            .post(format!("{vcs_url}/v1/blobs"))
            .body(b.clone())
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(&r.hash_hex, h);
    }
    let up_after_packed = drive_st.bundle_sizes.lock().unwrap().len();

    // Phase C: Clean clone verification
    let refs: Vec<CommitRef> = http
        .get(format!("{vcs_url}/v1/refs/throwaway-vcs-repo"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(refs.len(), 2);
    let mut clone_verified_files = 0usize;
    let mut clone_bytes = 0usize;
    let tc = Instant::now();
    for r in &refs {
        let tb = http
            .get(format!("{vcs_url}/v1/blobs/{}", r.tree_blob_hash))
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let tree: BTreeMap<String, String> = serde_json::from_slice(&tb).unwrap();
        for (fpath, h) in &tree {
            let got = http
                .get(format!("{vcs_url}/v1/blobs/{h}"))
                .send()
                .await
                .unwrap()
                .bytes()
                .await
                .unwrap();
            assert_eq!(
                got.as_ref(),
                path_latest[fpath].0.as_slice(),
                "hash/byte mismatch on {fpath}"
            );
            clone_verified_files += 1;
            clone_bytes += got.len();
        }
    }
    let clone_ns = tc.elapsed().as_nanos() as u64;

    // Phase D: 60-read burst benchmark
    let sample_keys = [
        "Cargo.toml",
        "src/table.rs",
        "assets/events.jsonl",
        "assets/trace_128k.log",
        "assets/structured_256k.bin",
        "assets/entropy_512k.bin",
    ];
    let mut read_ns = Vec::with_capacity(60);
    let mut burst_bytes = 0usize;
    let tb0 = Instant::now();
    for i in 0..60usize {
        let k = sample_keys[i % sample_keys.len()];
        let (orig, h) = &path_latest[k];
        let tr = Instant::now();
        let got = http
            .get(format!("{vcs_url}/v1/blobs/{h}"))
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        assert_eq!(got.len(), orig.len());
        let ns = tr.elapsed().as_nanos() as u64;
        read_ns.push(ns);
        burst_bytes += got.len();
        emit_obs(
            &obs_path,
            "get_blob",
            "ok",
            ns,
            got.len(),
            json!({"file": k}),
        );
    }
    let burst_total_ns = tb0.elapsed().as_nanos() as u64;

    let pid = vcs_child.id();
    let proc_status = read_proc_kv(&format!("/proc/{pid}/status"));
    let proc_io = read_proc_kv(&format!("/proc/{pid}/io"));
    let _ = vcs_child.kill();
    let _ = vcs_child.wait();

    let bundles = drive_st.bundle_sizes.lock().unwrap().clone();
    let total_drive_bytes: usize = bundles.iter().sum();
    let db_sizes: BTreeMap<String, u64> = [
        "refs.sqlite",
        "refs.sqlite-wal",
        "catalog.sqlite",
        "catalog.sqlite-wal",
    ]
    .into_iter()
    .filter_map(|f| {
        std::fs::metadata(data_dir.join(f))
            .ok()
            .map(|m| (f.to_owned(), m.len()))
    })
    .collect();

    let report = json!({
        "boot_ready_us": boot_ns / 1000, "commits_in_repo": commits.len(), "total_pushes": total_pushes,
        "unique_blobs": content_cache.len(), "unique_raw_bytes": unique_raw_bytes,
        "inline_raw_bytes": inline_raw_bytes, "packed_raw_bytes": packed_raw_bytes,
        "put_inline_latency": stats_json(&mut put_ns_inline), "put_packed_latency": stats_json(&mut put_ns_packed),
        "push_latency": stats_json(&mut push_ns),
        "dedup_inline_drive_delta": up_after_inline - up_before_inline,
        "dedup_packed_drive_delta": up_after_packed - up_after_inline,
        "clone_verified_files": clone_verified_files, "clone_bytes": clone_bytes, "clone_ms": clone_ns as f64 / 1e6,
        "burst_reads": 60, "burst_bytes": burst_bytes, "burst_total_ms": burst_total_ns as f64 / 1e6,
        "burst_mib_s": (burst_bytes as f64 / 1_048_576.0) / (burst_total_ns as f64 / 1e9),
        "read_latency": stats_json(&mut read_ns),
        "drive": {
            "uploads": bundles.len(), "grnb0002_bundles": drive_st.grnb0002_count.load(Ordering::SeqCst),
            "compressed_bytes": total_drive_bytes, "list_calls": drive_st.list_calls.load(Ordering::SeqCst),
            "downloads": drive_st.downloads.load(Ordering::SeqCst),
            "downloaded_bytes": drive_st.downloaded_bytes.load(Ordering::SeqCst),
            "bundle_sizes": bundles
        },
        "node_vcs_proc": { "status": proc_status, "io": proc_io },
        "sqlite_sizes": db_sizes
    });
    std::fs::write(&report_path, serde_json::to_string_pretty(&report).unwrap()).unwrap();
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
