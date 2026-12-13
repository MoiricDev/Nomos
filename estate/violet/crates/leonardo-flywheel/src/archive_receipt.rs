//! Fail-closed verification of BF16 checkpoint directories and `*.evicted-to-drive.json`
//! archive receipts when checkpoints were tiered to Google Drive under X-45/X-46 retention.
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sys_metrics::{sha256_bytes, sha256_file};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PreservedLocalReceipt {
    pub original_path: String,
    pub preserved_path: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RemoteArchiveHashes {
    #[serde(default)]
    pub md5: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EvictedToDriveReceipt {
    pub evicted_path: String,
    pub raw_bytes: u64,
    pub bundle_id: String,
    pub remote_archive_uri: String,
    #[serde(default)]
    pub remote_manifest_uri: Option<String>,
    #[serde(default)]
    pub remote_archive_id: Option<String>,
    #[serde(default)]
    pub remote_manifest_id: Option<String>,
    pub archive_compressed_bytes: u64,
    pub archive_sha256: String,
    #[serde(default)]
    pub remote_hashes: Option<RemoteArchiveHashes>,
    #[serde(default)]
    pub preserved_local_receipts: Vec<PreservedLocalReceipt>,
    pub verified_at: String,
    pub evicted_at: String,
    #[serde(default)]
    pub host: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bf16CheckpointVerification {
    pub evicted_to_drive: bool,
    pub archive_receipt_path: Option<String>,
    pub archive_receipt_sha256: Option<String>,
    pub archive_bundle_id: Option<String>,
    pub archive_sha256: Option<String>,
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn find_evicted_receipt(ckpt_dir: &Path) -> Option<PathBuf> {
    for anc in ckpt_dir.ancestors() {
        let Some(name) = anc.file_name() else {
            continue;
        };
        let cand = anc.with_file_name(format!("{}.evicted-to-drive.json", name.to_string_lossy()));
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

pub fn verify_bf16_checkpoint_dir(
    ckpt_dir: &Path,
    expected_weights_sha256: &str,
    expected_train_receipt_sha256: &str,
    label: &str,
) -> Result<Bf16CheckpointVerification> {
    let weights_path = ckpt_dir.join("model.safetensors");
    let local_tr_path = ckpt_dir.join("train_receipt.json");
    if weights_path.is_file() {
        let w_sha = sha256_file(&weights_path)?;
        if w_sha != expected_weights_sha256 {
            bail!("weights SHA-256 mismatch for {label}: {w_sha} != {expected_weights_sha256}");
        }
        let tr_sha = sha256_file(&local_tr_path)?;
        if tr_sha != expected_train_receipt_sha256 {
            bail!(
                "train_receipt SHA-256 mismatch for {label}: {tr_sha} != {expected_train_receipt_sha256}"
            );
        }
        return Ok(Bf16CheckpointVerification {
            evicted_to_drive: false,
            archive_receipt_path: None,
            archive_receipt_sha256: None,
            archive_bundle_id: None,
            archive_sha256: None,
        });
    }

    let receipt_path = find_evicted_receipt(ckpt_dir).with_context(|| {
        format!(
            "missing {} and no *.evicted-to-drive.json receipt for {label}",
            weights_path.display()
        )
    })?;
    let raw = fs::read(&receipt_path)
        .with_context(|| format!("reading archive receipt {}", receipt_path.display()))?;
    let receipt_sha = sha256_bytes(&raw);
    let rcpt: EvictedToDriveReceipt = serde_json::from_slice(&raw)
        .with_context(|| format!("parsing archive receipt {}", receipt_path.display()))?;

    let evicted_p = Path::new(&rcpt.evicted_path);
    if ckpt_dir != evicted_p && !ckpt_dir.starts_with(evicted_p) {
        bail!(
            "archive receipt {} covers {} rather than {}",
            receipt_path.display(),
            rcpt.evicted_path,
            ckpt_dir.display()
        );
    }
    if rcpt.bundle_id.is_empty()
        || rcpt.remote_archive_uri.is_empty()
        || rcpt.verified_at.is_empty()
        || rcpt.evicted_at.is_empty()
        || !is_hex64(&rcpt.archive_sha256)
    {
        bail!(
            "invalid metadata or archive_sha256 in {}",
            receipt_path.display()
        );
    }
    if let Some(rh) = &rcpt.remote_hashes
        && rh.sha256 != rcpt.archive_sha256
    {
        bail!(
            "remote_hashes.sha256 mismatch in {}: {} != {}",
            receipt_path.display(),
            rh.sha256,
            rcpt.archive_sha256
        );
    }

    let preserved_tr = rcpt
        .preserved_local_receipts
        .iter()
        .find(|entry| Path::new(&entry.original_path) == local_tr_path);
    let tr_verify_path = if let Some(entry) = preserved_tr {
        let p = Path::new(&entry.preserved_path);
        let actual = sha256_file(p)?;
        if actual != entry.sha256 {
            bail!(
                "preserved train_receipt digest mismatch for {label}: {actual} != {}",
                entry.sha256
            );
        }
        p.to_path_buf()
    } else if local_tr_path.is_file() {
        local_tr_path.clone()
    } else {
        bail!(
            "evicted checkpoint {label} missing preserved train_receipt.json in {}",
            receipt_path.display()
        );
    };

    let tr_sha = sha256_file(&tr_verify_path)?;
    if tr_sha != expected_train_receipt_sha256 {
        bail!(
            "preserved train_receipt SHA-256 mismatch for {label}: {tr_sha} != {expected_train_receipt_sha256}"
        );
    }
    let tr_val: Value = serde_json::from_slice(&fs::read(&tr_verify_path)?)?;
    let recorded_w_sha = tr_val
        .get("merged_weights_sha256")
        .or_else(|| tr_val.get("weights_sha256"))
        .and_then(|v| v.as_str())
        .with_context(|| {
            format!(
                "preserved train_receipt {} missing merged_weights_sha256",
                tr_verify_path.display()
            )
        })?;
    if recorded_w_sha != expected_weights_sha256 {
        bail!(
            "preserved train_receipt weights SHA-256 mismatch for {label}: {recorded_w_sha} != {expected_weights_sha256}"
        );
    }

    let local_wsp_path = ckpt_dir.join("wsp_receipt.json");
    if let Some(wsp_entry) = rcpt
        .preserved_local_receipts
        .iter()
        .find(|entry| Path::new(&entry.original_path) == local_wsp_path)
    {
        let wp = Path::new(&wsp_entry.preserved_path);
        let wsp_sha = sha256_file(wp)?;
        if wsp_sha != wsp_entry.sha256 {
            bail!(
                "preserved wsp_receipt digest mismatch for {label}: {wsp_sha} != {}",
                wsp_entry.sha256
            );
        }
        let wsp_val: Value = serde_json::from_slice(&fs::read(wp)?)?;
        if let Some(out_sha) = wsp_val.get("out_weights_sha256").and_then(|v| v.as_str())
            && out_sha != expected_weights_sha256
        {
            bail!(
                "preserved wsp_receipt out_weights_sha256 mismatch for {label}: {out_sha} != {expected_weights_sha256}"
            );
        }
    }

    Ok(Bf16CheckpointVerification {
        evicted_to_drive: true,
        archive_receipt_path: Some(receipt_path.display().to_string()),
        archive_receipt_sha256: Some(receipt_sha),
        archive_bundle_id: Some(rcpt.bundle_id),
        archive_sha256: Some(rcpt.archive_sha256),
    })
}
