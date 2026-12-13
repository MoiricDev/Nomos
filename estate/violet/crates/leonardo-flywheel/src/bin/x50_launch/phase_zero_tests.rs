use std::fs;
use std::path::Path;

use leonardo_flywheel::sys_metrics::sha256_bytes;
use serde_json::json;

use super::*;

fn pin(root: &Path, name: &str, content: Value) -> Pin {
    let path = root.join(name);
    let bytes = serde_json::to_vec(&content).unwrap();
    fs::write(&path, &bytes).unwrap();
    Pin {
        path,
        sha256: sha256_bytes(&bytes),
    }
}

#[test]
fn generic_pass_assertion_does_not_establish_rehearsal_qualification() {
    let root = std::env::temp_dir().join(format!("x50-phase0-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let output = pin(
        &root,
        "output",
        json!({ "scenario_count":1, "total_turns":64, "error_turns":0, "max_kv_growth_bytes":0 }),
    );
    let shallow = pin(&root, "shallow", json!({"status": "passed", "mode":"gpu"}));
    assert!(verify_rehearsal(&shallow, &output).is_err());

    let worker = |turns| {
        pin(
            &root,
            "worker",
            json!({
                "status":"passed","mode":"gpu","worker_exit":0,
                "gpu":{
                    "profile":"x50-blade-rehearsal","x50_slot":"qualification",
                    "x50_candidate_exit":0,"x50_turns":turns,"x50_scenarios":1,
                    "x50_output_sha256":output.sha256,"gate_sha256":"c".repeat(64),
                    "final_bytes":0,"x50_swap_peak_bytes":0,"x50_titans_final_revision":8,
                    "x50_kv_ring_bytes":4096,"x50_titans_peak_bytes":1 << 20,
                    "x50_dmem_peak_bytes":2000u64 << 20,
                    "x50_child_rss_peak_bound_bytes":3000u64 << 20,
                    "x50_artifact_sha256":{"metron_agent":"a".repeat(64)},
                    "x50_model_sha256":{"v5_weights":"b".repeat(64)},
                }
            }),
        )
    };
    assert!(verify_rehearsal(&worker(63), &output).is_err());
    let valid = worker(64);
    assert_eq!(
        verify_rehearsal(&valid, &output).unwrap(),
        ("a".repeat(64), "b".repeat(64))
    );
    fs::write(&output.path, b"changed since worker ran").unwrap();
    assert!(verify_rehearsal(&valid, &output).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn incomplete_phase_zero_receipt_stops_launch() {
    let phase: PhaseZero = serde_json::from_value(json!({
        "schema":"violet-x50-phase0-launch-v1",
        "qualified_phase0":{"path":"/nonexistent","sha256":"a".repeat(64)},
        "gates":{},
        "train_shard_sha256":"a".repeat(64),
        "custody_receipt_sha256":"b".repeat(64),
        "authority_sha256":"c".repeat(64),
        "probe_sha256":"d".repeat(64),
        "custody_not_before_unix_seconds":1,
    }))
    .unwrap();
    let error = phase.verify().unwrap_err();
    assert!(error.to_string().contains("all four passed gates"));
}
