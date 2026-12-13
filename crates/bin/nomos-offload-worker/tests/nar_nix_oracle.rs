//! Verifier oracle for in-tree `nix-archive-1` (`NAR`) serialization, Nixbase32
//! SHA-256 parity against live `nix-store --dump` / `nix-hash`, and `ring` Ed25519
//! `.narinfo` signing.

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use nomos_core::cipher::Secret;
use nomos_core::nix::store_path::StorePathBasename;
use nomos_core::offload::nar::{NarCompression, NarInfoRecord};
use nomos_offload_worker::TmpfsKeyGuard;
use nomos_offload_worker::nar::dump_path_to_nar;
use nomos_offload_worker::sign::{
    base64_encode, format_public_key_spec, sign_narinfo_with_guard, verify_narinfo_signature,
};
use ring::rand::SystemRandom;
use ring::signature::Ed25519KeyPair;

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("nomos-s22-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn find_nix_tool(name: &str) -> PathBuf {
    let default_bin = Path::new("/nix/var/nix/profiles/default/bin").join(name);
    if default_bin.exists() {
        return default_bin;
    }
    PathBuf::from(name)
}

#[test]
fn nar_serialization_matches_live_nix_store_dump_and_nix_hash() {
    let tmp = TempDirGuard::new("nar-oracle");
    let tree = tmp.path().join("pkg");
    fs::create_dir_all(tree.join("bin")).expect("mkdir bin");
    fs::create_dir_all(tree.join("share/doc")).expect("mkdir share/doc");

    // Regular files covering 0..=17 bytes (all mod-8 remainders).
    for len in [0usize, 1, 7, 8, 9, 15, 16, 17] {
        let content: Vec<u8> = (0..len).map(|i| (i as u8).wrapping_mul(17)).collect();
        fs::write(tree.join(format!("share/doc/file-{len:02}.bin")), content)
            .expect("write regular file");
    }

    // Executable file (+x).
    let exe_path = tree.join("bin/hello");
    fs::write(&exe_path, b"#!/bin/sh\necho hello\n").expect("write exe");
    fs::set_permissions(&exe_path, Permissions::from_mode(0o755)).expect("chmod +x");

    // Symlink.
    symlink("bin/hello", tree.join("hello-link")).expect("create symlink");

    // In-tree NAR dump.
    let mut in_tree_nar = Vec::new();
    let digest = dump_path_to_nar(&tree, &mut in_tree_nar).expect("dump_path_to_nar");
    assert_eq!(digest.nar_size, in_tree_nar.len() as u64);

    // Live `nix nar dump-path` oracle (compatible with both Nix 2.18 `nix-bin` and Nix 2.35+).
    let nix_bin = find_nix_tool("nix");
    let dump_out = Command::new(&nix_bin)
        .args([
            "--extra-experimental-features",
            "nix-command",
            "nar",
            "dump-path",
        ])
        .arg(&tree)
        .output()
        .expect("run nix nar dump-path");
    assert!(
        dump_out.status.success(),
        "nix nar dump-path failed: {}",
        String::from_utf8_lossy(&dump_out.stderr)
    );
    assert_eq!(
        in_tree_nar, dump_out.stdout,
        "in-tree NAR bytes must match `nix nar dump-path` byte-for-byte"
    );

    // Live `nix hash path --type sha256 --base32` oracle.
    let hash_out = Command::new(&nix_bin)
        .args([
            "--extra-experimental-features",
            "nix-command",
            "hash",
            "path",
            "--type",
            "sha256",
            "--base32",
        ])
        .arg(&tree)
        .output()
        .expect("run nix hash path");
    assert!(
        hash_out.status.success(),
        "nix hash path failed: {}",
        String::from_utf8_lossy(&hash_out.stderr)
    );
    let expected_b32 = String::from_utf8(hash_out.stdout)
        .expect("utf8")
        .trim()
        .to_owned();
    assert_eq!(digest.nixbase32, expected_b32);
    assert_eq!(digest.nar_hash, format!("sha256:{expected_b32}"));
}

#[test]
fn ring_ed25519_signs_and_verifies_narinfo_via_tmpfs_guard() {
    let tmp = TempDirGuard::new("nar-sign");
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("generate pkcs8");
    let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("parse pkcs8");
    let pub_spec = format_public_key_spec("example-cache-1", &keypair);
    let sec_spec = format!("example-cache-1:{}", base64_encode(pkcs8.as_ref()));

    let guard = TmpfsKeyGuard::write_to_dir(
        tmp.path(),
        "signing-key",
        &Secret::new(sec_spec.into_bytes()),
    )
    .expect("write tmpfs key");

    let store_path =
        StorePathBasename::new("00000000000000000000000000000000-sample-pkg-1.0").unwrap();
    let nar_hash = "sha256:0mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73".to_owned();
    let mut record = NarInfoRecord {
        store_path: store_path.clone(),
        url: "nar/0mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73.nar".to_owned(),
        compression: NarCompression::None,
        file_hash: nar_hash.clone(),
        file_size: 112,
        nar_hash,
        nar_size: 112,
        references: vec![store_path],
        deriver: None,
        sigs: Vec::new(),
    };
    let fp = record.fingerprint().expect("fingerprint");
    let sig_line = sign_narinfo_with_guard(&guard, &fp).expect("sign narinfo");
    record.sigs.push(sig_line.clone());

    let rendered = record.render();
    let parsed = NarInfoRecord::parse(&rendered).expect("parse rendered narinfo");
    assert_eq!(parsed.sigs, vec![sig_line.clone()]);

    let parsed_fp = parsed.fingerprint().expect("parsed fingerprint");
    verify_narinfo_signature(&pub_spec, &parsed_fp, &parsed.sigs[0])
        .expect("Ed25519 signature must verify");
}
