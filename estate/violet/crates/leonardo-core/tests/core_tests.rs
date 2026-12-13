use std::collections::BTreeMap;

use leonardo_core::{
    AuthorityFields, CanonicalStateGraph, CognitiveCore, ContentDigest, CoreEvent, CoreState,
    DiffClass, EdgeRole, FixedAuthority, FixedFence, FrameVersion, NodeId, NodeRole, ProposalFrame,
    QueryOutcome, SpecFrame, StateEdge, StateVertex, VerificationOutcome, ViolationKind,
    classify_diff_outcomes, validate_commit_fence, validate_proposal_authority,
};

#[test]
fn diff_classifies_all_256_pairs_of_4_observables() {
    let (mut eq, mut refn, mut relx, mut inc) = (0usize, 0usize, 0usize, 0usize);
    for old_mask in 0u8..16 {
        for new_mask in 0u8..16 {
            let qp = if (new_mask & !old_mask) != 0 {
                QueryOutcome::ReplayedSat
            } else {
                QueryOutcome::CheckedUnsat
            };
            let qm = if (old_mask & !new_mask) != 0 {
                QueryOutcome::ReplayedSat
            } else {
                QueryOutcome::CheckedUnsat
            };
            match classify_diff_outcomes(qp, qm) {
                DiffClass::Equivalent => {
                    assert_eq!(old_mask, new_mask);
                    eq += 1;
                }
                DiffClass::StrictRefinement => {
                    assert!((new_mask & !old_mask) == 0 && old_mask != new_mask);
                    refn += 1;
                }
                DiffClass::StrictRelaxation => {
                    assert!((old_mask & !new_mask) == 0 && old_mask != new_mask);
                    relx += 1;
                }
                DiffClass::Incomparable => {
                    assert!((new_mask & !old_mask) != 0 && (old_mask & !new_mask) != 0);
                    inc += 1;
                }
                DiffClass::Partial { .. } => unreachable!(),
            }
        }
    }
    assert_eq!((eq, refn, relx, inc), (16, 65, 65, 110));
}

#[test]
fn canonical_dag_normalization_collapses_commutative_and_isomorphic_subgraphs() {
    let mut g1 = CanonicalStateGraph::default();
    g1.vertices.insert(NodeId("a".into()), StateVertex { role: NodeRole::Variable, label: "x".into(), payload: "1".into() });
    g1.vertices.insert(NodeId("b".into()), StateVertex { role: NodeRole::Variable, label: "y".into(), payload: "2".into() });
    g1.vertices.insert(NodeId("c".into()), StateVertex { role: NodeRole::Variable, label: "y".into(), payload: "2".into() });
    g1.vertices.insert(NodeId("and1".into()), StateVertex { role: NodeRole::AndGroup, label: "conj".into(), payload: "".into() });
    g1.edges.insert(StateEdge { from: NodeId("a".into()), to: NodeId("and1".into()), role: EdgeRole::DependsOn, order_index: 0 });
    g1.edges.insert(StateEdge { from: NodeId("b".into()), to: NodeId("and1".into()), role: EdgeRole::DependsOn, order_index: 1 });

    let mut g2 = CanonicalStateGraph::default();
    g2.vertices.insert(NodeId("z2".into()), StateVertex { role: NodeRole::Variable, label: "y".into(), payload: "2".into() });
    g2.vertices.insert(NodeId("z1".into()), StateVertex { role: NodeRole::Variable, label: "x".into(), payload: "1".into() });
    g2.vertices.insert(NodeId("root".into()), StateVertex { role: NodeRole::AndGroup, label: "conj".into(), payload: "".into() });
    g2.edges.insert(StateEdge { from: NodeId("z2".into()), to: NodeId("root".into()), role: EdgeRole::DependsOn, order_index: 0 });
    g2.edges.insert(StateEdge { from: NodeId("z1".into()), to: NodeId("root".into()), role: EdgeRole::DependsOn, order_index: 1 });

    let n1 = g1.normalize().unwrap();
    let n2 = g2.normalize().unwrap();
    assert_eq!(n1, n2);
    assert_eq!(n1.digest(), n2.digest());
    assert_eq!(n1.vertices.len(), 3);
}

#[test]
fn core_proposal_preserves_authority_and_rejects_fences() {
    let spec = SpecFrame {
        version: FrameVersion::v1(1),
        predecessor_spec_roots: vec![],
        public_sorts: vec!["bool".into()],
        observation_map: BTreeMap::from([("out".into(), "bool".into())]),
        source_authority: "trusted".into(),
        source_scope: "x34".into(),
        reachable_domain_def: "true".into(),
        preconditions: vec![],
        postconditions: vec![],
        invariants: vec![],
        expected_theorem_types: vec![],
        lowering_policy: "tseitin".into(),
        checker_policy: "varisat".into(),
        axiom_policy: vec!["propext".into()],
        amendment_authority: vec!["astra".into()],
    };
    let auth = AuthorityFields {
        spec_root: spec.digest(),
        authorizing_keys: spec.amendment_authority.clone(),
        lowering_registry_digest: ContentDigest([1u8; 32]),
        gate_policy_digest: ContentDigest([2u8; 32]),
    };
    let state = CoreState {
        version: FrameVersion::v1(1),
        authority: auth.clone(),
        head_digest: ContentDigest::ZERO,
        graph: CanonicalStateGraph::default(),
        budget_cap: 100,
        spent_budget: 10,
    };
    let prop = ProposalFrame {
        version: FrameVersion::v1(1),
        problem_digest: ContentDigest([3u8; 32]),
        source_digest: ContentDigest([4u8; 32]),
        expected_frame_heads: vec![ContentDigest::ZERO],
        expected_spec_root: auth.spec_root,
        action_bytes: b"select 0".to_vec(),
        declared_input_ids: vec!["in0".into()],
        declared_evidence_ids: vec![],
        proposed_observable: "sat".into(),
        certificate_bytes: None,
    };
    let out = CognitiveCore::step(
        &state,
        &CoreEvent::Propose {
            proposal: Box::new(prop),
            outcome: VerificationOutcome::CertifiedSat {
                witness_digest: ContentDigest([5u8; 32]),
                lifted_summary: "ok".into(),
            },
            spend_delta: 20,
        },
    )
    .unwrap();
    assert_eq!(out.next_state.authority, auth);
    assert!(out.preserved_authority);
    assert_eq!(out.next_state.spent_budget, 30);

    let fixed = FixedAuthority {
        spec_root: auth.spec_root.0,
        keys_digest: [9u8; 32],
        lowering_registry_digest: [1u8; 32],
        gate_policy_digest: [2u8; 32],
    };
    let mut tampered = fixed;
    tampered.spec_root[0] ^= 1;
    assert_eq!(validate_proposal_authority(fixed, fixed.spec_root, tampered), Err(ViolationKind::AuthorityViolation));
    let fence = FixedFence {
        expected_schema: 1,
        expected_encoding: 1,
        expected_epoch: 1,
        expected_spec_root: fixed.spec_root,
        expected_parent_head: [0u8; 32],
        actual_schema: 1,
        actual_encoding: 1,
        actual_epoch: 1,
        actual_spec_root: fixed.spec_root,
        actual_parent_head: [0u8; 32],
    };
    assert_eq!(validate_commit_fence(fence, 70, 60, 100), Err(ViolationKind::DoubleSpendMerge));
}
