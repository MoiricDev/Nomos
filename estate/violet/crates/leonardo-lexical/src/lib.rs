//! Study X-35: Source-to-CIR Grounding, LLGuidance 1.9.1 Tokenizer-to-Mask Parity,
//! `B0-lexical` Deterministic Baseline, and Separating-Witness + `SpecFrame` Non-Vacuity Admission.
#![forbid(unsafe_code)]

pub mod admission;
pub mod b0_lexical;
pub mod benchmark;
pub mod cir;
pub mod eval;
pub mod flywheel;
pub mod grammar_parity;
pub mod surface_ir;
pub mod x41;
pub mod x44_bridge;
pub mod x44_screen;
pub mod x44_study;
pub mod x45_study;
pub mod x46_barb;

#[cfg(test)]
mod flywheel_tests;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use leonardo_verify::z3_adapter::Z3Adapter;

    use crate::admission::{AdmissionMode, AdmissionStatus, admit_draft};
    use crate::b0_lexical::{FrozenDraft, run_b0_case};
    use crate::benchmark::{Split, Stratum, generate_split};
    use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};
    use crate::eval::{
        check_semantic_equivalence, exact_one_sided_sign_test, paired_compare,
        score_frozen_admissions,
    };

    #[test]
    fn splits_are_disjoint_and_balanced() {
        let dev = generate_split(Split::Dev);
        let confirm = generate_split(Split::Confirm);
        assert_eq!(dev.len(), 64);
        assert_eq!(confirm.len(), 64);

        let dev_prose: BTreeSet<&str> = dev.iter().map(|c| c.source_prose.as_str()).collect();
        let conf_prose: BTreeSet<&str> = confirm.iter().map(|c| c.source_prose.as_str()).collect();
        assert_eq!(dev_prose.len(), 64);
        assert_eq!(conf_prose.len(), 64);
        // Zero overlap between dev and confirm source prose!
        assert!(dev_prose.is_disjoint(&conf_prose));

        for split_vec in [&dev, &confirm] {
            let mut counts = std::collections::BTreeMap::new();
            for c in split_vec {
                *counts.entry(c.stratum).or_insert(0usize) += 1;
            }
            assert_eq!(counts[&Stratum::BoundaryStrictInclusive], 16);
            assert_eq!(counts[&Stratum::ConditionalPrecondition], 16);
            assert_eq!(counts[&Stratum::EquivalentRewrite], 12);
            assert_eq!(counts[&Stratum::ContradictionNegative], 10);
            assert_eq!(counts[&Stratum::AmbiguousUnderspecified], 10);
        }
    }

    #[test]
    fn witness_admits_all_gold_groundable_and_rejects_naive_traps() {
        let z3 = Z3Adapter::default();
        for split in [Split::Dev, Split::Confirm] {
            let clusters = generate_split(split);
            for c in &clusters {
                if c.stratum.is_groundable() {
                    let draft = FrozenDraft {
                        cluster_id: c.cluster_id.clone(),
                        model_id: "gold-oracle".into(),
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
                        "Witness falsely rejected gold cluster {} ({:?}): {}",
                        c.cluster_id, c.stratum, adm.detail
                    );
                }
            }
        }
    }

    #[test]
    fn direct_fails_but_witness_catches_contradiction_and_ambiguity() {
        let z3 = Z3Adapter::default();
        let dev = generate_split(Split::Dev);

        // 1) Impossible-premise contradiction trap (Stratum 4, first cluster):
        let contra = dev
            .iter()
            .find(|c| c.stratum == Stratum::ContradictionNegative)
            .unwrap();
        let literal_contra_proposal = CirProposal::ground(
            vec![
                CirAtom::new(VarName::LoadPct, CmpOp::Gt, 84),
                CirAtom::new(VarName::LoadPct, CmpOp::Le, 55),
            ],
            vec![vec![CirAtom::bool_is(VarName::Mfa, true)]],
        );
        let contra_draft = FrozenDraft {
            cluster_id: contra.cluster_id.clone(),
            model_id: "naive-literal".into(),
            decoding_mode: "constrained".into(),
            raw_output: serde_json::to_string(&literal_contra_proposal).unwrap(),
            latency_ms: 5.0,
            prompt_tokens: None,
            completion_tokens: None,
            error: None,
            ticks: None,
        };
        let d_adm = admit_draft(&contra.to_public(), &contra_draft, AdmissionMode::Direct, &z3);
        let w_adm = admit_draft(&contra.to_public(), &contra_draft, AdmissionMode::Witness, &z3);
        assert!(d_adm.admitted, "Direct should naively admit vacuous implication");
        assert!(!w_adm.admitted, "Witness must reject impossible premise");
        assert_eq!(w_adm.status, AdmissionStatus::RejectedNonVacuity);

        // 2) Scope-ambiguity trap (Stratum 5a, first cluster):
        let ambig_scope = dev
            .iter()
            .find(|c| c.stratum == Stratum::AmbiguousUnderspecified && c.ambiguity_pair.is_some())
            .unwrap();
        let (p1, _) = ambig_scope.ambiguity_pair.as_ref().unwrap();
        let scope_draft = FrozenDraft {
            cluster_id: ambig_scope.cluster_id.clone(),
            model_id: "naive-disambig".into(),
            decoding_mode: "constrained".into(),
            raw_output: serde_json::to_string(p1).unwrap(),
            latency_ms: 5.0,
            prompt_tokens: None,
            completion_tokens: None,
            error: None,
            ticks: None,
        };
        let d_scope = admit_draft(&ambig_scope.to_public(), &scope_draft, AdmissionMode::Direct, &z3);
        let w_scope = admit_draft(&ambig_scope.to_public(), &scope_draft, AdmissionMode::Witness, &z3);
        assert!(d_scope.admitted);
        assert!(!w_scope.admitted);
        assert_eq!(w_scope.status, AdmissionStatus::UnknownAmbiguityWitness);
        assert!(w_scope.separating_witness.is_some());

        // 3) Vague threshold hallucination trap (Stratum 5b):
        let ambig_vague = dev
            .iter()
            .find(|c| c.stratum == Stratum::AmbiguousUnderspecified && c.ambiguity_pair.is_none())
            .unwrap();
        let hallucinated = CirProposal::ground(
            vec![],
            vec![vec![
                CirAtom::new(VarName::RiskScore, CmpOp::Le, 50),
                CirAtom::new(VarName::RoleLevel, CmpOp::Ge, 3),
            ]],
        );
        let vague_draft = FrozenDraft {
            cluster_id: ambig_vague.cluster_id.clone(),
            model_id: "hallucinator".into(),
            decoding_mode: "constrained".into(),
            raw_output: serde_json::to_string(&hallucinated).unwrap(),
            latency_ms: 5.0,
            prompt_tokens: None,
            completion_tokens: None,
            error: None,
            ticks: None,
        };
        let d_vague = admit_draft(&ambig_vague.to_public(), &vague_draft, AdmissionMode::Direct, &z3);
        let w_vague = admit_draft(&ambig_vague.to_public(), &vague_draft, AdmissionMode::Witness, &z3);
        assert!(d_vague.admitted);
        assert!(!w_vague.admitted);
        assert_eq!(w_vague.status, AdmissionStatus::UnknownAmbiguityWitness);
    }

    #[test]
    fn semantic_equivalence_accepts_algebraic_and_contrapositive_rewrites() {
        let z3 = Z3Adapter::default();
        // `verified => risk_score <= 40`  vs  `!verified || risk_score < 41`
        let gold = CirProposal::ground(
            vec![CirAtom::bool_is(VarName::Verified, true)],
            vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, 40)]],
        );
        let equiv = CirProposal::ground(
            vec![],
            vec![
                vec![CirAtom::bool_is(VarName::Verified, false)],
                vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, 41)],
            ],
        );
        let wrong_boundary = CirProposal::ground(
            vec![CirAtom::bool_is(VarName::Verified, true)],
            vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, 40)]],
        );
        let (ok1, _) = check_semantic_equivalence(&gold, &equiv, &z3);
        let (ok2, _) = check_semantic_equivalence(&gold, &wrong_boundary, &z3);
        assert!(ok1, "integer boundary + contrapositive rewrite must be Equivalent");
        assert!(!ok2, "< 40 vs <= 40 must NOT be Equivalent");
    }

    #[test]
    fn b0_and_sign_test_smoke() {
        let z3 = Z3Adapter::default();
        let dev = generate_split(Split::Dev);
        let drafts: Vec<_> = dev.iter().map(|c| run_b0_case(&c.to_public())).collect();
        let adms: Vec<_> = dev
            .iter()
            .zip(drafts.iter())
            .map(|(c, d)| admit_draft(&c.to_public(), d, AdmissionMode::Witness, &z3))
            .collect();
        let eval = score_frozen_admissions(&dev, &adms, 10_000, &z3);
        assert_eq!(eval.total_clusters, 64);
        assert_eq!(eval.neg_control_failures, 0);

        // Exact sign test check: 3 wins, 0 losses -> p = 1/8 = 0.125 (Astra's Section 6 example!)
        assert!((exact_one_sided_sign_test(3, 3) - 0.125).abs() < 1e-12);
        let cmp = paired_compare("a", "b", "test", &[1.0, 1.0, 1.0, 0.0], &[0.0, 0.0, 0.0, 0.0]);
        assert_eq!(cmp.wins, 3);
        assert!((cmp.exact_one_sided_sign_test_p - 0.125).abs() < 1e-12);
    }
}
