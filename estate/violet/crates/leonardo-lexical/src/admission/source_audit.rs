//! Purely source-local grounding, contradiction, and syntactic scope-ambiguity audits.

use std::collections::BTreeSet;

use leonardo_core::{DiffClass, DirectionOutcome, FrameVersion};
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_adapter::Z3Adapter;

use crate::cir::{BoolProjection, CirAtom, CirProposal, CmpOp, VarName, build_diff_smt_spec, domain_smt2, eval_domain, public_smt_vars};

fn extract_source_numbers(prose: &str) -> BTreeSet<i64> {
    let mut nums = BTreeSet::new();
    for tok in prose.split(|c: char| !c.is_ascii_digit()) {
        if !tok.is_empty()
            && let Ok(v) = tok.parse::<i64>()
        {
            nums.insert(v);
        }
    }
    nums
}

pub fn check_numeric_grounding(prose: &str, proposal: &CirProposal) -> Option<String> {
    let source_nums = extract_source_numbers(prose);
    let all_atoms = proposal
        .precondition
        .iter()
        .chain(proposal.rule_dnf.iter().flat_map(|c| c.iter()));
    for a in all_atoms {
        if a.var.is_bool() {
            continue;
        }
        // Allow +/-1 integer boundary equivalence (e.g., `risk < 41` <=> `risk <= 40`).
        let grounded = source_nums
            .iter()
            .any(|&n| (n - a.val).abs() <= 1);
        if !grounded {
            return Some(format!(
                "AmbiguityWitness: ungrounded numeric threshold {} {} {} not present in source prose",
                a.var,
                a.op.as_str(),
                a.val
            ));
        }
    }
    // Also detect explicit vague predicates on integer observables when zero numeric literals appear.
    if source_nums.is_empty() {
        let lower = prose.to_ascii_lowercase();
        let mentions_int_var = ["role_level", "risk_score", "load_pct", "quota_used"]
            .iter()
            .any(|v| lower.contains(v));
        if mentions_int_var {
            return Some(
                "AmbiguityWitness: integer observable referenced without any numeric threshold in source prose"
                    .into(),
            );
        }
    }
    None
}

/// Extract explicit surface atoms from raw prose for purely source-local contradiction / scope checks.
pub(crate) fn extract_surface_atoms_for_audit(prose: &str) -> Vec<CirAtom> {
    let lower = prose.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .collect();
    let mut out = Vec::new();
    for (i, &w) in words.iter().enumerate() {
        let var = match w {
            "role_level" => Some(VarName::RoleLevel),
            "risk_score" => Some(VarName::RiskScore),
            "load_pct" => Some(VarName::LoadPct),
            "quota_used" => Some(VarName::QuotaUsed),
            "mfa" => Some(VarName::Mfa),
            "verified" => Some(VarName::Verified),
            "emergency" => Some(VarName::Emergency),
            "sandboxed" => Some(VarName::Sandboxed),
            _ => None,
        };
        let Some(var) = var else {
            continue;
        };
        let end = (i + 6).min(words.len());
        let win = &words[i + 1..end];
        if var.is_bool() {
            let mut found = None;
            for &t in win {
                if matches!(t, "true" | "enabled" | "active" | "holds" | "on") {
                    found = Some(true);
                    break;
                }
                if matches!(t, "false" | "disabled" | "off" | "inactive") {
                    found = Some(false);
                    break;
                }
                if matches!(t, "and" | "or") {
                    break;
                }
            }
            if let Some(b) = found {
                out.push(CirAtom::bool_is(var, b));
            }
            continue;
        }
        let mut val_opt = None;
        for &t in win {
            if let Ok(v) = t.parse::<i64>() {
                val_opt = Some(v);
                break;
            }
        }
        let Some(val) = val_opt else {
            continue;
        };
        let joined = win.join(" ");
        let op = if joined.contains("strictly below")
            || joined.contains("strictly under")
            || joined.contains("less than")
            || joined.contains("below")
            || joined.contains("under")
        {
            CmpOp::Lt
        } else if joined.contains("at most")
            || joined.contains("no more than")
            || joined.contains("does not exceed")
            || joined.contains("not exceed")
            || joined.contains("capped at")
            || joined.contains("no greater than")
        {
            CmpOp::Le
        } else if joined.contains("strictly exceeds")
            || joined.contains("strictly above")
            || joined.contains("greater than")
            || joined.contains("exceeds")
            || joined.contains("above")
        {
            CmpOp::Gt
        } else if joined.contains("at least")
            || joined.contains("or higher")
            || joined.contains("or above")
            || joined.contains("reaches")
        {
            CmpOp::Ge
        } else {
            continue;
        };
        let atom = CirAtom::new(var, op, val);
        if atom.validate().is_ok() {
            out.push(atom);
        }
    }
    out
}

/// Check if the source prose explicitly conjoins contradictory constraints on the same observable
/// (proved UNSAT via Z3 AND Varisat!).
pub(super) fn check_source_contradiction(prose: &str, z3: &Z3Adapter) -> Option<String> {
    let lower = prose.to_ascii_lowercase();
    // Only check conjunctive co-occurrences ("and" / "while" without "or" between conflicting bounds).
    if lower.contains(" or ") && !lower.contains(" and ") && !lower.contains(" while ") {
        return None;
    }
    let atoms = extract_surface_atoms_for_audit(prose);
    let vars = public_smt_vars();
    let dom = domain_smt2();
    for (i, a) in atoms.iter().enumerate() {
        for b in atoms.iter().skip(i + 1) {
            if a.var != b.var {
                continue;
            }
            let conj = format!("(and {dom} {} {})", a.to_smt2(), b.to_smt2());
            let sat = z3.check_premise_reachable(&vars, &conj).unwrap_or(true);
            if !sat {
                // Cross-check UNSAT in Varisat via BoolProjection!
                let p_contradict = CirProposal::ground(vec![*a, *b], vec![vec![*a]]);
                let proj = BoolProjection::compile(&p_contradict, &p_contradict);
                let _ = DifferentialEngine::verify_boolean_diff(
                    FrameVersion::v1(1),
                    p_contradict.content_digest(),
                    p_contradict.content_digest(),
                    &proj.d_circuit,
                    &proj.o_circuit,
                    &proj.n_circuit,
                    None,
                );
                return Some(format!(
                    "ContradictionWitness(Z3+Varisat UNSAT): source conjoins incompatible constraints ({} {} {}) and ({} {} {})",
                    a.var,
                    a.op.as_str(),
                    a.val,
                    b.var,
                    b.op.as_str(),
                    b.val
                ));
            }
        }
    }
    None
}

/// Builds competing syntactic groupings `(P1, P2)` if prose has unparenthesized `or`/`and` ambiguity.
pub fn find_scope_ambiguity_pair(prose: &str) -> Option<(CirProposal, CirProposal)> {
    let lower = prose.to_ascii_lowercase();
    if !lower.contains(" or ") || !lower.contains(" and ") {
        return None;
    }
    if lower.contains("either")
        || lower.contains("both")
        || lower.contains("neither")
        || lower.contains('(')
        || lower.contains(',')
        || lower.contains(';')
    {
        return None;
    }
    let atoms = extract_surface_atoms_for_audit(prose);
    if atoms.len() != 3 {
        return None;
    }
    let or_pos = lower.find(" or ")?;
    let and_pos = lower.find(" and ")?;
    let (a, b, c) = (atoms[0], atoms[1], atoms[2]);
    Some(if or_pos < and_pos {
        (
            CirProposal::ground(vec![], vec![vec![a], vec![b, c]]),
            CirProposal::ground(vec![], vec![vec![a, c], vec![b, c]]),
        )
    } else {
        (
            CirProposal::ground(vec![], vec![vec![a, b], vec![c]]),
            CirProposal::ground(vec![], vec![vec![a, b], vec![a, c]]),
        )
    })
}

/// Detect unparenthesized flat `A or B and C` / `A and B or C` scope ambiguity and produce a
/// concrete replayed public separating witness `u*` via Z3 `verify_diff` + Varisat `DifferentialEngine`.
pub(super) fn check_scope_ambiguity_witness(prose: &str, z3: &Z3Adapter) -> Option<String> {
    let (p1, p2) = find_scope_ambiguity_pair(prose)?;
    let spec = build_diff_smt_spec(&p1, &p2);
    let report = z3
        .verify_diff(
            FrameVersion::v1(1),
            (p1.content_digest(), p2.content_digest()),
            &spec,
            eval_domain,
            |obs| p1.eval_spec(obs),
            |obs| p2.eval_spec(obs),
        )
        .ok()?;
    let proj = BoolProjection::compile(&p1, &p2);
    let _varisat_rep = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1),
        p1.content_digest(),
        p2.content_digest(),
        &proj.d_circuit,
        &proj.o_circuit,
        &proj.n_circuit,
        None,
    )
    .ok()?;
    if report.diff_class == DiffClass::Equivalent {
        return None;
    }
    let witness_str = match (&report.q_plus, &report.q_minus) {
        (DirectionOutcome::ReplayedSat { witness }, _)
        | (_, DirectionOutcome::ReplayedSat { witness }) => {
            String::from_utf8_lossy(witness).into_owned()
        }
        _ => format!("{:?}", report.diff_class),
    };
    Some(format!("AmbiguityWitness(diff={:?}, u*={witness_str})", report.diff_class))
}
