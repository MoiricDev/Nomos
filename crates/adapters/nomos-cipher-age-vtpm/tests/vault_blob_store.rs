//! Integration tests for `CipherBlobStore` and `LocalAgeVault` (ADR 0028, Slice 13).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use nomos_cipher::{CipherBlobStore, CipherError};
use nomos_cipher_age_vtpm::{LocalAgeVault, vault::blake3_digest};
use nomos_core::resource::Digest;

struct TempBlobDir(PathBuf);

impl TempBlobDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "nomos-blob-vault-{label}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        Self(dir)
    }

    fn path(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for TempBlobDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn digest_hex(digest: &Digest) -> String {
    hex::encode(digest.as_bytes())
}

#[test]
fn put_get_and_list_digests_sorted() {
    let temp = TempBlobDir::new("roundtrip");
    let vault = LocalAgeVault::new(temp.path().join("vault"));

    assert_eq!(vault.list_digests().unwrap(), Vec::new());

    let blob_a = b"age-ciphertext-alpha-payload".to_vec();
    let blob_b = b"age-ciphertext-beta-payload".to_vec();
    let blob_c = b"age-ciphertext-gamma-payload".to_vec();

    let digest_a = blake3_digest(&blob_a);
    let digest_b = blake3_digest(&blob_b);
    let digest_c = blake3_digest(&blob_c);

    vault.put_ciphertext(&digest_a, &blob_a).unwrap();
    vault.put_ciphertext(&digest_b, &blob_b).unwrap();
    vault.put_ciphertext(&digest_c, &blob_c).unwrap();

    assert_eq!(vault.get_ciphertext(&digest_a).unwrap(), blob_a);
    assert_eq!(vault.get_ciphertext(&digest_b).unwrap(), blob_b);
    assert_eq!(vault.get_ciphertext(&digest_c).unwrap(), blob_c);

    let mut expected = vec![digest_a, digest_b, digest_c];
    expected.sort();
    assert_eq!(vault.list_digests().unwrap(), expected);

    let missing = blake3_digest(b"not-present");
    assert!(matches!(
        vault.get_ciphertext(&missing),
        Err(CipherError::NotFound(_))
    ));
}

#[test]
fn enforces_0700_dir_and_0600_blob_permissions() {
    let temp = TempBlobDir::new("perms");
    let vault_root = temp.path().join("vault");
    let vault = LocalAgeVault::new(&vault_root);

    let blob = b"age-ciphertext-permissions-check";
    let digest = blake3_digest(blob);
    vault.put_ciphertext(&digest, blob).unwrap();

    let dir_mode = fs::metadata(&vault_root).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700, "vault directory must have 0700 mode");

    let blob_path = vault_root.join(format!("{}.age", digest_hex(&digest)));
    let file_mode = fs::metadata(&blob_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(file_mode, 0o600, "blob file must have 0600 mode");
}

#[test]
fn rejects_mismatched_digest_on_put() {
    let temp = TempBlobDir::new("put-mismatch");
    let vault = LocalAgeVault::new(temp.path().join("vault"));

    let ciphertext = b"actual-ciphertext-bytes";
    let wrong_digest = blake3_digest(b"different-ciphertext-bytes");

    let err = vault.put_ciphertext(&wrong_digest, ciphertext).unwrap_err();
    assert!(matches!(err, CipherError::Crypto(_)));
    assert_eq!(vault.list_digests().unwrap(), Vec::new());
}

#[test]
fn detects_on_disk_tampering_on_get() {
    let temp = TempBlobDir::new("tamper-get");
    let vault_root = temp.path().join("vault");
    let vault = LocalAgeVault::new(&vault_root);

    let ciphertext = b"age-ciphertext-tamper-target";
    let digest = blake3_digest(ciphertext);
    vault.put_ciphertext(&digest, ciphertext).unwrap();

    let blob_path = vault_root.join(format!("{}.age", digest_hex(&digest)));
    let mut on_disk = fs::read(&blob_path).unwrap();
    on_disk[0] ^= 0x01;
    fs::write(&blob_path, &on_disk).unwrap();

    let err = vault.get_ciphertext(&digest).unwrap_err();
    assert!(matches!(err, CipherError::Crypto(_)));
}

#[test]
fn idempotent_duplicate_put_and_fails_closed_on_corrupt_existing() {
    let temp = TempBlobDir::new("idempotent");
    let vault_root = temp.path().join("vault");
    let vault = LocalAgeVault::new(&vault_root);

    let ciphertext = b"age-ciphertext-idempotent";
    let digest = blake3_digest(ciphertext);

    vault.put_ciphertext(&digest, ciphertext).unwrap();
    vault.put_ciphertext(&digest, ciphertext).unwrap();
    assert_eq!(vault.get_ciphertext(&digest).unwrap(), ciphertext);
    assert_eq!(vault.list_digests().unwrap(), vec![digest]);

    let blob_path = vault_root.join(format!("{}.age", digest_hex(&digest)));
    let mut on_disk = fs::read(&blob_path).unwrap();
    on_disk[0] ^= 0x01;
    fs::write(&blob_path, &on_disk).unwrap();

    let err = vault.put_ciphertext(&digest, ciphertext).unwrap_err();
    assert!(matches!(err, CipherError::Crypto(_)));
}
