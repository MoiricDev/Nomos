//! Study X-46 harness regression tests (split 2) in `leonardo-lexical`:
//! 1. Parametric `S1..S5` `partition_barb_train_lease` connectedness, disjointness & overlap audit
//! 2. Unified-envelope `export_x46_eval` parity across `DirectDnf`, `CompactSir`, and `H46a`
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use leonardo_lexical::x46_barb::{
    ExperienceRecordV0, LeasePartitionPolicy, LeaseStratum, X46EvalExportConfig, export_x46_eval,
    partition_barb_train_lease, partition_barb_train_lease_jsonl,
};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("violet-x46-lease-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn exp_rec(
    record_id: &str,
    modality: &str,
    verifier_label: &str,
    prompt_sha: &str,
    cluster_id: Option<&str>,
    prose: &str,
) -> ExperienceRecordV0 {
    let mut metadata = BTreeMap::new();
    if let Some(cid) = cluster_id {
        metadata.insert("cluster_id".into(), cid.into());
    }
    metadata.insert("raw_rule_prose".into(), prose.into());
    ExperienceRecordV0 {
        record_id: record_id.into(),
        study_origin: "X-46".into(),
        modality: modality.into(),
        split: "train".into(),
        prompt_sha256: prompt_sha.into(),
        input_text: prose.into(),
        positive_transition: "{}".into(),
        negative_transition: None,
        negative_kind: None,
        verifier_label: verifier_label.into(),
        metadata,
    }
}

#[test]
fn lease_partition_s1_s5_connected_components_are_disjoint_and_zero_overlap() {
    let dir = temp_dir("lease");
    let jsonl = dir.join("train.jsonl");
    let out = dir.join("train_lease_v1.json");
    let recs = [
        exp_rec(
            "r0",
            "transition_world",
            "ground",
            "sha_s1",
            Some("c0"),
            "unique zero rule 990",
        ),
        exp_rec(
            "r1",
            "transition_world",
            "ground",
            "sha_shared",
            Some("c1"),
            "unique alpha rule 991",
        ),
        exp_rec(
            "r2",
            "transition_world",
            "contradiction",
            "sha_shared",
            Some("c1"),
            "unique alpha rule 991",
        ),
        exp_rec(
            "r3",
            "verifier_contrastive_1bit",
            "ground",
            "sha_s2",
            Some("c2"),
            "unique beta rule 992",
        ),
        exp_rec(
            "r4",
            "formal_spec_compact_sir",
            "ground",
            "sha_s3",
            Some("c3"),
            "unique gamma rule 993",
        ),
        exp_rec(
            "r5",
            "sansio_rust",
            "ground",
            "sha_s5",
            Some("c5"),
            "unique delta fn 995",
        ),
        exp_rec(
            "r6",
            "evidence_claim",
            "ground",
            "sha_link",
            Some("c3"),
            "unique link prose 996",
        ),
    ];
    let body: String = recs
        .iter()
        .map(|r| serde_json::to_string(r).unwrap() + "\n")
        .collect();
    fs::write(&jsonl, body).unwrap();

    let lease = partition_barb_train_lease_jsonl(&jsonl, &out, &LeasePartitionPolicy::default())
        .expect("partition_barb_train_lease_jsonl");
    assert_eq!(lease.total_records, 7);
    assert!(
        lease.disjointness_audit.all_zero,
        "disjointness failed: {:?}",
        lease.disjointness_audit
    );
    assert!(
        lease.overlap_audit.all_zero,
        "overlap failed: {:?}",
        lease.overlap_audit
    );
    for s in LeaseStratum::ALL {
        assert!(
            lease.strata[s.as_str()].record_count >= 1,
            "missing stratum {}",
            s.as_str()
        );
    }
    let linked = lease
        .components
        .iter()
        .find(|c| c.record_ids.contains(&"r1".to_string()))
        .unwrap();
    assert_eq!(linked.record_ids, vec!["r1", "r2"]);
    assert_eq!(linked.stratum, LeaseStratum::S4);

    let bad = vec![exp_rec(
        "r_bad",
        "unknown_modality",
        "ground",
        "sha_x",
        None,
        "orphan prompt",
    )];
    assert!(partition_barb_train_lease(&bad, None, &LeasePartitionPolicy::default()).is_err());

    let mut non_train = exp_rec(
        "r_conf",
        "transition_world",
        "ground",
        "sha_c",
        None,
        "confirm leak",
    );
    non_train.split = "confirm".into();
    assert!(
        partition_barb_train_lease(&[non_train], None, &LeasePartitionPolicy::default()).is_err()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn export_x46_eval_produces_unified_envelope_and_splits() {
    let dir = temp_dir("export-x46");
    let cfg = X46EvalExportConfig {
        verify_bench48_gold: false,
        bench48_timeout_ms: 2_000,
    };
    let manifest = export_x46_eval(&dir, &cfg).expect("export_x46_eval");
    assert_eq!(manifest.schema, "violet-x46-eval-manifest-v1");
    assert_eq!(manifest.prompts_counts.get("calib_lexical_h46a"), Some(&32));
    assert_eq!(
        manifest.prompts_counts.get("confirm256_lexical_direct_dnf"),
        Some(&256)
    );
    assert_eq!(
        manifest.prompts_counts.get("legacy_confirm_h46a"),
        Some(&64)
    );
    assert_eq!(manifest.prompts_counts.get("sansio_bench48"), Some(&48));

    let p_dnf: serde_json::Value = serde_json::from_slice(
        &fs::read(&manifest.prompts_paths["calib_lexical_direct_dnf"]).unwrap(),
    )
    .unwrap();
    let p_h46: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest.prompts_paths["calib_lexical_h46a"]).unwrap())
            .unwrap();
    let e_dnf = p_dnf["cases"][0]["user_prompt"]
        .as_str()
        .unwrap()
        .rsplit_once("\nExtract authoritative")
        .unwrap()
        .0;
    let e_h46 = p_h46["cases"][0]["user_prompt"]
        .as_str()
        .unwrap()
        .rsplit_once("\nExtract authoritative")
        .unwrap()
        .0;
    assert_eq!(
        e_dnf, e_h46,
        "unified envelope differed across direct_dnf and h46a"
    );

    let _ = fs::remove_dir_all(&dir);
}
