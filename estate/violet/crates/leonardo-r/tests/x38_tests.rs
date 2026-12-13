//! Study X-38 unit & integration verification tests for `crates/leonardo-r`.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use leonardo_verify::reducer::{ReducedStatus, reduce_cnf};
use serde::Serialize;

use leonardo_r::bcp::CnfIndex;
use leonardo_r::dataset::{
    CONFIRM_SEED, DEV_SEED, NUM_CHOICES, Stratum, cluster_digest_hex, generate_confirm_cohort,
    generate_dev_cohort, generate_train_cohort,
};
use leonardo_r::features::{FEATURE_DIM, extract_choice_features};
use leonardo_r::models::{
    HIDDEN_DIM, apply_sham_permutation, score_h_bcp, select_best_choice,
};
use leonardo_r::sha256::sha256_hex;
use leonardo_r::stats::{exact_sign_test_one_sided, paired_comparison};
use leonardo_r::train::{
    TrainExample, fit_gnn_mlp_ranker, fit_linear_ranker, gnn_mlp_loss_and_grads,
};

#[allow(dead_code)]
#[path = "../../../xtask/src/x34_gen.rs"]
mod x34_ref;

#[derive(Serialize)]
struct RefPayload<'a> {
    problem: &'a leonardo_verify::problem::OriginalProblem,
    binding: &'a leonardo_core::LoweringBinding,
    choice_vars: &'a [u32; NUM_CHOICES],
    root_costs: &'a [i64; NUM_CHOICES],
}

fn ref_cluster_digest(c: &x34_ref::X34Cluster) -> String {
    let p = RefPayload {
        problem: &c.problem,
        binding: &c.binding,
        choice_vars: &c.choice_vars,
        root_costs: &c.root_costs,
    };
    sha256_hex(&serde_json::to_vec(&p).expect("serialize ref cluster"))
}

#[test]
fn sha256_matches_nist_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn exact_x34_dev_and_confirm_sha256_parity() {
    let dev_new = generate_dev_cohort();
    let dev_ref = x34_ref::generate_cohort("dev", DEV_SEED, false);
    assert_eq!(dev_new.len(), 64);
    assert_eq!(dev_new.len(), dev_ref.len());
    for (a, b) in dev_new.iter().zip(dev_ref.iter()) {
        assert_eq!(a.cluster_id, b.cluster_id);
        assert_eq!(cluster_digest_hex(a), ref_cluster_digest(b));
    }

    let conf_new = generate_confirm_cohort();
    let conf_ref = x34_ref::generate_cohort("confirm", CONFIRM_SEED, true);
    assert_eq!(conf_new.len(), 64);
    assert_eq!(conf_new.len(), conf_ref.len());
    for (a, b) in conf_new.iter().zip(conf_ref.iter()) {
        assert_eq!(a.cluster_id, b.cluster_id);
        assert_eq!(cluster_digest_hex(a), ref_cluster_digest(b));
    }
}

#[test]
fn zero_overlap_across_train_dev_confirm() {
    let train = generate_train_cohort();
    let dev = generate_dev_cohort();
    let confirm = generate_confirm_cohort();
    assert_eq!(train.len(), 128);
    assert_eq!(dev.len(), 64);
    assert_eq!(confirm.len(), 64);

    let mut seen = BTreeSet::new();
    for c in train.iter().chain(dev.iter()).chain(confirm.iter()) {
        let d = cluster_digest_hex(c);
        assert!(seen.insert(d), "duplicate cluster digest across splits: {} #{}", c.cohort, c.cluster_id);
    }
    assert_eq!(seen.len(), 256);
}

#[test]
fn bcp_probe_soundness_and_forced_chain_detection() {
    let dev = generate_dev_cohort();
    for c in dev.iter().filter(|c| c.stratum == Stratum::ForcedChain).take(8) {
        let lowered = c.problem.lower_to_cnf().expect("lowering valid");
        let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);
        let idx = CnfIndex::build(&reduced);
        let mut conflict_free = 0usize;
        for &cv in &c.choice_vars {
            let probe = idx.probe_choice(&reduced, cv);
            let mut branch = reduced.residual_clauses.clone();
            branch.push(vec![i32::try_from(cv).unwrap()]);
            let br_red = reduce_cnf(reduced.total_vars, &branch);
            let ref_conflict = br_red.status == ReducedStatus::UnsatDetected;
            assert_eq!(
                probe.conflict_detected, ref_conflict,
                "BCP probe conflict disagrees with reduce_cnf on cluster {} choice {}",
                c.cluster_id, cv
            );
            if !probe.conflict_detected {
                conflict_free += 1;
            }
        }
        assert_eq!(conflict_free, 1, "ForcedChain must have exactly 1 BCP-conflict-free winner");

        let feats = extract_choice_features(c, &reduced);
        for row in &feats {
            for &val in row {
                assert!(val.is_finite(), "extracted feature must be finite");
            }
        }
        let h_scores = score_h_bcp(&feats);
        let picked = select_best_choice(&h_scores);
        assert_eq!(feats[picked][12], 0.0, "H-bcp must pick the conflict-free choice");
    }
}

#[test]
fn deterministic_training_and_gnn_mlp_gradient_check() {
    let dev = generate_dev_cohort();
    let mut examples = Vec::new();
    for c in dev.iter().take(6) {
        let lowered = c.problem.lower_to_cnf().expect("lowering valid");
        let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);
        let features = extract_choice_features(c, &reduced);
        let mut utilities = [0.0f64; NUM_CHOICES];
        for k in 0..NUM_CHOICES {
            utilities[k] = if features[k][12] < 0.5 { 2.8 } else { 0.0 };
        }
        examples.push(TrainExample {
            cluster_id: c.cluster_id,
            stratum: c.stratum.as_str().into(),
            features,
            utilities,
            elapsed_ms: [1.0; NUM_CHOICES],
            certified: [true; NUM_CHOICES],
        });
    }

    let lin_a = fit_linear_ranker(&examples, 1e-2, 0.05, 100);
    let lin_b = fit_linear_ranker(&examples, 1e-2, 0.05, 100);
    assert_eq!(lin_a.weights, lin_b.weights);

    let gnn_a = fit_gnn_mlp_ranker(&examples, 1e-2, 0.03, 50, 0x1234_5678);
    let gnn_b = fit_gnn_mlp_ranker(&examples, 1e-2, 0.03, 50, 0x1234_5678);
    assert_eq!(gnn_a.w1, gnn_b.w1);
    assert_eq!(gnn_a.b1, gnn_b.b1);
    assert_eq!(gnn_a.w2, gnn_b.w2);

    // Finite-difference check on exact analytic gradients for w2 and w1.
    let (_, gw1, gb1, gw2) = gnn_mlp_loss_and_grads(&gnn_a, &examples);
    let eps = 1e-6;
    for h in 0..HIDDEN_DIM.min(4) {
        let mut m_plus = gnn_a.clone();
        let mut m_minus = gnn_a.clone();
        m_plus.w2[h] += eps;
        m_minus.w2[h] -= eps;
        let num = (gnn_mlp_loss_and_grads(&m_plus, &examples).0
            - gnn_mlp_loss_and_grads(&m_minus, &examples).0)
            / (2.0 * eps);
        assert!((num - gw2[h]).abs() < 1e-5, "w2[{h}] grad mismatch: num={num} ana={}", gw2[h]);

        let mut mb_plus = gnn_a.clone();
        let mut mb_minus = gnn_a.clone();
        mb_plus.b1[h] += eps;
        mb_minus.b1[h] -= eps;
        let num_b = (gnn_mlp_loss_and_grads(&mb_plus, &examples).0
            - gnn_mlp_loss_and_grads(&mb_minus, &examples).0)
            / (2.0 * eps);
        assert!((num_b - gb1[h]).abs() < 1e-5, "b1[{h}] grad mismatch: num={num_b} ana={}", gb1[h]);

        for j in 0..FEATURE_DIM.min(4) {
            let mut mw_plus = gnn_a.clone();
            let mut mw_minus = gnn_a.clone();
            mw_plus.w1[h][j] += eps;
            mw_minus.w1[h][j] -= eps;
            let num_w = (gnn_mlp_loss_and_grads(&mw_plus, &examples).0
                - gnn_mlp_loss_and_grads(&mw_minus, &examples).0)
                / (2.0 * eps);
            assert!(
                (num_w - gw1[h][j]).abs() < 1e-5,
                "w1[{h}][{j}] grad mismatch: num={num_w} ana={}",
                gw1[h][j]
            );
        }
    }
}

#[test]
fn sham_permutation_is_non_identity_and_preserves_multiset() {
    let scores = [0.1, 0.2, 5.0, 0.3, 0.4, 0.5];
    let orig_best = select_best_choice(&scores);
    assert_eq!(orig_best, 2);
    for cid in 0..64 {
        let perm = apply_sham_permutation(&scores, 0x54A3_3801, cid);
        assert_ne!(select_best_choice(&perm), orig_best);
        let mut a = scores;
        let mut b = perm;
        a.sort_by(f64::total_cmp);
        b.sort_by(f64::total_cmp);
        assert_eq!(a, b);
    }
}

#[test]
fn exact_sign_test_and_bootstrap_sanity() {
    assert!((exact_sign_test_one_sided(8, 0) - (1.0 / 256.0)).abs() < 1e-12);
    assert!((exact_sign_test_one_sided(0, 0) - 1.0).abs() < 1e-12);
    let arm = vec![1.0; 16];
    let mut base = vec![1.0; 8];
    base.extend(vec![0.0; 8]);
    let cmp = paired_comparison("A", "B", 250, &arm, &base, 42);
    assert_eq!(cmp.n_pos, 8);
    assert_eq!(cmp.n_neg, 0);
    assert_eq!(cmp.n_ties, 8);
    assert!((cmp.delta - 0.5).abs() < 1e-12);
    assert!(cmp.ci95_low > 0.2 && cmp.ci95_high <= 0.8);
}
