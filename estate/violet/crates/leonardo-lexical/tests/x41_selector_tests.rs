#![forbid(unsafe_code)]

use leonardo_lexical::admission::{AdmissionMode, admit_draft_session};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::{BenchmarkCluster, PublicPromptCase, Split, Stratum};
use leonardo_lexical::cir::{
    CirAtom, CirProposal, CmpOp, VarName, domain_smt2, eval_domain, public_smt_vars,
};
use leonardo_lexical::x41::{
    SelectorKind, X41JudgeReply, X41MenuCaseRecord, X41RawDraft, X41SingleCaseRecord,
    clopper_pearson_upper_95, freeze_dialogic_plan, lexical_coverage_score, quotient_menu_case,
    render_cir_english, score_frozen_dialogic, score_selection_against_cluster,
    select_from_quotient, single_record_to_selection,
};
use leonardo_verify::z3_pool::Z3Session;

fn make_draft(cid: &str, prop: Option<&CirProposal>, raw_override: Option<&str>, lat: f64, err: Option<&str>) -> FrozenDraft {
    FrozenDraft {
        cluster_id: cid.into(),
        model_id: "test-model".into(),
        decoding_mode: "constrained".into(),
        raw_output: raw_override
            .map(str::to_string)
            .unwrap_or_else(|| serde_json::to_string(prop.unwrap()).unwrap()),
        latency_ms: lat,
        prompt_tokens: Some(40),
        completion_tokens: Some(25),
        error: err.map(str::to_string),
        ticks: None,
    }
}

#[test]
fn quotient_merges_equivalent_and_separates_nonequivalent_with_witness() {
    let mut z3 = Z3Session::verify_default(public_smt_vars(), domain_smt2()).unwrap();
    let gold = CirProposal::ground(
        vec![],
        vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Le, 1), CirAtom::bool_is(VarName::Mfa, true)]],
    );
    let eq_disj = CirProposal::ground(
        vec![],
        vec![
            vec![CirAtom::new(VarName::RoleLevel, CmpOp::Eq, 0), CirAtom::bool_is(VarName::Mfa, true)],
            vec![CirAtom::new(VarName::RoleLevel, CmpOp::Eq, 1), CirAtom::bool_is(VarName::Mfa, true)],
        ],
    );
    let wrong_le2 = CirProposal::ground(
        vec![],
        vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Le, 2), CirAtom::bool_is(VarName::Mfa, true)]],
    );
    let case = PublicPromptCase {
        cluster_id: "x41_test_q1".into(),
        split: Split::X41Dev,
        domain_context: "Access control".into(),
        source_prose: "Allow access when role_level <= 1 and MFA is enabled.".into(),
        spec_frame_digest: "d".into(),
    };
    let drafts: Vec<X41RawDraft> = [(0.0, &wrong_le2), (0.7, &gold), (0.9, &eq_disj)]
        .into_iter()
        .enumerate()
        .map(|(i, (t, p))| {
            let d = make_draft(&case.cluster_id, Some(p), None, 200.0, None);
            let adm = admit_draft_session(&case, &d, AdmissionMode::Witness, &mut z3);
            X41RawDraft {
                draft_index: i,
                temperature: t,
                seed: 42 + i as u64,
                draft: d,
                admission: adm,
            }
        })
        .collect();

    let q = quotient_menu_case(&case, &drafts, 2_500, &mut z3);
    assert_eq!(q.q_ground, 2);
    assert_eq!(q.classes[0].vote_count, 1);
    assert_eq!(q.classes[1].vote_count, 2);
    assert_eq!(q.witnesses.len(), 1);
    let u = &q.witnesses[0].assignment;
    assert!(eval_domain(u));
    assert_ne!(wrong_le2.eval_spec(u), gold.eval_spec(u));
    assert!(!render_cir_english(&gold).is_empty());
    assert!(lexical_coverage_score(&case, &gold) > lexical_coverage_score(&case, &wrong_le2));

    let rec = X41MenuCaseRecord {
        cluster_id: case.cluster_id.clone(),
        drafts,
        quotient: q,
        judge: Some(X41JudgeReply {
            called: true,
            system_prompt: String::new(),
            user_prompt: String::new(),
            candidate_order: vec![0, 1],
            raw_output: r#"{"choice":"CANDIDATE_1"}"#.into(),
            parsed_choice: Some("CANDIDATE_1".into()),
            latency_ms: 40.0,
            prompt_tokens: Some(80),
            completion_tokens: Some(6),
            error: None,
        }),
        menu_wall_ms: 450.0,
    };

    let v_sel = select_from_quotient(&case, &rec, SelectorKind::Vote, 2_500);
    let l_sel = select_from_quotient(&case, &rec, SelectorKind::LexCoverage, 2_500);
    let j_sel = select_from_quotient(&case, &rec, SelectorKind::WitnessJudge, 2_500);
    assert_eq!(v_sel.selected_class_id, Some(1));
    assert_eq!(l_sel.selected_class_id, Some(1));
    assert_eq!(j_sel.selected_class_id, Some(1));

    let cluster = BenchmarkCluster {
        cluster_id: case.cluster_id.clone(),
        split: Split::X41Dev,
        stratum: Stratum::EquivalentRewrite,
        domain_context: case.domain_context.clone(),
        source_prose: case.source_prose.clone(),
        spec_frame_digest: case.spec_frame_digest.clone(),
        gold,
        ambiguity_pair: None,
    };
    let plan = freeze_dialogic_plan(&case, &rec, 2_500);
    assert!(plan.asks_query);
    let (dw_sel, dr_sel, tr) = score_frozen_dialogic(&cluster, &rec, &plan);
    assert_eq!(tr.witness_eliminated, 1);
    let dw_sc = score_selection_against_cluster(&cluster, &dw_sel, 2_500, &mut z3);
    let _dr_sc = score_selection_against_cluster(&cluster, &dr_sel, 2_500, &mut z3);
    assert!(dw_sc.verified_success);
}

#[test]
fn timeout_and_malformed_json_never_count_as_control_passes() {
    let mut z3 = Z3Session::verify_default(public_smt_vars(), domain_smt2()).unwrap();
    let case = PublicPromptCase {
        cluster_id: "x41_ctrl_1".into(),
        split: Split::X41Dev,
        domain_context: "Access".into(),
        source_prose: "Allow iff mfa and not mfa.".into(),
        spec_frame_digest: "d".into(),
    };
    let cluster = BenchmarkCluster {
        cluster_id: case.cluster_id.clone(),
        split: Split::X41Dev,
        stratum: Stratum::ContradictionNegative,
        domain_context: case.domain_context.clone(),
        source_prose: case.source_prose.clone(),
        spec_frame_digest: case.spec_frame_digest.clone(),
        gold: CirProposal::abstain_contradiction(),
        ambiguity_pair: None,
    };

    // Over-deadline abstention must FAIL control.
    let d_slow = make_draft(&case.cluster_id, Some(&CirProposal::abstain_contradiction()), None, 2_501.0, None);
    let adm_slow = admit_draft_session(&case, &d_slow, AdmissionMode::Witness, &mut z3);
    let sel_slow = single_record_to_selection(
        &X41SingleCaseRecord { cluster_id: case.cluster_id.clone(), draft: d_slow, admission: adm_slow },
        "k1_greedy",
        2_500,
    );
    let sc_slow = score_selection_against_cluster(&cluster, &sel_slow, 2_500, &mut z3);
    assert!(!sc_slow.verified_success && sc_slow.timed_out_or_over_deadline);

    // Malformed JSON must FAIL control.
    let d_bad = make_draft(&case.cluster_id, None, Some("{bad json"), 100.0, None);
    let adm_bad = admit_draft_session(&case, &d_bad, AdmissionMode::Witness, &mut z3);
    let sel_bad = single_record_to_selection(
        &X41SingleCaseRecord { cluster_id: case.cluster_id.clone(), draft: d_bad, admission: adm_bad },
        "free_greedy",
        2_500,
    );
    let sc_bad = score_selection_against_cluster(&cluster, &sel_bad, 2_500, &mut z3);
    assert!(!sc_bad.verified_success && !sc_bad.syntax_valid);
}

#[test]
fn partial_timeout_and_mixed_abstain_guards_work_correctly() {
    let mut z3 = Z3Session::verify_default(public_smt_vars(), domain_smt2()).unwrap();
    let case = PublicPromptCase {
        cluster_id: "x41_ctrl_mix".into(),
        split: Split::X41Dev,
        domain_context: "Access".into(),
        source_prose: "Allow iff mfa and not mfa.".into(),
        spec_frame_digest: "d".into(),
    };
    let d0 = make_draft(&case.cluster_id, None, Some(""), 2_600.0, Some("timeout"));
    let d1 = make_draft(&case.cluster_id, Some(&CirProposal::ground(vec![], vec![])), None, 100.0, None);
    let d2 = make_draft(&case.cluster_id, Some(&CirProposal::ground(vec![], vec![])), None, 100.0, None);
    let drafts: Vec<X41RawDraft> = [d0, d1, d2]
        .into_iter()
        .enumerate()
        .map(|(i, d)| {
            let adm = admit_draft_session(&case, &d, AdmissionMode::Witness, &mut z3);
            X41RawDraft { draft_index: i, temperature: 0.0, seed: 42, draft: d, admission: adm }
        })
        .collect();
    let q = quotient_menu_case(&case, &drafts, 2_500, &mut z3);
    let rec = X41MenuCaseRecord {
        cluster_id: case.cluster_id.clone(),
        drafts,
        quotient: q,
        judge: None,
        menu_wall_ms: 500.0,
    };
    let sel = select_from_quotient(&case, &rec, SelectorKind::Vote, 2_500);
    assert!(sel.timed_out && !sel.syntax_valid);

    // Mixed abstain (1 contra + 1 ambig = 2 total) over 1 Ground must preserve abstention in LexCoverage.
    let g_prop = CirProposal::ground(vec![], vec![vec![CirAtom::bool_is(VarName::Mfa, true)]]);
    let case_amb = PublicPromptCase {
        cluster_id: "x41_ctrl_mix2".into(),
        split: Split::X41Dev,
        domain_context: "Access".into(),
        source_prose: "Allow when mfa is enabled.".into(),
        spec_frame_digest: "d".into(),
    };
    let md0 = make_draft(&case_amb.cluster_id, Some(&CirProposal::abstain_contradiction()), None, 100.0, None);
    let md1 = make_draft(&case_amb.cluster_id, Some(&CirProposal::abstain_ambiguous()), None, 100.0, None);
    let md2 = make_draft(&case_amb.cluster_id, Some(&g_prop), None, 100.0, None);
    let mdrafts: Vec<X41RawDraft> = [md0, md1, md2]
        .into_iter()
        .enumerate()
        .map(|(i, d)| {
            let adm = admit_draft_session(&case_amb, &d, AdmissionMode::Witness, &mut z3);
            X41RawDraft { draft_index: i, temperature: 0.0, seed: 42, draft: d, admission: adm }
        })
        .collect();
    let mq = quotient_menu_case(&case_amb, &mdrafts, 2_500, &mut z3);
    let mrec = X41MenuCaseRecord {
        cluster_id: case_amb.cluster_id.clone(),
        drafts: mdrafts,
        quotient: mq,
        judge: None,
        menu_wall_ms: 300.0,
    };
    let lsel = select_from_quotient(&case_amb, &mrec, SelectorKind::LexCoverage, 2_500);
    assert!(!lsel.admitted && lsel.syntax_valid);
}

#[test]
fn clopper_pearson_upper_95_matches_19_root_early_stop_bound() {
    let ub0 = clopper_pearson_upper_95(0, 19);
    assert!((ub0 - 0.145855).abs() < 1e-4, "ub0={ub0}");
    let ub1 = clopper_pearson_upper_95(1, 19);
    assert!(ub1 > ub0 && ub1 < 0.25, "ub1={ub1}");
}
