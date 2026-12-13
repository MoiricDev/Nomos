#![forbid(unsafe_code)]

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use drive_store::catalog::DriveCatalog;
use drive_store::client::{DriveHttpClient, PackedDriveStore};
use drive_store::oauth::SecretString;
use node_vcs::store::{CommitRef, VcsStore};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

struct MockDrive {
    files: Mutex<HashMap<String, Vec<u8>>>,
    uploads: AtomicUsize,
}

async fn spawn_mock_drive() -> (String, Arc<MockDrive>) {
    let st = Arc::new(MockDrive {
        files: Mutex::new(HashMap::new()),
        uploads: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route(
            "/upload/drive/v3/files",
            post(|State(s): State<Arc<MockDrive>>| async move {
                let id = s.uploads.fetch_add(1, Ordering::SeqCst) + 1;
                let mut h = HeaderMap::new();
                h.insert("location", format!("/upload/session/{id}").parse().unwrap());
                (StatusCode::OK, h)
            }),
        )
        .route(
            "/upload/session/{id}",
            put(
                |Path(id): Path<String>, State(s): State<Arc<MockDrive>>, body: Bytes| async move {
                    let fid = format!("gd-{id}");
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
        .with_state(Arc::clone(&st));

    let listener = TcpListener::bind("[::1]:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://[{}]:{}", addr.ip(), addr.port()), st)
}

#[tokio::test(flavor = "current_thread")]
async fn batches_multiple_packed_blobs_readable_pre_flush_and_deduplicates_reuploads() {
    let (drive_url, drive) = spawn_mock_drive().await;
    let catalog = DriveCatalog::open_in_memory().unwrap();
    let http = DriveHttpClient::new(&drive_url, SecretString::new("tok")).unwrap();
    let packed = PackedDriveStore::new(catalog, http, 4 * 1024 * 1024, 9);
    let store = VcsStore::open(None, packed).unwrap();

    // Put 3 distinct > 8 KiB blobs: staged in accumulator (0 Drive uploads yet), still readable.
    let blobs: Vec<Vec<u8>> = (0..3u8).map(|i| vec![0x10 + i; 16 * 1024]).collect();
    let mut hashes = Vec::new();
    for b in &blobs {
        hashes.push(store.put_blob(b.clone()).await.unwrap());
    }
    assert_eq!(
        drive.uploads.load(Ordering::SeqCst),
        0,
        "staging must avoid premature 1-blob bundles"
    );
    for (h, orig) in hashes.iter().zip(&blobs) {
        assert_eq!(
            store.get_blob(h).await.unwrap().as_deref(),
            Some(orig.as_slice())
        );
    }

    // Recording push flushes all 3 blobs in a single GRNB0002 Zstd bundle.
    store
        .record_push(&CommitRef {
            repo: "demo".into(),
            bookmark: "main".into(),
            change_id: "chg1".into(),
            commit_id: "cm1".into(),
            tree_blob_hash: hashes[0].clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        drive.uploads.load(Ordering::SeqCst),
        1,
        "record_push seals 1 batch bundle"
    );

    // Re-uploading the exact same > 8 KiB blobs MUST dedup cleanly via SQLite catalog (0 Drive uploads).
    for (b, expected_h) in blobs.iter().zip(&hashes) {
        let h2 = store.put_blob(b.clone()).await.unwrap();
        assert_eq!(&h2, expected_h);
    }
    store
        .record_push(&CommitRef {
            repo: "demo".into(),
            bookmark: "main".into(),
            change_id: "chg2".into(),
            commit_id: "cm2".into(),
            tree_blob_hash: hashes[1].clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        drive.uploads.load(Ordering::SeqCst),
        1,
        "duplicate >8KiB blobs caused 0 extra Drive uploads"
    );
}
