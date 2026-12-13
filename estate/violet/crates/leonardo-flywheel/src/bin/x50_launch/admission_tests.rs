use super::*;
use crate::ledger::now_epoch;
use serde_json::{Value, json};

#[test]
fn colab_pilot_admission_uses_train_evidence_and_full_run_requires_local_scoring() {
    let root = std::env::temp_dir().join(format!("x50-colab-admission-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let hash = |digit: char| digit.to_string().repeat(64);
    let write = |name: &str, payload: Value| {
        let path = root.join(name);
        let bytes = serde_json::to_vec(&payload).unwrap();
        fs::write(&path, &bytes).unwrap();
        json!({"path":path,"sha256":sha256_bytes(&bytes)})
    };

    let brain = hash('a');
    let shard = hash('b');
    let probe = hash('c');
    let binary = write("trainer", json!("fixture binary"));
    let authority = write("authority", json!("fixture verification authority"));
    let limit = write(
        "limits",
        json!({"schema_version":1,"maximum_linear_spectral_bound":4,"minimum_participation_ratio":2,
               "maximum_workspace_abs":4,"maximum_thought_abs":4,"maximum_rollout_amplification":4}),
    );
    let now = now_epoch().unwrap();
    let references = [
        "real_conversations",
        "stateful_multi_turn_dev",
        "stateful_multi_turn_confirm",
        "sansio_48",
        "x17_held_families",
        "arc_agi_1",
        "arc_agi_2",
        "hle",
        "custodian1024",
    ]
    .into_iter()
    .map(|name| {
        (
            name,
            json!({"records_checked":3000,"overlap":0,"sha256":hash('d')}),
        )
    })
    .collect::<BTreeMap<_, _>>();
    let custody = write(
        "custody",
        json!({"schema":"x50-custody-v1","shard_sha256":shard,
        "audited_at_unix_seconds":now,"overlap_audit":0,"references":references}),
    );
    let readings: Vec<_> = (1..=32).map(|depth| json!({"depth":depth,
        "workspace_max_abs":1,"thought_max_abs":1,"measured_amplification":1,"participation_ratio":3})).collect();
    let stability = write(
        "stability",
        json!({"brain_sha256":brain,"train_shard_sha256":shard,
        "policy_sha256":limit["sha256"],"maximum_weight_spectral_bound":2,"by_depth":readings}),
    );
    let invariants = write(
        "invariants",
        json!({"schema":"violet-x50-train-invariants-v1",
        "train_shard_sha256":shard,"probe_sha256":probe,"checks":{"gradient_reach":true,
            "outcome_isolation":true,"matched_reconstruction":true,"held_family_separation":true}}),
    );
    let train = write(
        "train",
        json!({"schema":"violet-x50-train-qualification-v1","brain_sha256":brain,
        "inputs":{"train_shard_sha256":shard,"custody_receipt_sha256":custody["sha256"],
            "authority_sha256":authority["sha256"],"probe_sha256":probe,"custody_not_before_unix_seconds":now - 1},
        "evidence":[custody,authority,limit,stability,invariants]}),
    );
    let elf = write("elf", json!({"sha256":binary["sha256"]}));
    let bundle = write(
        "bundle",
        json!({"schema":"barb.x50.bundle-preflight.v1",
        "repo":"kmosoti/barb","private":true,"revision":"a".repeat(40),"index":"x50/train/index.json",
        "index_sha256":hash('e'),"manifest_sha256":hash('f'),"train_shard_sha256":shard,
        "custody_receipt_sha256":custody["sha256"],"authority_sha256":authority["sha256"],
        "brain_sha256":brain,"probe_sha256":probe,"max_steps":16384,"arm":"t1","resume_sha256":null}),
    );
    let preflight = write(
        "preflight",
        json!({"schema":"violet-x50-colab-preflight-v2",
        "arm":"t1","gpu":"a100_high_mem","required_vram_mib":24000,"binary_sha256":binary["sha256"],
        "train_qualification_sha256":train["sha256"],"train_shard_sha256":shard,
        "custody_receipt_sha256":custody["sha256"],"private_storage":bundle,"elf_abi":elf}),
    );
    let mut job: Job = serde_json::from_value(json!({"schema":"violet-x50-colab-job-v2",
        "attempt_id":"test-t1a","arm":"t1","stage":"pilot","gpu":"a100_high_mem","binary":binary,
        "preregistration":write("protocol", json!("fixture protocol")),"preflight":preflight,
        "train_qualification":train,"candidates":{},"max_minutes":8,"wall_seconds":600,"step_limit":4,
        "final_slice":true})).unwrap();

    let ledger = Ledger::default();
    assert_eq!(job.validate(&ledger).unwrap().0, 192);
    job.stage = Stage::Full;
    let error = job.validate(&ledger).err().unwrap();
    assert!(
        error
            .to_string()
            .contains("missing local promotion evidence")
    );
    job.stage = Stage::Pilot;
    fs::write(root.join("custody"), b"tampered").unwrap();
    assert!(job.validate(&ledger).is_err());
    fs::remove_dir_all(root).unwrap();
}
