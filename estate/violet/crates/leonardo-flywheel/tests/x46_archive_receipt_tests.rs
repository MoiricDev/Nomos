//! Archive receipt tests: honors `*.evicted-to-drive.json` receipts cleanly during
//! BF16 checkpoint directory verification and fails closed on missing or tampered digests.
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use leonardo_flywheel::archive_receipt::{
    EvictedToDriveReceipt, PreservedLocalReceipt, RemoteArchiveHashes, verify_bf16_checkpoint_dir,
};
use leonardo_flywheel::sys_metrics::sha256_file;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("violet-x46-archive-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn bf16_checkpoint_verification_honors_direct_and_ancestor_evicted_receipts() {
    let root = temp_dir("evicted");
    let w_sha = "11".repeat(32);

    let local_dir = root.join("local_ckpt");
    fs::create_dir_all(&local_dir).unwrap();
    fs::write(local_dir.join("model.safetensors"), b"fake-weights").unwrap();
    let local_w_sha = sha256_file(&local_dir.join("model.safetensors")).unwrap();
    fs::write(
        local_dir.join("train_receipt.json"),
        format!(r#"{{"merged_weights_sha256":"{local_w_sha}"}}"#),
    )
    .unwrap();
    let local_tr_sha = sha256_file(&local_dir.join("train_receipt.json")).unwrap();
    let v_local =
        verify_bf16_checkpoint_dir(&local_dir, &local_w_sha, &local_tr_sha, "local").unwrap();
    assert!(!v_local.evicted_to_drive);

    let models_root = root.join("x45-runs/models");
    let ckpt_dir = models_root.join("wsp-a-merged");
    let preserved_dir = root.join("preserved");
    fs::create_dir_all(&models_root).unwrap();
    fs::create_dir_all(&preserved_dir).unwrap();
    let orig_tr = ckpt_dir.join("train_receipt.json");
    let orig_wsp = ckpt_dir.join("wsp_receipt.json");
    let pres_tr = preserved_dir.join("train_receipt.json");
    let pres_wsp = preserved_dir.join("wsp_receipt.json");
    fs::write(
        &pres_tr,
        format!(r#"{{"merged_weights_sha256":"{w_sha}"}}"#),
    )
    .unwrap();
    fs::write(&pres_wsp, format!(r#"{{"out_weights_sha256":"{w_sha}"}}"#)).unwrap();
    let tr_sha = sha256_file(&pres_tr).unwrap();
    let wsp_sha = sha256_file(&pres_wsp).unwrap();

    let direct_rcpt_path = models_root.join("wsp-a-merged.evicted-to-drive.json");
    let rcpt = EvictedToDriveReceipt {
        evicted_path: ckpt_dir.display().to_string(),
        raw_bytes: 1234,
        bundle_id: "bundle-wsp-a".into(),
        remote_archive_uri: "gdrive://violet-archive/wsp-a.tar.zst".into(),
        remote_manifest_uri: None,
        remote_archive_id: None,
        remote_manifest_id: None,
        archive_compressed_bytes: 999,
        archive_sha256: "22".repeat(32),
        remote_hashes: Some(RemoteArchiveHashes {
            md5: None,
            sha1: None,
            sha256: "22".repeat(32),
        }),
        preserved_local_receipts: vec![
            PreservedLocalReceipt {
                original_path: orig_tr.display().to_string(),
                preserved_path: pres_tr.display().to_string(),
                sha256: tr_sha.clone(),
                size_bytes: 40,
            },
            PreservedLocalReceipt {
                original_path: orig_wsp.display().to_string(),
                preserved_path: pres_wsp.display().to_string(),
                sha256: wsp_sha,
                size_bytes: 40,
            },
        ],
        verified_at: "2026-11-26T00:00:00Z".into(),
        evicted_at: "2026-11-26T00:01:00Z".into(),
        host: Some("fedora-blade".into()),
    };
    fs::write(&direct_rcpt_path, serde_json::to_vec_pretty(&rcpt).unwrap()).unwrap();
    let v_direct = verify_bf16_checkpoint_dir(&ckpt_dir, &w_sha, &tr_sha, "wsp-a").unwrap();
    assert!(v_direct.evicted_to_drive);
    assert_eq!(v_direct.archive_bundle_id.as_deref(), Some("bundle-wsp-a"));

    fs::remove_file(&direct_rcpt_path).unwrap();
    let anc_rcpt = EvictedToDriveReceipt {
        evicted_path: models_root.display().to_string(),
        ..rcpt
    };
    fs::write(
        root.join("x45-runs/models.evicted-to-drive.json"),
        serde_json::to_vec_pretty(&anc_rcpt).unwrap(),
    )
    .unwrap();
    let v_anc = verify_bf16_checkpoint_dir(&ckpt_dir, &w_sha, &tr_sha, "wsp-a-anc").unwrap();
    assert!(v_anc.evicted_to_drive);

    fs::write(
        &pres_tr,
        format!(r#"{{"merged_weights_sha256":"{}"}}"#, "99".repeat(32)),
    )
    .unwrap();
    assert!(verify_bf16_checkpoint_dir(&ckpt_dir, &w_sha, &tr_sha, "tamper").is_err());

    let real_dir = Path::new("/data/violet/x45-runs/models/violet/x45/compact-sir-sft1-merged");
    let real_tr = Path::new(
        "/data/violet/x45-runs/preserved-model-receipts/x45-runs/models/violet/x45/compact-sir-sft1-merged/train_receipt.json",
    );
    if real_tr.is_file() {
        let tr_val: serde_json::Value =
            serde_json::from_slice(&fs::read(real_tr).unwrap()).unwrap();
        if let Some(mw) = tr_val.get("merged_weights_sha256").and_then(|v| v.as_str()) {
            let real_tr_sha = sha256_file(real_tr).unwrap();
            let v_real =
                verify_bf16_checkpoint_dir(real_dir, mw, &real_tr_sha, "real-x45").unwrap();
            assert!(v_real.evicted_to_drive);
        }
    }
    let _ = fs::remove_dir_all(&root);
}
