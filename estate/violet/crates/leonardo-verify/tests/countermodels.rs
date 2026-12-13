use std::collections::BTreeMap;

use leonardo_core::{
    ContentDigest, DiffClass, DirectionOutcome, FrameVersion, LoweringBinding, OverflowSemantics,
    PublicVarMapping, SpecFrame, ViolationKind,
};
use leonardo_verify::ceremony::{
    DifferentialEngine, check_carrier_and_axioms, check_eq_laws, check_required_input_coverage,
};
use leonardo_verify::circuit::{BoolCircuit, GateOp};
use leonardo_verify::problem::{OriginalConstraint, OriginalProblem, lifted_evaluate};
use leonardo_verify::z3_adapter::{SmtSort, SmtSpec, SmtVal, SmtVar, Z3Adapter};
use proptest::prelude::*;

fn base_spec() -> SpecFrame {
    SpecFrame {
        version: FrameVersion::v1(1),
        predecessor_spec_roots: vec![],
        public_sorts: vec!["Int".into()],
        observation_map: BTreeMap::from([("carrier".into(), "Int".into())]),
        source_authority: "frozen".into(),
        source_scope: "ceremony".into(),
        reachable_domain_def: "true".into(),
        preconditions: vec![],
        postconditions: vec![],
        invariants: vec![],
        expected_theorem_types: vec!["forall x : Int, x + 0 = x".into()],
        lowering_policy: "definitional".into(),
        checker_policy: "z3+varisat".into(),
        axiom_policy: vec!["propext".into(), "Quot.sound".into()],
        amendment_authority: vec!["astra".into()],
    }
}

/// Countermodel 1: Lean carrier & theorem type (`1 = 0` in singleton ring vs `Int`).
#[test]
fn countermodel_1_catches_swapped_carrier_and_theorem_type() {
    let spec = base_spec();
    let err = check_carrier_and_axioms(
        &spec,
        "SingletonRing",
        "forall x : SingletonRing, 1 = 0",
        &[],
    )
    .unwrap_err();
    assert_eq!(err.kind, ViolationKind::AuthorityViolation);
    // Distinguishing interpretation in Int: 1 != 0.
    assert_ne!(1i64, 0i64);

    let err_type = check_carrier_and_axioms(&spec, "Int", "1 = 0", &[]).unwrap_err();
    assert_eq!(err_type.kind, ViolationKind::NonReflectedObservable);
}

/// Countermodel 2: Lean assumption closure (`forall b : Bool, b = false` assumed).
#[test]
fn countermodel_2_catches_unapproved_assumption_and_sorry_axiom() {
    let spec = base_spec();
    let err = check_carrier_and_axioms(
        &spec,
        "Int",
        "forall x : Int, x + 0 = x",
        &["propext".into(), "bad_bool_collapse".into()],
    )
    .unwrap_err();
    assert_eq!(err.kind, ViolationKind::AuthorityViolation);

    let err_sorry = check_carrier_and_axioms(
        &spec,
        "Int",
        "forall x : Int, x + 0 = x",
        &["sorryAx".into()],
    )
    .unwrap_err();
    assert_eq!(err_sorry.kind, ViolationKind::AuthorityViolation);
}

/// Countermodel 3: Lean relation strength (3-cycle `{0, 1, 2}`: `y = succ(x)` vs `y != x`).
#[test]
fn countermodel_3_catches_weakened_cycle_relation() {
    // Public bits: x in {0, 1, 2} (2 bits x0,x1), y in {0, 1, 2} (2 bits y0,y1).
    let diff = DifferentialEngine::verify_existential_finite(
        4,
        |u| {
            let x = u8::from(u[0]) + 2 * u8::from(u[1]);
            let y = u8::from(u[2]) + 2 * u8::from(u[3]);
            x < 3 && y < 3
        },
        |u| {
            let x = u8::from(u[0]) + 2 * u8::from(u[1]);
            let y = u8::from(u[2]) + 2 * u8::from(u[3]);
            y == (x + 1) % 3
        },
        |u| {
            let x = u8::from(u[0]) + 2 * u8::from(u[1]);
            let y = u8::from(u[2]) + 2 * u8::from(u[3]);
            y != x
        },
    )
    .unwrap();
    assert_eq!(diff.diff_class, DiffClass::StrictRelaxation);
}

/// Countermodel 4: SMT premise impossibility & relaxed output (`x > 0 => y >= 0` vs `y = x`).
#[test]
fn countermodel_4_z3_catches_vacuous_premise_and_relaxed_output() {
    let z3 = Z3Adapter::default();
    let vars = vec![
        SmtVar { name: "x".into(), sort: SmtSort::Int },
        SmtVar { name: "y".into(), sort: SmtSort::Int },
    ];
    // Vacuous impossible premise x > 0 && x < 0 must fail reachability check.
    assert!(!z3.check_premise_reachable(&vars, "(and (> x 0) (< x 0))").unwrap());

    // Replacing (x > 0 => y = x) with (x > 0 => y >= 0) admits (1, 0) under Q+.
    let spec = SmtSpec {
        public_vars: vars,
        aux_decls: String::new(),
        domain_expr: "(> x 0)".into(),
        old_expr: "(= y x)".into(),
        new_expr: "(>= y 0)".into(),
    };
    let val = |m: &BTreeMap<String, SmtVal>, k: &str| match m[k] {
        SmtVal::Int(n) => n,
        _ => unreachable!(),
    };
    let report = z3
        .verify_diff(
            FrameVersion::v1(1),
            (ContentDigest([1u8; 32]), ContentDigest([2u8; 32])),
            &spec,
            |m| val(m, "x") > 0,
            |m| val(m, "y") == val(m, "x"),
            |m| val(m, "y") >= 0,
        )
        .unwrap();
    assert!(report.non_vacuous);
    assert_eq!(report.diff_class, DiffClass::StrictRelaxation);
    assert!(matches!(report.q_plus, DirectionOutcome::ReplayedSat { .. }));
    assert!(matches!(report.q_minus, DirectionOutcome::CheckedUnsat { .. }));
}

/// Countermodel 5: CNF cardinality ("at least one" accepts `p = true, q = true`; original `exactly_one` rejects).
#[test]
fn countermodel_5_catches_relaxed_cnf_cardinality() {
    let original = OriginalProblem {
        num_vars: 2,
        constraints: vec![OriginalConstraint::ExactlyOne { lits: vec![1, 2] }],
        var_names: BTreeMap::new(),
    };
    let binding = LoweringBinding {
        version: FrameVersion::v1(1),
        spec_root: ContentDigest([1u8; 32]),
        source_root: ContentDigest([2u8; 32]),
        cir_schema_digest: ContentDigest([3u8; 32]),
        cir_instance_digest: ContentDigest([4u8; 32]),
        compiler_revision: "v1".into(),
        compiler_executable_digest: ContentDigest([5u8; 32]),
        public_var_map: [
            ("p", 1u32),
            ("q", 2u32),
        ]
        .into_iter()
        .map(|(name, var_id)| PublicVarMapping {
            name: name.into(),
            var_id,
            positive_polarity: true,
            width_bits: 1,
            overflow: OverflowSemantics::Boolean,
        })
        .collect(),
        auxiliary_namespace: "aux".into(),
        projection_map: BTreeMap::new(),
        query_digest: ContentDigest([6u8; 32]),
        assumptions_digest: ContentDigest([7u8; 32]),
        checker_id: "varisat".into(),
        proof_format: "varisat".into(),
    };
    // Relaxed CNF (p \/ q) emits p=true, q=true -> lifted evaluator rejects it!
    let err = lifted_evaluate(&original, &binding, &[1, 2]).unwrap_err();
    assert_eq!(err.kind, ViolationKind::CounterexampleWitness);
}

/// Countermodel 6: CNF public mapping (`o = i` vs `o = ~i`, catching swapped polarity).
#[test]
fn countermodel_6_boolean_ceremony_catches_polarity_swap() {
    let d = BoolCircuit {
        num_public: 2, // u[0]=i, u[1]=o
        gates: vec![GateOp::Const(true)],
        output_gate: 0,
    };
    let o_circ = BoolCircuit {
        num_public: 2,
        gates: vec![
            GateOp::Input { public_idx: 0 },
            GateOp::Input { public_idx: 1 },
            GateOp::Iff(0, 1), // o = i
        ],
        output_gate: 2,
    };
    let n_circ = BoolCircuit {
        num_public: 2,
        gates: vec![
            GateOp::Input { public_idx: 0 },
            GateOp::Input { public_idx: 1 },
            GateOp::Not(0),
            GateOp::Iff(1, 2), // o = ~i
        ],
        output_gate: 3,
    };
    let rep = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1),
        ContentDigest([1u8; 32]),
        ContentDigest([2u8; 32]),
        &d,
        &o_circ,
        &n_circ,
        None,
    )
    .unwrap();
    assert_eq!(rep.diff_class, DiffClass::Incomparable);
}

/// Countermodel 7: Rust example coverage (`max(x, 0)` passes `{0, 1}` for `abs(x)`, fails on `-1`).
#[test]
fn countermodel_7_catches_incomplete_nonnegative_examples() {
    let signed_domain = [-1i64, 0, 1];
    let max_zero = |x: i64| x.max(0);
    // Passes all nonnegative examples, yet fails full signed domain check at x = -1.
    assert!([0i64, 1].iter().all(|&x| max_zero(x) == x.abs()));
    let mismatch = signed_domain.iter().find(|&&x| max_zero(x) != x.abs());
    assert_eq!(mismatch, Some(&-1));

    // Also verify required-input coverage rejects partial relation missing x = -1.
    let err = check_required_input_coverage(&signed_domain, &[0i64, 1], |&x, &y| {
        x >= 0 && y == x
    })
    .unwrap_err();
    assert_eq!(err.kind, ViolationKind::VacuityFailure);
}

/// Countermodel 8: Rust trait laws (`AlwaysFalseEq` passes unequal pairs, fails reflexivity).
#[test]
fn countermodel_8_catches_trait_law_reflexivity_violation() {
    fn always_false_eq(_a: &i32, _b: &i32) -> bool {
        false
    }
    let err = check_eq_laws(&[1, 2, 3], always_false_eq).unwrap_err();
    assert_eq!(err.kind, ViolationKind::InvariantBreach);
    assert!(check_eq_laws(&[1, 2, 3], |a, b| a == b).is_ok());
}

proptest! {
    #[test]
    fn boolean_differential_matches_exhaustive_truth_table(
        d_mask in 1u8..16, // non-empty domain over 2 public vars (4 inputs)
        o_mask in 0u8..16,
        n_mask in 0u8..16,
    ) {
        let circuit_from_mask = |mask: u8| -> BoolCircuit {
            let mut gates = vec![
                GateOp::Input { public_idx: 0 }, GateOp::Input { public_idx: 1 },
                GateOp::Not(0), GateOp::Not(1), GateOp::Const(false),
            ];
            let mut acc = 4usize;
            for m in 0u8..4 {
                if ((mask >> m) & 1) == 1 {
                    let b0 = if (m & 1) == 1 { 0 } else { 2 };
                    let b1 = if ((m >> 1) & 1) == 1 { 1 } else { 3 };
                    let minterm = gates.len();
                    gates.push(GateOp::And(b0, b1));
                    let next_acc = gates.len();
                    gates.push(GateOp::Or(acc, minterm));
                    acc = next_acc;
                }
            }
            BoolCircuit { num_public: 2, gates, output_gate: acc }
        };
        let (d, o, n) = (circuit_from_mask(d_mask), circuit_from_mask(o_mask), circuit_from_mask(n_mask));
        let rep = DifferentialEngine::verify_boolean_diff(
            FrameVersion::v1(1), ContentDigest([1u8; 32]), ContentDigest([2u8; 32]), &d, &o, &n, None,
        ).unwrap();
        let (o_eff, n_eff) = (o_mask & d_mask, n_mask & d_mask);
        let expected = if o_eff == n_eff { DiffClass::Equivalent }
            else if (n_eff & !o_eff) == 0 { DiffClass::StrictRefinement }
            else if (o_eff & !n_eff) == 0 { DiffClass::StrictRelaxation }
            else { DiffClass::Incomparable };
        prop_assert_eq!(rep.diff_class, expected);
    }
}
