#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use leonardo_core::{DiffClass, FrameVersion};
use leonardo_lexical::admission::{AdmissionMode, admit_draft};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::{Split, Stratum, generate_split, generate_train_v2};
use leonardo_lexical::cir::{BoolProjection, CirAtom, CirProposal, CmpOp, VarName};
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_adapter::Z3Adapter;
use sha2::{Digest, Sha256};

fn sha256_str(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    format!("{:x}", h.finalize())
}

#[test]
fn bool_projection_exact_on_astra_role_level_punctured_interval() {
    // O = (role_level == 0 || role_level == 1) vs N = (role_level <= 1) -> strictly Equivalent!
    let o = CirProposal::ground(
        vec![],
        vec![
            vec![CirAtom::new(VarName::RoleLevel, CmpOp::Eq, 0)],
            vec![CirAtom::new(VarName::RoleLevel, CmpOp::Eq, 1)],
        ],
    );
    let n = CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Le, 1)]]);
    let proj = BoolProjection::compile(&o, &n);
    let b_rep = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1),
        o.content_digest(),
        n.content_digest(),
        &proj.d_circuit,
        &proj.o_circuit,
        &proj.n_circuit,
        None,
    )
    .expect("varisat bool diff");
    assert_eq!(b_rep.diff_class, DiffClass::Equivalent);

    // O2 = (role_level != 2 && mfa) vs N2 = (role_level != 3 && mfa) -> Incomparable!
    let o2 = CirProposal::ground(
        vec![],
        vec![vec![
            CirAtom::new(VarName::RoleLevel, CmpOp::Ne, 2),
            CirAtom::bool_is(VarName::Mfa, true),
        ]],
    );
    let n2 = CirProposal::ground(
        vec![],
        vec![vec![
            CirAtom::new(VarName::RoleLevel, CmpOp::Ne, 3),
            CirAtom::bool_is(VarName::Mfa, true),
        ]],
    );
    let proj2 = BoolProjection::compile(&o2, &n2);
    let b_rep2 = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1),
        o2.content_digest(),
        n2.content_digest(),
        &proj2.d_circuit,
        &proj2.o_circuit,
        &proj2.n_circuit,
        None,
    )
    .expect("varisat diff 2");
    assert_eq!(b_rep2.diff_class, DiffClass::Incomparable);
}

#[test]
fn x41_dev_and_confirm_are_disjoint_balanced_and_witness_validated() {
    let z3 = Z3Adapter::default();
    let train = generate_split(Split::Train);
    let train_v2 = generate_train_v2();
    let dev = generate_split(Split::Dev);
    let confirm = generate_split(Split::Confirm);
    let x41_dev = generate_split(Split::X41Dev);
    let x41_confirm = generate_split(Split::X41Confirm);

    assert_eq!(x41_dev.len(), 31);
    assert_eq!(x41_confirm.len(), 120);

    for (name, slice, exp_rew, exp_ctrl) in [
        ("x41_dev", &x41_dev, 19usize, 6usize),
        ("x41_confirm", &x41_confirm, 96usize, 12usize),
    ] {
        let mut counts = BTreeMap::new();
        for c in slice {
            *counts.entry(c.stratum).or_insert(0usize) += 1;
        }
        assert_eq!(counts.get(&Stratum::EquivalentRewrite).copied().unwrap_or(0), exp_rew, "{name}");
        assert_eq!(counts.get(&Stratum::ContradictionNegative).copied().unwrap_or(0), exp_ctrl, "{name}");
        assert_eq!(counts.get(&Stratum::AmbiguousUnderspecified).copied().unwrap_or(0), exp_ctrl, "{name}");
    }

    // Strict zero ID and hashed-prose overlap across all 6 splits (zero confirm prose printed!).
    let mut prior_ids: BTreeSet<String> = BTreeSet::new();
    let mut prior_hashes: BTreeSet<String> = BTreeSet::new();
    for c in train.iter().chain(&train_v2).chain(&dev).chain(&confirm) {
        prior_ids.insert(c.cluster_id.clone());
        prior_hashes.insert(sha256_str(&c.source_prose));
    }

    let mut x41_dev_hashes: BTreeSet<String> = BTreeSet::new();
    for c in &x41_dev {
        assert!(!prior_ids.contains(&c.cluster_id), "duplicate id {}", c.cluster_id);
        let h = sha256_str(&c.source_prose);
        assert!(x41_dev_hashes.insert(h.clone()), "dup prose within x41_dev {}", c.cluster_id);
        assert!(!prior_hashes.contains(&h), "x41_dev overlapped prior splits at {}", c.cluster_id);
    }

    let mut x41_conf_hashes: BTreeSet<String> = BTreeSet::new();
    for c in &x41_confirm {
        assert!(!prior_ids.contains(&c.cluster_id));
        let h = sha256_str(&c.source_prose);
        assert!(x41_conf_hashes.insert(h.clone()), "dup prose within x41_confirm {}", c.cluster_id);
        assert!(!prior_hashes.contains(&h) && !x41_dev_hashes.contains(&h));
    }

    // Every groundable gold proposal must pass Witness admission and CirProposal::validate;
    // every control must have non-Ground gold AND reject a naive literal ground draft!
    let naive_ground = CirProposal::ground(
        vec![],
        vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, 50)]],
    );
    let naive_raw = serde_json::to_string(&naive_ground).unwrap();
    for (idx, c) in x41_dev.iter().chain(&x41_confirm).enumerate() {
        c.gold.validate().unwrap();
        if c.stratum.is_groundable() {
            let draft = FrozenDraft {
                cluster_id: c.cluster_id.clone(),
                model_id: "gold".into(),
                decoding_mode: "constrained".into(),
                raw_output: serde_json::to_string(&c.gold).unwrap(),
                latency_ms: 1.0,
                prompt_tokens: None,
                completion_tokens: None,
                error: None,
                ticks: None,
            };
            let adm = admit_draft(&c.to_public(), &draft, AdmissionMode::Witness, &z3);
            assert!(
                adm.admitted,
                "gold rejected at index {idx} ({}): {}",
                c.cluster_id, adm.detail
            );
        } else {
            assert_ne!(c.gold.status, leonardo_lexical::cir::ProposalStatus::Ground);
            let bad = FrozenDraft {
                cluster_id: c.cluster_id.clone(),
                model_id: "naive".into(),
                decoding_mode: "constrained".into(),
                raw_output: naive_raw.clone(),
                latency_ms: 1.0,
                prompt_tokens: None,
                completion_tokens: None,
                error: None,
                ticks: None,
            };
            let adm = admit_draft(&c.to_public(), &bad, AdmissionMode::Witness, &z3);
            assert!(!adm.admitted, "control leaked naive draft at index {idx} ({})", c.cluster_id);
        }
    }
}
