//! Leonardo v0.3-Build SurfaceIR lowering parity, DNF overflow, and SpecFrameDescriptor tests.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use leonardo_core::{DiffClass, FrameVersion};
use leonardo_lexical::cir::{
    CmpOp, DescriptorBoolProjection, SpecFrameDescriptor, domain_smt2, eval_domain, public_smt_vars,
};
use leonardo_lexical::surface_ir::{
    LowerOutcome, SurfaceAtom, SurfaceExpr, SurfaceIrProposal, SurfaceLimits,
    compile_surface_bool_projection, compile_surface_diff_circuits, eval_surface_ir,
    lower_to_core_cir, surface_proposal_to_smt2,
};
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_adapter::{SmtSpec, SmtVal};
use leonardo_verify::z3_pool::Z3Session;

fn make_val(ints: [i64; 4], bools: [bool; 4]) -> BTreeMap<String, SmtVal> {
    BTreeMap::from([
        ("role_level".into(), SmtVal::Int(ints[0])),
        ("risk_score".into(), SmtVal::Int(ints[1])),
        ("load_pct".into(), SmtVal::Int(ints[2])),
        ("quota_used".into(), SmtVal::Int(ints[3])),
        ("mfa".into(), SmtVal::Bool(bools[0])),
        ("verified".into(), SmtVal::Bool(bools[1])),
        ("emergency".into(), SmtVal::Bool(bools[2])),
        ("sandboxed".into(), SmtVal::Bool(bools[3])),
    ])
}

fn sample_valuations() -> Vec<BTreeMap<String, SmtVal>> {
    let mut out = Vec::new();
    for rl in [0, 3, 5] {
        for rs in [0, 40, 50, 70, 100] {
            for b in 0..16u8 {
                out.push(make_val(
                    [rl, rs, (rs + 10).min(100), (100 - rs).min(100)],
                    [(b & 1) != 0, (b & 2) != 0, (b & 4) != 0, (b & 8) != 0],
                ));
            }
        }
    }
    out
}

fn ten_dev_miss_archetypes(digest: &str) -> Vec<(&'static str, SurfaceIrProposal, usize)> {
    use SurfaceExpr as E;
    let a = SurfaceAtom::var_cmp;
    let c = SurfaceAtom::const_cmp;
    let bv = |n, b| E::atom(SurfaceAtom::bool_var(n, b));
    let d = Some(digest.to_string());
    vec![
        ("1_xor_bool", SurfaceIrProposal::ground(None, E::xor(bv("mfa", true), bv("sandboxed", true)), d.clone()), 0),
        ("2_xor_compound", SurfaceIrProposal::ground(Some(bv("verified", true)), E::xor(E::atom(a("role_level", CmpOp::Ge, 3)), bv("emergency", true)), d.clone()), 1),
        ("3_demorgan_nested", SurfaceIrProposal::ground(None, E::not(E::or(vec![bv("emergency", true), E::and(vec![E::atom(a("risk_score", CmpOp::Gt, 70)), E::not(bv("verified", true))])])), d.clone()), 0),
        ("4_reversed_const_cmp", SurfaceIrProposal::ground(Some(E::atom(c(3, CmpOp::Le, "role_level"))), E::and(vec![E::atom(c(50, CmpOp::Gt, "risk_score")), E::atom(c(80, CmpOp::Ge, "load_pct")), E::atom(SurfaceAtom::bool_const_lhs(true, CmpOp::Eq, "mfa"))]), d.clone()), 1),
        ("5_unless_weak", SurfaceIrProposal::ground(Some(bv("verified", true)), E::unless(bv("mfa", true), bv("emergency", true), false), d.clone()), 1),
        ("6_unless_biconditional", SurfaceIrProposal::ground(None, E::unless(E::atom(a("risk_score", CmpOp::Le, 40)), bv("sandboxed", true), true), d.clone()), 0),
        ("7_double_negation", SurfaceIrProposal::ground(Some(E::not(E::not(bv("verified", true)))), E::not(E::not(E::and(vec![E::atom(a("role_level", CmpOp::Ge, 2)), E::not(bv("sandboxed", true))]))), d.clone()), 1),
        ("8_nested_guard_implies", SurfaceIrProposal::ground(Some(E::not(E::or(vec![bv("emergency", true), bv("sandboxed", true)]))), E::implies(E::atom(a("role_level", CmpOp::Ge, 3)), E::and(vec![E::atom(a("risk_score", CmpOp::Le, 40)), bv("mfa", true)])), d.clone()), 2),
        ("9_demorgan_nand_reversed", SurfaceIrProposal::ground(None, E::not(E::and(vec![E::atom(c(60, CmpOp::Lt, "quota_used")), E::atom(c(40, CmpOp::Le, "risk_score"))])), d.clone()), 0),
        ("10_xor_inside_unless", SurfaceIrProposal::ground(Some(E::atom(a("load_pct", CmpOp::Lt, 90))), E::unless(E::xor(bv("mfa", true), bv("verified", true)), bv("emergency", true), false), d), 1),
    ]
}

#[test]
fn surface_ir_lowering_parity_across_ten_archetypes_concrete_and_live_z3() {
    let desc = SpecFrameDescriptor::legacy_access_v1();
    let digest = desc.digest_hex();
    let vals = sample_valuations();
    let mut z3 = Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2()).unwrap();

    for (name, prop, expected_guard_len) in ten_dev_miss_archetypes(&digest) {
        let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&prop, &desc) else {
            panic!("archetype {name} failed to lower");
        };
        let cir = lowered.legacy_cir.as_ref().expect("legacy CIR populated");
        assert_eq!(cir.precondition.len(), expected_guard_len, "{name} guard scope changed");

        for u in &vals {
            let direct = eval_surface_ir(&prop, &desc, u).unwrap();
            let from_desc = lowered.descriptor_proposal.eval_spec(&desc, u).unwrap();
            let from_cir = cir.eval_spec(u);
            assert_eq!(direct, from_desc, "{name}: SurfaceIR vs DescriptorProposal mismatch");
            assert_eq!(direct, from_cir, "{name}: SurfaceIR vs legacy CirProposal mismatch");
        }

        let spec = SmtSpec {
            public_vars: desc.smt_vars(),
            aux_decls: String::new(),
            domain_expr: desc.domain_smt2(),
            old_expr: surface_proposal_to_smt2(&prop, &desc).unwrap(),
            new_expr: cir.spec_smt2(),
        };
        let (rep, _, _) = z3
            .verify_diff_with_models(
                FrameVersion::v1(1),
                (prop.content_digest(), cir.content_digest()),
                &spec,
                eval_domain,
                |u| eval_surface_ir(&prop, &desc, u).unwrap(),
                |u| cir.eval_spec(u),
            )
            .unwrap();
        assert_eq!(rep.diff_class, DiffClass::Equivalent, "{name}: Z3 found lowering mismatch");

        let proj = compile_surface_bool_projection(&prop, &desc, &SurfaceLimits::default()).unwrap();
        let v_rep = DifferentialEngine::verify_boolean_diff(
            FrameVersion::v1(1), prop.content_digest(), prop.content_digest(),
            &proj.d_circuit, &proj.spec_circuit, &proj.spec_circuit, None,
        ).unwrap();
        assert_eq!(v_rep.diff_class, DiffClass::Equivalent);
    }
}

#[test]
fn dnf_overflow_16_clauses_returns_explicit_outcome_and_bool_circuit_still_verifies() {
    use SurfaceExpr as E;
    let desc = SpecFrameDescriptor::legacy_access_v1();
    let d = Some(desc.digest_hex());
    let clause = |lhs, rhs| E::or(vec![lhs, rhs]);
    let overflow_rule = E::and(vec![
        clause(E::atom(SurfaceAtom::bool_var("mfa", true)), E::atom(SurfaceAtom::bool_var("verified", true))),
        clause(E::atom(SurfaceAtom::bool_var("emergency", true)), E::atom(SurfaceAtom::bool_var("sandboxed", true))),
        clause(E::atom(SurfaceAtom::var_cmp("role_level", CmpOp::Ge, 3)), E::atom(SurfaceAtom::var_cmp("risk_score", CmpOp::Le, 30))),
        clause(E::atom(SurfaceAtom::var_cmp("load_pct", CmpOp::Lt, 50)), E::atom(SurfaceAtom::var_cmp("quota_used", CmpOp::Lt, 50))),
    ]);
    let prop = SurfaceIrProposal::ground(None, overflow_rule.clone(), d.clone());
    assert_eq!(
        lower_to_core_cir(&prop, &desc),
        LowerOutcome::OutOfContractDnfOverflow { estimated_clauses: 16, max_clauses: 8 }
    );

    let equiv = SurfaceIrProposal::ground(None, E::not(E::not(overflow_rule)), d.clone());
    let diff = SurfaceIrProposal::ground(None, E::atom(SurfaceAtom::bool_var("mfa", true)), d);
    let c_eq = compile_surface_diff_circuits(&prop, &equiv, &desc, &SurfaceLimits::default()).unwrap();
    let r_eq = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1), prop.content_digest(), equiv.content_digest(),
        &c_eq.d_circuit, &c_eq.lhs_circuit, &c_eq.rhs_circuit, None,
    ).unwrap();
    assert_eq!(r_eq.diff_class, DiffClass::Equivalent);

    let c_diff = compile_surface_diff_circuits(&prop, &diff, &desc, &SurfaceLimits::default()).unwrap();
    let r_diff = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1), prop.content_digest(), diff.content_digest(),
        &c_diff.d_circuit, &c_diff.lhs_circuit, &c_diff.rhs_circuit, None,
    ).unwrap();
    assert_ne!(r_diff.diff_class, DiffClass::Equivalent);
}

#[test]
fn descriptor_legacy_parity_and_bijective_alpha_rename_invariance() {
    let legacy = SpecFrameDescriptor::legacy_access_v1();
    let lhs_vars: Vec<_> = legacy.smt_vars().into_iter().map(|v| (v.name, v.sort)).collect();
    let rhs_vars: Vec<_> = public_smt_vars().into_iter().map(|v| (v.name, v.sort)).collect();
    assert_eq!(lhs_vars, rhs_vars);
    assert_eq!(legacy.domain_smt2(), domain_smt2());
    for u in sample_valuations().iter().take(16) {
        assert_eq!(legacy.eval_domain(u), eval_domain(u));
    }

    let map = BTreeMap::from([
        ("role_level".into(), "triage_level".into()),
        ("risk_score".into(), "core_temp_idx".into()),
        ("load_pct".into(), "o2_demand_pct".into()),
        ("quota_used".into(), "dose_budget_pct".into()),
        ("mfa".into(), "dual_signoff".into()),
        ("verified".into(), "sensor_calibrated".into()),
        ("emergency".into(), "code_blue".into()),
        ("sandboxed".into(), "ward_isolated".into()),
    ]);
    let ren = legacy.rename_bijectively("clinical_thermal_v1", &map).unwrap();
    let td = &ren.target_descriptor;
    assert_ne!(legacy.digest(), td.digest());

    let orig = SurfaceIrProposal::ground(
        Some(SurfaceExpr::atom(SurfaceAtom::bool_var("verified", true))),
        SurfaceExpr::xor(
            SurfaceExpr::atom(SurfaceAtom::var_cmp("risk_score", CmpOp::Le, 40)),
            SurfaceExpr::atom(SurfaceAtom::bool_var("emergency", true)),
        ),
        Some(legacy.digest_hex()),
    );
    let renamed = orig.rename_bijectively(&ren).unwrap();
    let LowerOutcome::Lowered(l_orig) = lower_to_core_cir(&orig, &legacy) else { panic!() };
    let LowerOutcome::Lowered(l_ren) = lower_to_core_cir(&renamed, td) else { panic!() };
    assert!(l_orig.legacy_cir.is_some());
    assert!(l_ren.legacy_cir.is_none());

    for u in sample_valuations().iter().take(32) {
        let u_ren = ren.rename_valuation(u).unwrap();
        assert_eq!(eval_surface_ir(&orig, &legacy, u).unwrap(), eval_surface_ir(&renamed, td, &u_ren).unwrap());
        assert_eq!(
            l_orig.descriptor_proposal.eval_spec(&legacy, u).unwrap(),
            l_ren.descriptor_proposal.eval_spec(td, &u_ren).unwrap()
        );
    }

    // Live Z3 check on the alpha-renamed clinical/thermal descriptor!
    let mut z3_ren = Z3Session::verify_default(td.smt_vars(), td.domain_smt2()).unwrap();
    let ren_spec = SmtSpec {
        public_vars: td.smt_vars(),
        aux_decls: String::new(),
        domain_expr: td.domain_smt2(),
        old_expr: surface_proposal_to_smt2(&renamed, td).unwrap(),
        new_expr: l_ren.descriptor_proposal.spec_smt2(td).unwrap(),
    };
    let (z3_rep, _, _) = z3_ren
        .verify_diff_with_models(
            FrameVersion::v1(1),
            (renamed.content_digest(), renamed.content_digest()),
            &ren_spec,
            |u| td.eval_domain(u),
            |u| eval_surface_ir(&renamed, td, u).unwrap(),
            |u| l_ren.descriptor_proposal.eval_spec(td, u).unwrap(),
        )
        .unwrap();
    assert_eq!(z3_rep.diff_class, DiffClass::Equivalent);

    let proj = DescriptorBoolProjection::compile(td, &l_ren.descriptor_proposal, &l_ren.descriptor_proposal).unwrap();
    let v_rep = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1), renamed.content_digest(), renamed.content_digest(),
        &proj.d_circuit, &proj.o_circuit, &proj.n_circuit, None,
    ).unwrap();
    assert_eq!(v_rep.diff_class, DiffClass::Equivalent);
}
