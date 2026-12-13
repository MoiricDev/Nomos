//! Leonardo v0.3-Build bitemporal `AsOfEvidencePacket`, `FrameCollisionPolicy`,
//! and shadow `F-185` live-Z3 tests.
#![forbid(unsafe_code)]

use leonardo_lexical::cir::{
    CirAtom, CirProposal, CmpOp, DomainVarSpec, SpecFrameDescriptor, VarName, domain_smt2,
    public_smt_vars,
};
use leonardo_lexical::x44_bridge::{
    AdapterError, AsOfEvidencePacket, FrameAmendment, FrameCollisionDecision, FrameCollisionPolicy,
    ShadowDisagreementKind, ShadowF185Input, evaluate_shadow_f185_batch,
};
use leonardo_verify::bitemporal::engine::TwoClockStore;
use leonardo_verify::bitemporal::kv_journal::BitemporalKvJournal;
use leonardo_verify::bitemporal::types::{
    AuthorityPolicy, DEFAULT_ENCODER_HASH, EpistemicStatus, EventKind, MAX_VISIBLE_READ_BYTES,
    MemoryEvent,
};
use leonardo_verify::z3_adapter::SmtVal;
use leonardo_verify::z3_pool::Z3Session;

#[test]
fn bitemporal_packet_withdrawal_and_frame_collision_epoch_gating() {
    let frame_e = SpecFrameDescriptor {
        frame_id: "gate_frame".into(),
        epoch: 1,
        authority_tag: "auth.v1".into(),
        variables: vec![
            DomainVarSpec::bounded_int("risk_score", 0, 100),
            DomainVarSpec::bool_var("mfa"),
        ],
    };
    let policy = AuthorityPolicy::with_trusted(["ops_root"]);
    let evs = vec![
        MemoryEvent {
            event_id: "e1".into(), tx_time: 10,
            kind: EventKind::AssertFact {
                assertion_id: "a_premise".into(), relation: "mfa".into(), subject: "svc1".into(),
                value: "true".into(), valid_from: 1, valid_to: None,
                status: EpistemicStatus::Observed, authority_key: "ops_root".into(),
                evidence_ref: "ref1".into(), encoder_hash: DEFAULT_ENCODER_HASH.into(),
            },
        },
        MemoryEvent {
            event_id: "e1_sup".into(), tx_time: 10,
            kind: EventKind::AddSupportGroup {
                version_id: "g0".into(), group_id: "grp_mfa".into(), target_id: "a_premise".into(),
                rationale: "authorized mfa sensor foundation".into(), premises: vec![],
                valid_from: 1, valid_to: None, status: EpistemicStatus::Observed, authority_key: "ops_root".into(),
            },
        },
        MemoryEvent {
            event_id: "e2".into(), tx_time: 10,
            kind: EventKind::AssertFact {
                assertion_id: "a_risk".into(), relation: "risk_score".into(), subject: "svc1".into(),
                value: "35".into(), valid_from: 1, valid_to: None,
                status: EpistemicStatus::Observed, authority_key: "ops_root".into(),
                evidence_ref: "ref2".into(), encoder_hash: DEFAULT_ENCODER_HASH.into(),
            },
        },
        MemoryEvent {
            event_id: "e3".into(), tx_time: 10,
            kind: EventKind::AddSupportGroup {
                version_id: "g1".into(), group_id: "grp_risk".into(), target_id: "a_risk".into(),
                rationale: "derived from mfa telemetry".into(), premises: vec!["a_premise".into()],
                valid_from: 1, valid_to: None, status: EpistemicStatus::Observed, authority_key: "ops_root".into(),
            },
        },
        MemoryEvent {
            event_id: "e4".into(), tx_time: 20,
            kind: EventKind::WithdrawNode {
                version_id: "w1".into(), node_id: "a_premise".into(), reason: "revoked".into(),
                valid_from: 1, valid_to: None, authority_key: "ops_root".into(),
            },
        },
    ];
    let store = TwoClockStore::recompute_from_log(&evs, &policy).unwrap();
    let journal = BitemporalKvJournal::recompute_from_log(&evs, &policy).unwrap();

    // At t=10 (before withdrawal): grounded & <= 4,096 B.
    let pkt_t10 = AsOfEvidencePacket::from_two_clock_store(&frame_e, &store, "svc1", 10, 10, None).unwrap();
    assert!(pkt_t10.packet_bytes <= MAX_VISIBLE_READ_BYTES);
    assert!(pkt_t10.to_valuation(&frame_e).is_ok());
    let pkt_kv_t10 = AsOfEvidencePacket::from_kv_journal(&frame_e, &journal, "svc1", 10, 10, None).unwrap();
    assert_eq!(pkt_kv_t10.values, pkt_t10.values);

    // At t=20 (after premise withdrawal): TwoClockStore drops derived risk_score support -> fails closed.
    let pkt_t20 = AsOfEvidencePacket::from_two_clock_store(&frame_e, &store, "svc1", 20, 20, None).unwrap();
    assert!(pkt_t20.missing_vars.contains(&"risk_score".to_string()));
    assert!(matches!(pkt_t20.to_valuation(&frame_e), Err(AdapterError::MissingVariables(_))));

    // Historical as-of query (as_of_t=10) still preserves historical snapshot.
    let pkt_hist = AsOfEvidencePacket::from_two_clock_store(&frame_e, &store, "svc1", 10, 10, None).unwrap();
    assert_eq!(pkt_hist.values.get("risk_score"), Some(&SmtVal::Int(35)));

    // FrameCollisionPolicy: epoch e -> AbstainUnmodeled; epoch e+1 needs BOTH authorized amendment AND observation.
    let coll = FrameCollisionPolicy::new("override_tier", ["spec_council"]);
    assert!(matches!(
        coll.evaluate(&frame_e, &pkt_t10, None),
        FrameCollisionDecision::AbstainUnmodeled { ref var, epoch: 1, .. } if var == "override_tier"
    ));

    let added = DomainVarSpec::bounded_int("override_tier", 0, 3);
    let frame_e1 = frame_e.amend_with_var(added.clone(), "spec_council").unwrap();
    let unauth_am = FrameAmendment::build(&frame_e, &frame_e1, added.clone(), "rogue_actor");
    let auth_am = FrameAmendment::build(&frame_e, &frame_e1, added, "spec_council");

    let pkt_e1_missing = AsOfEvidencePacket::from_two_clock_store(&frame_e1, &store, "svc1", 10, 10, None).unwrap();
    assert!(matches!(
        coll.evaluate(&frame_e1, &pkt_e1_missing, Some(&unauth_am)),
        FrameCollisionDecision::AbstainUnauthorizedAmendment { .. }
    ));
    assert!(matches!(
        coll.evaluate(&frame_e1, &pkt_e1_missing, Some(&auth_am)),
        FrameCollisionDecision::AbstainMissingObservation { ref var, epoch: 2, .. } if var == "override_tier"
    ));

    let mut evs2 = evs[..4].to_vec();
    evs2.push(MemoryEvent {
        event_id: "e5".into(), tx_time: 12,
        kind: EventKind::AssertFact {
            assertion_id: "a_tier".into(), relation: "override_tier".into(), subject: "svc1".into(),
            value: "2".into(), valid_from: 1, valid_to: None,
            status: EpistemicStatus::Observed, authority_key: "ops_root".into(),
            evidence_ref: "ref_tier".into(), encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    });
    evs2.push(MemoryEvent {
        event_id: "e5_sup".into(), tx_time: 12,
        kind: EventKind::AddSupportGroup {
            version_id: "g_tier".into(), group_id: "grp_tier".into(), target_id: "a_tier".into(),
            rationale: "authorized tier observation foundation".into(), premises: vec![],
            valid_from: 1, valid_to: None, status: EpistemicStatus::Observed, authority_key: "ops_root".into(),
        },
    });
    let store2 = TwoClockStore::recompute_from_log(&evs2, &policy).unwrap();
    let pkt_e1_obs = AsOfEvidencePacket::from_two_clock_store(&frame_e1, &store2, "svc1", 12, 12, None).unwrap();
    assert_eq!(
        coll.evaluate(&frame_e1, &pkt_e1_obs, Some(&auth_am)),
        FrameCollisionDecision::Grounded {
            epoch: 2,
            frame_digest: frame_e1.digest_hex(),
            distinguishing_var: "override_tier".into(),
            value: SmtVal::Int(2),
        }
    );
}

#[test]
fn packet_budget_cap_rejects_oversized_visible_packet() {
    let vars = (0..180).map(|i| DomainVarSpec::bool_var(format!("flag_observable_{i:03}"))).collect();
    let big_frame = SpecFrameDescriptor {
        frame_id: "oversized".into(),
        epoch: 1,
        authority_tag: "auth.v1".into(),
        variables: vars,
    };
    let journal = BitemporalKvJournal::new();
    let err = AsOfEvidencePacket::from_kv_journal(&big_frame, &journal, "svc1", 1, 1, None).unwrap_err();
    assert!(matches!(err, AdapterError::PacketBudgetExceeded { limit: MAX_VISIBLE_READ_BYTES, .. }));
}

#[test]
fn shadow_f185_matched_coverage_accounting_and_strict_shadow_isolation() {
    let p_good = CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, 40)]]);
    let p_equiv = CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, 41)]]);
    let p_wrong = CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, 60)]]);
    let p_ambig = CirProposal::abstain_ambiguous();

    let inputs = vec![
        ShadowF185Input {
            root_id: "r1".into(), primary: p_good.clone(), shadow: p_equiv.clone(),
            primary_admitted: true, primary_correct: Some(true), root_is_groundable: true,
            missing_observable: false, resolvable_from_authorized_source: true,
        },
        ShadowF185Input {
            root_id: "r2".into(), primary: p_wrong.clone(), shadow: p_good.clone(),
            primary_admitted: true, primary_correct: Some(false), root_is_groundable: true,
            missing_observable: false, resolvable_from_authorized_source: true,
        },
        ShadowF185Input {
            root_id: "r3".into(), primary: p_good.clone(), shadow: p_wrong.clone(),
            primary_admitted: true, primary_correct: Some(true), root_is_groundable: true,
            missing_observable: false, resolvable_from_authorized_source: false,
        },
        ShadowF185Input {
            root_id: "r4".into(), primary: p_good.clone(), shadow: p_ambig,
            primary_admitted: true, primary_correct: Some(false), root_is_groundable: false,
            missing_observable: false, resolvable_from_authorized_source: false,
        },
        ShadowF185Input {
            root_id: "r5".into(), primary: p_good, shadow: p_equiv,
            primary_admitted: false, primary_correct: None, root_is_groundable: true,
            missing_observable: true, resolvable_from_authorized_source: false,
        },
    ];

    let mut z3 = Z3Session::verify_default(public_smt_vars(), domain_smt2()).unwrap();
    let (records, sum) = evaluate_shadow_f185_batch(&inputs, &mut z3);
    assert_eq!(records.len(), 5);
    assert!(records[0].primary_admitted && !records[0].shadow_would_abstain);
    assert_eq!(records[1].disagreement_kind, ShadowDisagreementKind::DisagreeCompilerWitness);
    assert!(records[1].replayable_witness.is_some());
    assert!(records[1].primary_admitted, "strict shadow mode must never mutate primary admission");
    assert_eq!(records[3].disagreement_kind, ShadowDisagreementKind::SourceAmbiguity);
    assert_eq!(records[4].disagreement_kind, ShadowDisagreementKind::MissingObservable);

    assert_eq!(sum.primary_admitted_count, 4);
    assert_eq!(sum.primary_wrong_admissions, 2);
    assert_eq!(sum.disagreements_total, 2);
    assert_eq!(sum.replayable_witness_count, 2);
    assert_eq!(sum.resolvable_from_authorized_source_count, 1);
    assert_eq!(sum.wrong_admissions_prevented, 2);
    assert_eq!(sum.groundable_answers_lost, 1);
    assert_eq!(sum.shadow_abstentions, 3);
    assert_eq!(sum.shadow_gate_admitted_count, 1);
    assert_eq!(sum.shadow_gate_wrong_admissions, 0);
    assert!((sum.primary_selective_error - 0.5).abs() < 1e-12);
    assert!((sum.shadow_gate_selective_error - 0.0).abs() < 1e-12);
    assert!((sum.matched_coverage_error_reduction - 0.5).abs() < 1e-12);
}
