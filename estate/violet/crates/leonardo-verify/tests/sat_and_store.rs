use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use leonardo_core::{
    ContentDigest, FrameVersion, LoweringBinding, OverflowSemantics, PublicVarMapping,
    VerificationOutcome, ViolationKind,
};
use leonardo_verify::VerifyError;
use leonardo_verify::problem::{OriginalConstraint, OriginalProblem, lifted_evaluate};
use leonardo_verify::reducer::{ReducedStatus, reduce_cnf};
use leonardo_verify::sat_checker::{
    SatOutcome, certify_original_problem, solve_and_check_cnf, verify_raw_varisat_proof,
};
use leonardo_verify::store::{CommitRequest, CommitResult, CommitStore};

fn make_binding(num_vars: usize, flip_first: bool) -> LoweringBinding {
    let public_var_map = (1..=num_vars)
        .map(|i| PublicVarMapping {
            name: format!("v{i}"),
            var_id: u32::try_from(i).unwrap(),
            positive_polarity: !(flip_first && i == 1),
            width_bits: 1,
            overflow: OverflowSemantics::Boolean,
        })
        .collect();
    LoweringBinding {
        version: FrameVersion::v1(1),
        spec_root: ContentDigest([1u8; 32]),
        source_root: ContentDigest([2u8; 32]),
        cir_schema_digest: ContentDigest([3u8; 32]),
        cir_instance_digest: ContentDigest([4u8; 32]),
        compiler_revision: "v1".into(),
        compiler_executable_digest: ContentDigest([5u8; 32]),
        public_var_map,
        auxiliary_namespace: "aux".into(),
        projection_map: BTreeMap::new(),
        query_digest: ContentDigest([6u8; 32]),
        assumptions_digest: ContentDigest([7u8; 32]),
        checker_id: "varisat-checker-0.2.2".into(),
        proof_format: "varisat".into(),
    }
}

#[test]
fn reducer_lifts_forced_chains_and_lifted_eval_checks_resource_cap() {
    let problem = OriginalProblem {
        num_vars: 4,
        constraints: vec![
            OriginalConstraint::Clause { lits: vec![1] },
            OriginalConstraint::Clause { lits: vec![-1, 2] },
            OriginalConstraint::ExactlyOne { lits: vec![3, 4] },
            OriginalConstraint::ResourceCap {
                terms: vec![(1, 3), (2, 2), (3, 4), (4, 1)],
                max_cap: 7,
            },
        ],
        var_names: BTreeMap::new(),
    };
    let cnf = problem.lower_to_cnf().unwrap();
    let reduced = reduce_cnf(cnf.total_vars, &cnf.clauses);
    assert_ne!(reduced.status, ReducedStatus::UnsatDetected);
    assert_eq!(reduced.forced.get(&1), Some(&true));
    assert_eq!(reduced.forced.get(&2), Some(&true));
    // Must pick var 4 (cost 1 -> total 6 <= 7) instead of var 3 (cost 4 -> total 9 > 7).
    let binding = make_binding(4, false);
    let outcome = certify_original_problem(&problem, &binding, None).unwrap();
    assert!(matches!(outcome, VerificationOutcome::CertifiedSat { .. }));

    // Flipping polarity in binding must fail original-problem evaluation.
    let bad_binding = make_binding(4, true);
    let bad = certify_original_problem(&problem, &bad_binding, None).unwrap();
    assert!(matches!(bad, VerificationOutcome::Refuted { .. }));
}

#[test]
fn varisat_proof_checker_verifies_unsat_and_rejects_tampered_proofs() {
    // Pigeonhole 3 pigeons into 2 holes (6 vars) -> UNSAT.
    let clauses = vec![
        vec![1, 2],
        vec![3, 4],
        vec![5, 6],
        vec![-1, -3],
        vec![-1, -5],
        vec![-3, -5],
        vec![-2, -4],
        vec![-2, -6],
        vec![-4, -6],
    ];
    let out = solve_and_check_cnf(6, &clauses, &[], Some(Instant::now() + Duration::from_secs(2)))
        .unwrap();
    let proof_bytes = match out {
        SatOutcome::Unsat {
            proof_bytes,
            checked_unsat_events,
            ..
        } => {
            assert!(checked_unsat_events >= 1);
            proof_bytes
        }
        other => panic!("expected checked UNSAT, got {other:?}"),
    };

    // Tamper: drop proof end / mutate bytes.
    let truncated = &proof_bytes[..proof_bytes.len().saturating_sub(4)];
    assert!(matches!(
        verify_raw_varisat_proof(&clauses, &[], truncated),
        Err(VerifyError::ProofRejected(_))
    ));

    // Tamper: supply a SAT formula's clause list against an UNSAT proof -> checker fails.
    let weaker_clauses = vec![vec![1, 2], vec![3, 4]];
    assert!(matches!(
        verify_raw_varisat_proof(&weaker_clauses, &[], &proof_bytes),
        Err(VerifyError::ProofRejected(_))
    ));

    // Tamper: supply proof for SAT formula (lacks Unsat transcript event).
    let sat_clauses = vec![vec![1, 2]];
    let sat_res = solve_and_check_cnf(2, &sat_clauses, &[], None).unwrap();
    assert!(matches!(sat_res, SatOutcome::Sat { .. }));

    // Lifted evaluator catches bad polarity on direct call too.
    let problem = OriginalProblem {
        num_vars: 2,
        constraints: vec![OriginalConstraint::ExactlyOne { lits: vec![1, 2] }],
        var_names: BTreeMap::new(),
    };
    let bad = make_binding(2, true);
    let err = lifted_evaluate(&problem, &bad, &[1, -2]).unwrap_err();
    assert_eq!(err.kind, ViolationKind::CounterexampleWitness);
}

#[test]
fn sqlite_store_enforces_concurrent_withdrawal_support_groups_and_dag_merge_invariant() {
    let tmp = std::env::temp_dir().join(format!(
        "leonardo_store_test_{}.sqlite3",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp);
    let _ = std::fs::remove_file(tmp.with_extension("sqlite3-wal"));
    let _ = std::fs::remove_file(tmp.with_extension("sqlite3-shm"));

    let spec_root = ContentDigest([0x11; 32]);
    let lowering = ContentDigest([0x22; 32]);
    {
        let mut s1 = CommitStore::open(&tmp).unwrap();
        s1.bootstrap_genesis(spec_root, 1, lowering, 100, "rev0").unwrap();
        // Foundations a and b, and alternative support (a OR b) for target "claim1".
        s1.register_support_group("g_a", "a", "foundation", &[]).unwrap();
        s1.register_support_group("g_b", "b", "foundation", &[]).unwrap();
        s1.register_support_group("g_c1_a", "claim1", "via a", &["a"]).unwrap();
        s1.register_support_group("g_c1_b", "claim1", "via b", &["b"]).unwrap();

        // Withdrawing `a` leaves `claim1` live via `b`.
        s1.withdraw("a", "retracted a").unwrap();
        assert!(s1.live_nodes().unwrap().contains("claim1"));

        // Writer 2 withdraws `b` concurrently before Writer 1 commits against `claim1`.
        let mut s2 = CommitStore::open(&tmp).unwrap();
        s2.withdraw("b", "retracted b").unwrap();
        assert!(!s1.live_nodes().unwrap().contains("claim1"));

        let blocked = s1.commit(&CommitRequest {
            rev_id: "rev_bad_sup".into(),
            expected_parents: vec!["rev0".into()],
            expected_spec_root: spec_root,
            expected_epoch: 1,
            lowering_digest: lowering,
            proposal_digest: ContentDigest([0x33; 32]),
            required_supports: vec!["claim1".into()],
            outcome_json: "\"sat\"".into(),
            spend_delta: 10,
        });
        assert!(matches!(
            blocked,
            Err(VerifyError::Violation(ref r)) if r.kind == ViolationKind::StaleFence
        ));

        // Add fresh foundation "ok_sup", branch A (spend 70) and branch B (spend 60).
        s1.register_support_group("g_ok", "ok_sup", "foundation", &[]).unwrap();
        let req_a = CommitRequest {
            rev_id: "branch_a".into(),
            expected_parents: vec!["rev0".into()],
            expected_spec_root: spec_root,
            expected_epoch: 1,
            lowering_digest: lowering,
            proposal_digest: ContentDigest([0x44; 32]),
            required_supports: vec!["ok_sup".into()],
            outcome_json: "\"a\"".into(),
            spend_delta: 70,
        };
        assert_eq!(s1.commit(&req_a).unwrap(), CommitResult::Committed { seq: 1 });
        // Idempotent duplicate retry returns Duplicate.
        assert_eq!(s1.commit(&req_a).unwrap(), CommitResult::Duplicate { seq: 1 });

        // Stale parent "rev0" fails without fork.
        let stale = s1.commit(&CommitRequest {
            rev_id: "stale_try".into(),
            expected_parents: vec!["rev0".into()],
            expected_spec_root: spec_root,
            expected_epoch: 1,
            lowering_digest: lowering,
            proposal_digest: ContentDigest([0x55; 32]),
            required_supports: vec!["ok_sup".into()],
            outcome_json: "\"stale\"".into(),
            spend_delta: 5,
        });
        assert!(matches!(stale, Err(VerifyError::Violation(_))));

        // Fork rev0 explicitly to create a second DAG branch B spending 60 (locally <= 100).
        s1.fork_head_at("rev0").unwrap();
        s1.commit(&CommitRequest {
            rev_id: "branch_b".into(),
            expected_parents: vec!["rev0".into()],
            expected_spec_root: spec_root,
            expected_epoch: 1,
            lowering_digest: lowering,
            proposal_digest: ContentDigest([0x66; 32]),
            required_supports: vec!["ok_sup".into()],
            outcome_json: "\"b\"".into(),
            spend_delta: 60,
        })
        .unwrap();

        // Merging branch_a (70) and branch_b (60) exceeds 100 -> rejected as DoubleSpendMerge!
        let merge_fail = s1.commit(&CommitRequest {
            rev_id: "merge_ab".into(),
            expected_parents: vec!["branch_a".into(), "branch_b".into()],
            expected_spec_root: spec_root,
            expected_epoch: 1,
            lowering_digest: lowering,
            proposal_digest: ContentDigest([0x77; 32]),
            required_supports: vec!["ok_sup".into()],
            outcome_json: "\"merge\"".into(),
            spend_delta: 0,
        });
        assert!(matches!(
            merge_fail,
            Err(VerifyError::Violation(ref r)) if r.kind == ViolationKind::DoubleSpendMerge
        ));

        // Branch C spending 25 CAN legally merge with branch_a (70 + 25 = 95 <= 100).
        s1.fork_head_at("rev0").unwrap();
        s1.commit(&CommitRequest {
            rev_id: "branch_c".into(),
            expected_parents: vec!["rev0".into()],
            expected_spec_root: spec_root,
            expected_epoch: 1,
            lowering_digest: lowering,
            proposal_digest: ContentDigest([0x88; 32]),
            required_supports: vec!["ok_sup".into()],
            outcome_json: "\"c\"".into(),
            spend_delta: 25,
        })
        .unwrap();
        let merge_ok = s1.commit(&CommitRequest {
            rev_id: "merge_ac".into(),
            expected_parents: vec!["branch_a".into(), "branch_c".into()],
            expected_spec_root: spec_root,
            expected_epoch: 1,
            lowering_digest: lowering,
            proposal_digest: ContentDigest([0x99; 32]),
            required_supports: vec!["ok_sup".into()],
            outcome_json: "\"ok\"".into(),
            spend_delta: 5,
        });
        assert_eq!(merge_ok.unwrap(), CommitResult::Committed { seq: 4 });
    }

    // Reopen cleanly and check heads.
    let reopened = CommitStore::open(&tmp).unwrap();
    let heads = reopened.active_heads().unwrap();
    assert!(heads.contains("merge_ac"));
    assert!(heads.contains("branch_b"));
    assert!(!heads.contains("branch_a"));

    let _ = std::fs::remove_file(&tmp);
    let _ = std::fs::remove_file(tmp.with_extension("sqlite3-wal"));
    let _ = std::fs::remove_file(tmp.with_extension("sqlite3-shm"));
}
