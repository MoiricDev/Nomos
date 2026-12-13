#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use leonardo_core::{ContentDigest, DiffClass, FrameVersion};
use leonardo_verify::z3_adapter::{SmtSort, SmtSpec, SmtVal, SmtVar, Z3Adapter};
use leonardo_verify::z3_pool::Z3Session;

fn eval_d(obs: &BTreeMap<String, SmtVal>) -> bool {
    matches!(
        (obs.get("x"), obs.get("b")),
        (Some(SmtVal::Int(x)), Some(SmtVal::Bool(_))) if (0..=5).contains(x)
    )
}

#[test]
fn z3_session_matches_adapter_across_all_diff_classes_and_reachability() {
    let vars = vec![
        SmtVar { name: "x".into(), sort: SmtSort::Int },
        SmtVar { name: "b".into(), sort: SmtSort::Bool },
    ];
    let dom = "(and (>= x 0) (<= x 5))";
    let adapter = Z3Adapter::default();
    let mut sess = Z3Session::verify_default(vars.clone(), dom).expect("spawn z3 session");

    assert!(sess.check_reachable("(= x 0)").unwrap());
    assert!(!sess.check_reachable("(and (> x 4) (< x 2))").unwrap());
    assert_eq!(sess.check_reachable("(= x 0)").unwrap(), adapter.check_premise_reachable(&vars, &format!("(and {dom} (= x 0))")).unwrap());

    type EvalFn = fn(&BTreeMap<String, SmtVal>) -> bool;
    let cases: &[(&str, &str, EvalFn, EvalFn, DiffClass)] = &[
        (
            "(or (= x 0) (= x 1))",
            "(<= x 1)",
            |m| matches!(m.get("x"), Some(SmtVal::Int(0 | 1))),
            |m| matches!(m.get("x"), Some(SmtVal::Int(v)) if *v <= 1),
            DiffClass::Equivalent,
        ),
        (
            "(<= x 2)",
            "(and (<= x 2) b)",
            |m| matches!(m.get("x"), Some(SmtVal::Int(v)) if *v <= 2),
            |m| matches!((m.get("x"), m.get("b")), (Some(SmtVal::Int(v)), Some(SmtVal::Bool(true))) if *v <= 2),
            DiffClass::StrictRefinement,
        ),
        (
            "(and (<= x 2) b)",
            "(<= x 2)",
            |m| matches!((m.get("x"), m.get("b")), (Some(SmtVal::Int(v)), Some(SmtVal::Bool(true))) if *v <= 2),
            |m| matches!(m.get("x"), Some(SmtVal::Int(v)) if *v <= 2),
            DiffClass::StrictRelaxation,
        ),
        (
            "(not (= x 2))",
            "(not (= x 3))",
            |m| matches!(m.get("x"), Some(SmtVal::Int(v)) if *v != 2),
            |m| matches!(m.get("x"), Some(SmtVal::Int(v)) if *v != 3),
            DiffClass::Incomparable,
        ),
    ];

    for &(old_s, new_s, eo, en, expected) in cases {
        let spec = SmtSpec {
            public_vars: vars.clone(),
            aux_decls: String::new(),
            domain_expr: dom.into(),
            old_expr: old_s.into(),
            new_expr: new_s.into(),
        };
        let pair = (ContentDigest([1u8; 32]), ContentDigest([2u8; 32]));
        let rep_a = adapter.verify_diff(FrameVersion::v1(1), pair, &spec, eval_d, eo, en).unwrap();
        let (rep_s, mp, mm) = sess.verify_diff_with_models(FrameVersion::v1(1), pair, &spec, eval_d, eo, en).unwrap();
        assert_eq!(rep_a.diff_class, expected);
        assert_eq!(rep_s.diff_class, expected);
        assert_eq!(rep_s.diff_class == DiffClass::Incomparable, mp.is_some() && mm.is_some());
    }
}
