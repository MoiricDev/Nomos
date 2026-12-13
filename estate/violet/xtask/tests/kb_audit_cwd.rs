#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_outside_dir(tag: &str) -> (PathBuf, TempDirGuard) {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.parent().expect("violet repo root").to_path_buf();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("monotonic wall clock")
        .as_nanos();
    let base_tmp = if Path::new("/tmp").is_dir() && std::env::temp_dir().starts_with(&repo_root) {
        PathBuf::from("/tmp")
    } else {
        std::env::temp_dir()
    };
    let outside_dir = base_tmp.join(format!("violet_kb_audit_{tag}_{}_{}", std::process::id(), nonce));
    fs::create_dir_all(&outside_dir).expect("create external scratch directory");
    assert!(
        !outside_dir.starts_with(&repo_root),
        "test scratch dir {} must sit outside checkout {}",
        outside_dir.display(),
        repo_root.display(),
    );
    (repo_root, TempDirGuard(outside_dir))
}

#[test]
fn kb_audit_binary_succeeds_from_outside_checkout() {
    let (repo_root, guard) = make_outside_dir("run");
    let xtask_bin = env!("CARGO_BIN_EXE_xtask");
    let tmp_md = guard.0.join("audit.md");
    let tmp_json = guard.0.join("audit.json");

    let out = Command::new(xtask_bin)
        .current_dir(&guard.0)
        .env("TMPDIR", &guard.0)
        .args([
            "kb-audit",
            "--md-out",
            &tmp_md.display().to_string(),
            "--json-out",
            &tmp_json.display().to_string(),
        ])
        .output()
        .expect("spawn compiled xtask kb-audit from outside checkout");

    assert!(
        out.status.success(),
        "xtask kb-audit failed from outside checkout {}:\nstdout:{}\nstderr:{}",
        guard.0.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    let json_bytes = fs::read(&tmp_json).expect("read temporary audit json");
    let parsed: serde_json::Value = serde_json::from_slice(&json_bytes).expect("parse audit json");
    assert_eq!(parsed["gates"]["all_passed"], serde_json::Value::Bool(true));
    assert_eq!(
        parsed["gates"]["cli_atlas_sql_parity"],
        serde_json::Value::Bool(true)
    );

    let check_root = Command::new(xtask_bin)
        .current_dir(&repo_root)
        .env("TMPDIR", "/nonexistent/ro")
        .args(["kb-audit", "--check"])
        .output()
        .expect("run xtask kb-audit --check at repo root");
    let check_ext_tmp = Command::new(xtask_bin)
        .current_dir(&guard.0)
        .env("TMPDIR", &guard.0)
        .args(["kb-audit", "--check"])
        .output()
        .expect("run xtask kb-audit --check from outside checkout with writable TMPDIR");
    let check_ext_ro = Command::new(xtask_bin)
        .current_dir(&guard.0)
        .env("TMPDIR", "/nonexistent/ro")
        .args(["kb-audit", "--check"])
        .output()
        .expect("run xtask kb-audit --check from outside checkout with nonexistent TMPDIR");

    let stderr_tmp = String::from_utf8_lossy(&check_ext_tmp.stderr);
    let stderr_ro = String::from_utf8_lossy(&check_ext_ro.stderr);
    assert!(
        !stderr_tmp.contains("No such file or directory")
            && !stderr_ro.contains("No such file or directory"),
        "workflow/kb subprocess path depended on caller cwd:\ntmp stderr:{stderr_tmp}\nro stderr:{stderr_ro}",
    );
    if check_root.status.success() {
        assert!(
            check_ext_tmp.status.success(),
            "sealed kb-audit --check failed outside checkout (TMPDIR={}):\nstdout:{}\nstderr:{stderr_tmp}",
            guard.0.display(),
            String::from_utf8_lossy(&check_ext_tmp.stdout),
        );
        assert!(
            check_ext_ro.status.success(),
            "sealed kb-audit --check failed outside checkout (TMPDIR=/nonexistent/ro):\nstdout:{}\nstderr:{stderr_ro}",
            String::from_utf8_lossy(&check_ext_ro.stdout),
        );
    }
}
