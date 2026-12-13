//! Unit tests for Study X-37 (`Split::Train`, zero overlap, X-35 SHA parity, live `ViolationReport` gate).

use std::collections::{BTreeMap, BTreeSet};

use leonardo_verify::z3_adapter::Z3Adapter;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::admission::AdmissionStatus;
use crate::b0_lexical::{FrozenDraft, TickTrace};
use crate::benchmark::{
    PublicPromptCase, Split, Stratum, generate_split, generate_train_v2, system_prompt,
    user_prompt,
};
use crate::cir::{CirAtom, CirProposal, CmpOp, VarName, cir_json_schema};
use crate::flywheel::{
    build_train_flywheel, build_train_flywheel_v2, format_repair_prompt, gate_check_proposal,
};

#[derive(Serialize)]
struct ExportedPromptsTest {
    schema: String,
    split: Split,
    count: usize,
    system_prompt: String,
    cir_json_schema: serde_json::Value,
    cases: Vec<ExportedCaseTest>,
}

#[derive(Serialize)]
struct ExportedCaseTest {
    #[serde(flatten)]
    public: PublicPromptCase,
    user_prompt: String,
}

fn export_sha256(split: Split) -> String {
    let clusters = generate_split(split);
    let cases: Vec<ExportedCaseTest> = clusters
        .iter()
        .map(|c| {
            let public = c.to_public();
            let up = user_prompt(&public);
            ExportedCaseTest {
                public,
                user_prompt: up,
            }
        })
        .collect();
    let payload = ExportedPromptsTest {
        schema: "violet-x35-public-prompts-v1".into(),
        split,
        count: cases.len(),
        system_prompt: system_prompt().into(),
        cir_json_schema: cir_json_schema(),
        cases,
    };
    let raw = serde_json::to_vec_pretty(&payload).unwrap();
    let mut h = Sha256::new();
    h.update(&raw);
    format!("{:x}", h.finalize())
}

#[test]
fn x35_export_prompts_shas_are_bit_identical() {
    assert_eq!(
        export_sha256(Split::Dev),
        "497c9f898e2c0848caaa5e3dd0dcf693069fbe19a364f812fec297e3156ed5f5"
    );
    assert_eq!(
        export_sha256(Split::Confirm),
        "3d5caa521f7fa829c7658ed526b68f22e0289628fc1db2c21ed988a4999513ca"
    );
}

#[test]
fn train_split_is_512_balanced_and_disjoint_from_dev_and_confirm() {
    let train = generate_split(Split::Train);
    let dev = generate_split(Split::Dev);
    let confirm = generate_split(Split::Confirm);

    assert_eq!(train.len(), 512);
    assert_eq!(train.first().unwrap().cluster_id, "train-1000");
    assert_eq!(train.last().unwrap().cluster_id, "train-1511");

    let train_ids: BTreeSet<&str> = train.iter().map(|c| c.cluster_id.as_str()).collect();
    let dev_ids: BTreeSet<&str> = dev.iter().map(|c| c.cluster_id.as_str()).collect();
    let conf_ids: BTreeSet<&str> = confirm.iter().map(|c| c.cluster_id.as_str()).collect();
    assert_eq!(train_ids.len(), 512);
    assert!(train_ids.is_disjoint(&dev_ids));
    assert!(train_ids.is_disjoint(&conf_ids));

    let train_prose: BTreeSet<&str> = train.iter().map(|c| c.source_prose.as_str()).collect();
    let dev_prose: BTreeSet<&str> = dev.iter().map(|c| c.source_prose.as_str()).collect();
    let conf_prose: BTreeSet<&str> = confirm.iter().map(|c| c.source_prose.as_str()).collect();
    assert_eq!(train_prose.len(), 512, "all 512 train source_prose must be distinct");
    assert!(train_prose.is_disjoint(&dev_prose));
    assert!(train_prose.is_disjoint(&conf_prose));

    let mut counts: BTreeMap<Stratum, usize> = BTreeMap::new();
    for c in &train {
        *counts.entry(c.stratum).or_insert(0) += 1;
    }
    assert_eq!(counts[&Stratum::BoundaryStrictInclusive], 128);
    assert_eq!(counts[&Stratum::ConditionalPrecondition], 128);
    assert_eq!(counts[&Stratum::EquivalentRewrite], 96);
    assert_eq!(counts[&Stratum::ContradictionNegative], 80);
    assert_eq!(counts[&Stratum::AmbiguousUnderspecified], 80);
}

#[test]
fn gate_check_and_tick_trace_roundtrip() {
    let z3 = Z3Adapter::default();
    let dev = generate_split(Split::Dev);
    let c0 = &dev[0];
    let pub_c = c0.to_public();

    // Vacuous P => P must be rejected with exact ViolationReport code.
    let vac = CirProposal::ground(c0.gold.rule_dnf[0].clone(), c0.gold.rule_dnf.clone());
    let vac_json = serde_json::to_string(&vac).unwrap();
    let rep = gate_check_proposal(&pub_c, &vac_json, "test-model", "constrained", 42.0, &z3);
    assert!(!rep.admitted);
    assert_eq!(rep.status, AdmissionStatus::RejectedNonVacuity);
    assert_eq!(rep.code, "REJECTED_NON_VACUITY_VACUOUS_RULE");
    let repair_msg = format_repair_prompt(&vac_json, &rep);
    assert!(repair_msg.contains("REJECTED_NON_VACUITY_VACUOUS_RULE"));

    // Multi-tick FrozenDraft serializes & deserializes with tick traces preserved.
    let gold_json = serde_json::to_string(&c0.gold).unwrap();
    let draft = FrozenDraft {
        cluster_id: c0.cluster_id.clone(),
        model_id: "test-k3".into(),
        decoding_mode: "constrained".into(),
        raw_output: gold_json.clone(),
        latency_ms: 120.5,
        prompt_tokens: Some(300),
        completion_tokens: Some(40),
        error: None,
        ticks: Some(vec![TickTrace {
            tick: 1,
            raw_output: vac_json,
            latency_ms: 60.0,
            gate_latency_ms: rep.admission_latency_ms,
            prompt_tokens: Some(300),
            completion_tokens: Some(45),
            error: None,
            violation_report: Some(rep),
        }]),
    };
    let ser = serde_json::to_string(&draft).unwrap();
    let de: FrozenDraft = serde_json::from_str(&ser).unwrap();
    assert_eq!(de.raw_output, gold_json);
    assert_eq!(de.ticks.as_ref().unwrap().len(), 1);
}

#[test]
fn build_train_flywheel_verifies_all_512_clusters_and_repairs() {
    let z3 = Z3Adapter::default();
    let ds = build_train_flywheel(&z3).expect("train flywheel must build cleanly");
    assert_eq!(ds.accept_examples.len(), 512);
    assert!(ds.accept_examples.iter().all(|e| e.gate_verified));
    assert!(ds.contrastive_pairs.len() >= 1000);
    let repairs = ds.contrastive_pairs.iter().filter(|p| p.is_gate_repair).count();
    assert!(repairs >= 400, "expected >= 400 live gate-rejected repair pairs, got {repairs}");
    // Verify at least one scope-ambiguity witness and contradiction witness were produced live.
    assert!(ds.contrastive_pairs.iter().any(|p| p.violation_report.code == "UNKNOWN_AMBIGUITY_SCOPE_WITNESS"));
    assert!(ds.contrastive_pairs.iter().any(|p| p.violation_report.code == "REJECTED_CONTRADICTION_WITNESS"));
    assert!(ds.contrastive_pairs.iter().any(|p| p.violation_report.code == "REJECTED_NON_VACUITY_VACUOUS_RULE"));
    // Verify a valid atom check helper exists
    let _ = CirAtom::new(VarName::RiskScore, CmpOp::Lt, 25);
}

#[test]
fn train_v2_is_1024_paraphrase_diverse_and_disjoint_from_dev_and_confirm() {
    let train = generate_train_v2();
    let dev = generate_split(Split::Dev);
    let confirm = generate_split(Split::Confirm);

    assert_eq!(train.len(), 1024);
    assert_eq!(train.first().unwrap().cluster_id, "train-2000");
    assert_eq!(train.last().unwrap().cluster_id, "train-3023");

    let train_ids: BTreeSet<&str> = train.iter().map(|c| c.cluster_id.as_str()).collect();
    let dev_ids: BTreeSet<&str> = dev.iter().map(|c| c.cluster_id.as_str()).collect();
    let conf_ids: BTreeSet<&str> = confirm.iter().map(|c| c.cluster_id.as_str()).collect();
    assert_eq!(train_ids.len(), 1024);
    assert!(train_ids.is_disjoint(&dev_ids));
    assert!(train_ids.is_disjoint(&conf_ids));

    let train_prose: BTreeSet<&str> = train.iter().map(|c| c.source_prose.as_str()).collect();
    let dev_prose: BTreeSet<&str> = dev.iter().map(|c| c.source_prose.as_str()).collect();
    let conf_prose: BTreeSet<&str> = confirm.iter().map(|c| c.source_prose.as_str()).collect();
    assert_eq!(train_prose.len(), 1024, "all 1024 train v2 source_prose must be distinct");
    assert!(train_prose.is_disjoint(&dev_prose));
    assert!(train_prose.is_disjoint(&conf_prose));

    let mut counts: BTreeMap<Stratum, usize> = BTreeMap::new();
    for c in &train {
        *counts.entry(c.stratum).or_insert(0) += 1;
    }
    assert_eq!(counts[&Stratum::BoundaryStrictInclusive], 256);
    assert_eq!(counts[&Stratum::ConditionalPrecondition], 256);
    assert_eq!(counts[&Stratum::EquivalentRewrite], 208);
    assert_eq!(counts[&Stratum::ContradictionNegative], 152);
    assert_eq!(counts[&Stratum::AmbiguousUnderspecified], 152);
}

#[test]
fn build_train_flywheel_v2_verifies_all_1024_clusters_and_anti_abstention_pairs() {
    let z3 = Z3Adapter::default();
    let ds = build_train_flywheel_v2(&z3).expect("train flywheel v2 must build cleanly");
    assert_eq!(ds.schema, "violet-x39-train-flywheel-v2");
    assert_eq!(ds.accept_examples.len(), 1024);
    assert!(ds.accept_examples.iter().all(|e| e.gate_verified));
    assert!(ds.contrastive_pairs.len() >= 3000);
    let repairs = ds.contrastive_pairs.iter().filter(|p| p.is_gate_repair).count();
    assert!(repairs >= 900, "expected >= 900 live gate-rejected repair pairs, got {repairs}");
    assert!(ds.contrastive_pairs.iter().any(|p| p.negative_kind == "false_abstain_ambiguous"));
    assert!(ds.contrastive_pairs.iter().any(|p| p.negative_kind == "false_abstain_contradiction"));
    assert!(ds.contrastive_pairs.iter().any(|p| p.violation_report.code == "UNKNOWN_AMBIGUITY_SCOPE_WITNESS"));
    assert!(ds.contrastive_pairs.iter().any(|p| p.violation_report.code == "REJECTED_CONTRADICTION_WITNESS"));
}
