use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use drive_store::MonoTime;
use drive_store::bundler::{
    BUNDLE_MAGIC_V1, BUNDLE_MAGIC_V2, BundleAccumulator, BundleError, MAX_FRAME_RAW_BYTES,
    bundle_frame_count, unpack_blob_from_bundle,
};
use drive_store::catalog::{BlobLocation, DriveCatalog};
use drive_store::client::{DriveHttpClient, PackedDriveStore};
use drive_store::oauth::{
    DRIVE_FILE_SCOPE, DriveOAuthError, DriveOAuthFsm, PkcePair, SecretString,
};
use drive_store::quota::{DriveOpKind, DriveQuotaGovernor, QuotaDecision};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

struct MockDrive {
    files: Mutex<HashMap<String, Vec<u8>>>,
    next_id: AtomicUsize,
    remaining_429s: AtomicUsize,
    uploads: AtomicUsize,
    list_calls: AtomicUsize,
}

async fn start_mock_drive(inject_429s: usize) -> (String, Arc<MockDrive>) {
    let state = Arc::new(MockDrive {
        files: Mutex::new(HashMap::new()),
        next_id: AtomicUsize::new(1),
        remaining_429s: AtomicUsize::new(inject_429s),
        uploads: AtomicUsize::new(0),
        list_calls: AtomicUsize::new(0),
    });

    let app = Router::new()
        .route(
            "/upload/drive/v3/files",
            post(|State(st): State<Arc<MockDrive>>| async move {
                let prev = st.remaining_429s.try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                    v.checked_sub(1)
                });
                if prev.is_ok() {
                    return (StatusCode::TOO_MANY_REQUESTS, HeaderMap::new(), "rate limited".to_owned());
                }
                let sid = st.next_id.fetch_add(1, Ordering::SeqCst);
                let mut headers = HeaderMap::new();
                headers.insert("location", format!("/upload/session/{sid}").parse().unwrap());
                (StatusCode::OK, headers, String::new())
            }),
        )
        .route(
            "/upload/session/{sid}",
            put(|Path(sid): Path<String>, State(st): State<Arc<MockDrive>>, body: Bytes| async move {
                let file_id = format!("gd-file-{sid}");
                st.files.lock().unwrap().insert(file_id.clone(), body.to_vec());
                st.uploads.fetch_add(1, Ordering::SeqCst);
                (StatusCode::OK, Json(json!({ "id": file_id })))
            }),
        )
        .route(
            "/drive/v3/files/{file_id}",
            get(|Path(file_id): Path<String>, State(st): State<Arc<MockDrive>>| async move {
                match st.files.lock().unwrap().get(&file_id).cloned() {
                    Some(bytes) => (StatusCode::OK, bytes),
                    None => (StatusCode::NOT_FOUND, Vec::new()),
                }
            }),
        )
        .route(
            "/drive/v3/files",
            get(|State(st): State<Arc<MockDrive>>| async move {
                st.list_calls.fetch_add(1, Ordering::SeqCst);
                (StatusCode::FORBIDDEN, "files.list forbidden on hot path")
            }),
        )
        .with_state(Arc::clone(&state));

    let listener = TcpListener::bind("[::1]:0")
        .await
        .expect("bind IPv6 loopback");
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://[{}]:{}", addr.ip(), addr.port()), state)
}

#[test]
fn oauth_fsm_enforces_drive_file_scope_pkce_and_redaction() {
    let bad = DriveOAuthFsm::new(
        "cid",
        "http://127.0.0.1:9999",
        "https://www.googleapis.com/auth/drive",
    );
    assert!(matches!(bad, Err(DriveOAuthError::ForbiddenScope(_))));

    let mut fsm = DriveOAuthFsm::new("cid-123", "http://[::1]:8765/cb", DRIVE_FILE_SCOPE).unwrap();
    let pkce = PkcePair::from_entropy([0x42; 32], [0x77; 16]);
    let state = pkce.state.clone();
    let url = fsm.begin_consent(pkce);
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains("drive.file"));

    let req = fsm.handle_callback(&state, "auth-code-xyz").unwrap();
    assert_eq!(req.endpoint, "https://oauth2.googleapis.com/token");

    let secret = SecretString::new("ya29.super-secret-token");
    assert!(!format!("{secret:?}").contains("super-secret"));
    fsm.apply_token_response(
        secret,
        Some(SecretString::new("1//refresh")),
        3600,
        MonoTime(0),
    );
    assert!(fsm.valid_access_token(MonoTime(1_000)).is_some());
    assert!(fsm.valid_access_token(MonoTime(3_590_000)).is_none());
    assert!(fsm.build_refresh_request().is_ok());
}

#[test]
fn quota_governor_enforces_write_rate_and_exponential_backoff() {
    let mut gov = DriveQuotaGovernor::new(MonoTime(0), 99);
    for _ in 0..30 {
        assert_eq!(
            gov.check_and_consume(DriveOpKind::FilesCreate, 1024, MonoTime(0)),
            QuotaDecision::Allow
        );
    }
    assert!(matches!(
        gov.check_and_consume(DriveOpKind::FilesCreate, 1024, MonoTime(0)),
        QuotaDecision::WaitUntil(_)
    ));
    let wake = gov.on_rate_limited(MonoTime(1000), None);
    assert!(wake.0 >= 1500);
    assert_eq!(
        gov.check_and_consume(DriveOpKind::FilesGet, 0, MonoTime(1100)),
        QuotaDecision::WaitUntil(wake)
    );
}

#[tokio::test]
async fn packs_10000_blobs_into_one_bundle_survives_429_and_restarts_with_zero_files_list() {
    let (base_url, mock) = start_mock_drive(3).await;
    let tmp_dir =
        std::env::temp_dir().join(format!("green-infra-drive-dst-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let db_path = tmp_dir.join("catalog.sqlite");

    let catalog = DriveCatalog::open(&db_path).unwrap();
    assert_eq!(catalog.page_size().unwrap(), 16384);
    let http = DriveHttpClient::new(&base_url, SecretString::new("test-token")).unwrap();
    let store = PackedDriveStore::new(catalog, http.clone(), 8 * 1024 * 1024, 12345)
        .with_fast_test_retries();

    // Put 10,000 blobs forced into bundle packing + 1 inline blob <= 8 KiB.
    let inline_data = b"tiny inline jj header blob".to_vec();
    let inline_hash = store.put_blob(inline_data.clone(), false).await.unwrap();

    let mut samples = Vec::new();
    for i in 0u32..10_000 {
        let payload =
            format!("blob-index-{i:05}-payload-deterministic-content-{}", i * 31).into_bytes();
        let hash = store.put_blob(payload.clone(), true).await.unwrap();
        if i == 0 || i == 42 || i == 4999 || i == 9999 {
            samples.push((hash, payload));
        }
    }

    let file_id = store
        .flush_bundle()
        .await
        .unwrap()
        .expect("one sealed bundle");
    assert_eq!(file_id, "gd-file-1");
    assert_eq!(
        mock.uploads.load(Ordering::SeqCst),
        1,
        "10,000 blobs MUST upload in 1 bundle"
    );
    assert_eq!(
        mock.list_calls.load(Ordering::SeqCst),
        0,
        "zero files.list calls permitted"
    );

    // Simulate process restart by dropping store and reopening SQLite WAL from disk.
    drop(store);
    let reopened = DriveCatalog::open(&db_path).unwrap();
    let backup_zst = reopened
        .export_snapshot_zstd(tmp_dir.join("stage.sqlite"))
        .await
        .unwrap();
    let restored =
        DriveCatalog::restore_snapshot_zstd(&backup_zst, tmp_dir.join("restored.sqlite")).unwrap();
    let stats = restored.stats().await.unwrap();
    assert_eq!(stats.inline_count, 1);
    assert_eq!(stats.packed_count, 10_000);
    assert_eq!(stats.bundle_count, 1);

    let restarted_store = PackedDriveStore::new(restored, http, 8 * 1024 * 1024, 1);
    assert_eq!(
        restarted_store.get_blob(&inline_hash).await.unwrap(),
        Some(inline_data)
    );
    for (hash, expected) in samples {
        let actual = restarted_store
            .get_blob(&hash)
            .await
            .unwrap()
            .expect("packed blob present");
        assert_eq!(actual, expected);
    }
    assert_eq!(mock.list_calls.load(Ordering::SeqCst), 0);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn grnb0002_framed_unpack_and_grnb0001_backward_compat() {
    // 1. Pack 256 x 16 KiB blobs (4 MiB) -> 1 manifest frame + 16 independent 256 KiB data frames.
    let mut acc = BundleAccumulator::new(4 * 1024 * 1024);
    let mut blobs = Vec::with_capacity(256);
    for i in 0usize..256 {
        let mut data = vec![0u8; 16 * 1024];
        for (j, b) in data.iter_mut().enumerate() {
            *b = ((i.wrapping_mul(31) ^ j.wrapping_mul(17)) & 0xFF) as u8;
        }
        let hash = acc.push(data.clone());
        blobs.push((hash, data));
    }
    assert!(acc.ready_to_seal());
    let sealed = acc.seal().unwrap().expect("sealed GRNB0002 bundle");
    assert_eq!(&sealed.compressed_bytes[0..8], BUNDLE_MAGIC_V2);
    assert_eq!(bundle_frame_count(&sealed.compressed_bytes), Some(17));

    for idx in [0usize, 15, 16, 128, 255] {
        let entry = &sealed.entries[idx];
        let got = unpack_blob_from_bundle(
            &sealed.compressed_bytes,
            &entry.blake3_hash,
            entry.byte_offset,
            entry.byte_len,
        )
        .unwrap();
        assert_eq!(got, blobs[idx].1);
    }

    // Corrupt hash and out-of-bounds slice must be rejected cleanly.
    let mut bad_hash = sealed.entries[0].blake3_hash;
    bad_hash[0] ^= 0xFF;
    assert_eq!(
        unpack_blob_from_bundle(
            &sealed.compressed_bytes,
            &bad_hash,
            sealed.entries[0].byte_offset,
            sealed.entries[0].byte_len,
        ),
        Err(BundleError::ChecksumMismatch)
    );
    assert!(matches!(
        unpack_blob_from_bundle(
            &sealed.compressed_bytes,
            &sealed.entries[0].blake3_hash,
            sealed.raw_bytes_len as u64,
            16,
        ),
        Err(BundleError::SliceOutOfBounds { .. })
    ));

    // Oversized single blob (> 256 KiB) occupies its own frame cleanly.
    let mut big_acc = BundleAccumulator::new(1024);
    let big_blob = vec![0x5Au8; MAX_FRAME_RAW_BYTES + 4096];
    let big_hash = big_acc.push(big_blob.clone());
    let big_sealed = big_acc.seal().unwrap().unwrap();
    assert_eq!(bundle_frame_count(&big_sealed.compressed_bytes), Some(2));
    let got_big = unpack_blob_from_bundle(
        &big_sealed.compressed_bytes,
        &big_hash,
        big_sealed.entries[0].byte_offset,
        big_sealed.entries[0].byte_len,
    )
    .unwrap();
    assert_eq!(got_big, big_blob);

    // 2. Legacy GRNB0001 single-stream Zstd bundle MUST still decode cleanly.
    let legacy_payload = b"legacy-grnb0001-payload-bytes-verified".to_vec();
    let legacy_hash = *blake3::hash(&legacy_payload).as_bytes();
    let header_len = 8 + 4 + (32 + 8 + 4);
    let mut raw_v1 = Vec::with_capacity(header_len + legacy_payload.len());
    raw_v1.extend_from_slice(BUNDLE_MAGIC_V1);
    raw_v1.extend_from_slice(&1u32.to_le_bytes());
    raw_v1.extend_from_slice(&legacy_hash);
    raw_v1.extend_from_slice(&(header_len as u64).to_le_bytes());
    raw_v1.extend_from_slice(&(legacy_payload.len() as u32).to_le_bytes());
    raw_v1.extend_from_slice(&legacy_payload);
    let comp_v1 = zstd::bulk::compress(&raw_v1, 3).unwrap();
    assert_eq!(bundle_frame_count(&comp_v1), None);
    let got_v1 = unpack_blob_from_bundle(
        &comp_v1,
        &legacy_hash,
        header_len as u64,
        legacy_payload.len() as u32,
    )
    .unwrap();
    assert_eq!(got_v1, legacy_payload);
}

#[tokio::test]
async fn sqlite_wal_export_and_restore_snapshot_zstd_round_trip() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "green-infra-wal-snap-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let src_db = tmp_dir.join("live-wal.sqlite");
    let stage_db = tmp_dir.join("stage-backup.sqlite");
    let dst_db = tmp_dir.join("restored/catalog.sqlite");

    let mut catalog = DriveCatalog::open(&src_db).unwrap();
    assert_eq!(catalog.page_size().unwrap(), 16384);

    let inline_a = b"inline-wal-record-alpha".to_vec();
    let inline_a_hash = *blake3::hash(&inline_a).as_bytes();
    let inline_b = b"inline-wal-record-beta".to_vec();
    let inline_b_hash = *blake3::hash(&inline_b).as_bytes();
    catalog.put_inline(&inline_a_hash, &inline_a).await.unwrap();
    catalog.put_inline(&inline_b_hash, &inline_b).await.unwrap();

    let mut acc = BundleAccumulator::new(4096);
    let packed_blobs: Vec<([u8; 32], Vec<u8>)> = (0u8..8)
        .map(|i| {
            let data = vec![i.wrapping_mul(19).wrapping_add(3); 12 * 1024];
            let h = acc.push(data.clone());
            (h, data)
        })
        .collect();
    let sealed = acc.seal().unwrap().expect("sealed bundle");
    catalog
        .record_bundle(&sealed, "gd-wal-bundle-77")
        .await
        .unwrap();

    // Export snapshot directly from the live WAL connection before closing or checkpointing.
    let snapshot_zst = catalog.export_snapshot_zstd(&stage_db).await.unwrap();
    assert!(!snapshot_zst.is_empty());
    assert!(
        !stage_db.exists(),
        "staging file must be cleaned up after export"
    );

    let restored = DriveCatalog::restore_snapshot_zstd(&snapshot_zst, &dst_db).unwrap();
    assert_eq!(restored.page_size().unwrap(), 16384);
    let stats = restored.stats().await.unwrap();
    assert_eq!(stats.inline_count, 2);
    assert_eq!(stats.packed_count, packed_blobs.len() as u64);
    assert_eq!(stats.bundle_count, 1);

    assert_eq!(
        restored.lookup(&inline_a_hash).await.unwrap(),
        Some(BlobLocation::Inline(inline_a))
    );
    assert_eq!(
        restored.lookup(&inline_b_hash).await.unwrap(),
        Some(BlobLocation::Inline(inline_b))
    );

    for (hash, expected) in &packed_blobs {
        let loc = restored
            .lookup(hash)
            .await
            .unwrap()
            .expect("packed entry present");
        match loc {
            BlobLocation::Packed {
                gdrive_file_id,
                bundle_id,
                byte_offset,
                byte_len,
            } => {
                assert_eq!(gdrive_file_id, "gd-wal-bundle-77");
                assert_eq!(bundle_id, sealed.bundle_id);
                let actual =
                    unpack_blob_from_bundle(&sealed.compressed_bytes, hash, byte_offset, byte_len)
                        .unwrap();
                assert_eq!(&actual, expected);
            }
            BlobLocation::Inline(_) => panic!("expected packed location"),
        }
    }

    drop(restored);
    drop(catalog);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
