//! End-to-end CLI smoke tests for `nomos-ctl` against a temporary SQLite ledger.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn nomos_ctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_nomos-ctl")
}

fn temp_db_path(name: &str) -> PathBuf {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("nomos-ctl-smoke-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).expect("create temp test dir");
    base.join("offload.sqlite3")
}

fn run_ctl(args: &[&str]) -> Value {
    let out = Command::new(nomos_ctl_bin())
        .args(args)
        .output()
        .expect("spawn nomos-ctl");
    assert!(
        out.status.success(),
        "nomos-ctl {:?} failed: stderr={}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("valid JSON stdout")
}

#[test]
fn profiles_json_prints_all_approved_profiles() {
    let json = run_ctl(&["profiles", "--json"]);
    let profiles = json["profiles"].as_array().expect("profiles array");
    assert_eq!(profiles.len(), 8);
    assert!(
        profiles
            .iter()
            .any(|p| p["machine_type"] == "c3-highmem-8" && p["spot_uusd_per_sec"] == 52)
    );
    assert!(
        profiles
            .iter()
            .any(|p| p["machine_type"] == "c3d-standard-16-lssd" && p["spot_uusd_per_sec"] == 56)
    );
}

#[test]
fn budget_burst_plan_and_audit_end_to_end_sqlite() {
    let db = temp_db_path("e2e");
    let db_str = db.to_str().expect("utf8 path");

    let budget_before = run_ctl(&["budget", "--db", db_str]);
    assert_eq!(budget_before["month_reserved_uusd"], 0);
    assert_eq!(budget_before["active_lease_count"], 0);

    let plan = run_ctl(&[
        "burst",
        "plan",
        "--profile",
        "c3-highmem-8",
        "--mins",
        "30",
        "--job-id",
        "smoke-01",
        "--db",
        db_str,
    ]);
    assert_eq!(plan["decision"], "admit");
    assert_eq!(plan["state"], "Admitted");
    assert_eq!(plan["zone"], "us-central1-a");
    let worst_case = plan["worst_case_uusd"].as_u64().expect("worst_case_uusd");
    assert!(worst_case > 0);

    let budget_after = run_ctl(&["budget", "--db", db_str]);
    assert_eq!(budget_after["month_reserved_uusd"], worst_case);
    assert_eq!(budget_after["active_lease_count"], 1);

    let audit = run_ctl(&["audit", "--db", db_str]);
    assert_eq!(audit["active_lease_count"], 1);
    assert_eq!(audit["suspect_unreaped_count"], 0);
    assert_eq!(audit["active_leases"][0]["owner"], "smoke-01");
}

#[test]
fn mesh_status_reports_ula_prefix() {
    let json = run_ctl(&["mesh", "status"]);
    assert_eq!(json["ula_prefix"], "fd4e:6f6d:6f73::/48");
    assert_eq!(json["status"], "ready");
}

#[cfg(not(feature = "cloud-gcs"))]
#[test]
fn audit_gcs_bucket_fails_closed_without_cloud_gcs_feature() {
    let db = temp_db_path("gcs-disabled");
    let db_str = db.to_str().expect("utf8 path");
    let out = Command::new(nomos_ctl_bin())
        .args([
            "audit",
            "--db",
            db_str,
            "--gcs-bucket",
            "moiric-offload-cache",
        ])
        .output()
        .expect("spawn nomos-ctl");
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("cloud-gcs"),
        "expected cloud-gcs feature guidance, got: {stderr}"
    );
}
