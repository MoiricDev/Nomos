//! Spec-Mutation Ceremony: differential Boolean (Q+, Q-) verifier, non-vacuity, and contract checks.

use std::collections::BTreeSet;
use std::time::Instant;

use leonardo_core::{
    ContentDigest, DiffClass, DirectionOutcome, FrameVersion, SpecDiffReport, SpecFrame,
    ViolationKind, ViolationReport, canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher},
    classify_diff_outcomes,
};

use crate::circuit::{BoolCircuit, compile_differential_tseitin};
use crate::sat_checker::{SatOutcome, solve_and_check_cnf};
use crate::{VerifyError, VerifyResult};

/// Result of exhaustive finite existential differential evaluation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExistentialDiffResult {
    pub q_plus_witnesses: Vec<Vec<bool>>,
    pub q_minus_witnesses: Vec<Vec<bool>>,
    pub diff_class: DiffClass,
}

/// Differential Spec-Mutation verifier over definitional Boolean specifications `(D, O, N)`.
pub struct DifferentialEngine;

impl DifferentialEngine {
    /// Run `D` inhabitation check plus independent `Q+` and `Q-` proof-checked queries,
    /// replaying any SAT witnesses on the original Rust evaluators for `D`, `O`, and `N`.
    pub fn verify_boolean_diff(
        version: FrameVersion,
        old_spec_root: ContentDigest,
        new_spec_root: ContentDigest,
        d: &BoolCircuit,
        o: &BoolCircuit,
        n: &BoolCircuit,
        deadline: Option<Instant>,
    ) -> VerifyResult<SpecDiffReport> {
        let bundle = compile_differential_tseitin(d, o, n).map_err(VerifyError::InvalidInput)?;

        // Check non-vacuity: reachable domain D(u) must be inhabited.
        let mut d_clauses = bundle.clauses.clone();
        d_clauses.push(vec![bundle.d_out]);
        let non_vacuous = matches!(
            solve_and_check_cnf(bundle.total_vars, &d_clauses, &[], deadline)?,
            SatOutcome::Sat { .. }
        );

        let mut q_plus_clauses = bundle.clauses.clone();
        q_plus_clauses.extend([vec![bundle.d_out], vec![bundle.n_out], vec![-bundle.o_out]]);
        let q_plus = run_query_and_replay(&q_plus_clauses, bundle.total_vars, d, o, n, true, deadline)?;

        let mut q_minus_clauses = bundle.clauses.clone();
        q_minus_clauses.extend([vec![bundle.d_out], vec![bundle.o_out], vec![-bundle.n_out]]);
        let q_minus =
            run_query_and_replay(&q_minus_clauses, bundle.total_vars, d, o, n, false, deadline)?;

        let diff_class =
            classify_diff_outcomes(q_plus.as_query_outcome(), q_minus.as_query_outcome());
        let domain_digest = hash_clauses(&d_clauses);
        let qp_digest = hash_clauses(&q_plus_clauses);
        let qm_digest = hash_clauses(&q_minus_clauses);

        let decision = if !non_vacuous {
            "reject_vacuous_domain"
        } else {
            match diff_class {
                DiffClass::Equivalent => "equivalent_transfer_eligible",
                DiffClass::StrictRefinement => "refinement_recheck_prior_admissions",
                DiffClass::StrictRelaxation => "relaxation_review_required",
                DiffClass::Incomparable => "incomparable_manual_adjudication",
                DiffClass::Partial { .. } => "incomplete_unknown_hold",
            }
        };

        Ok(SpecDiffReport {
            version,
            old_spec_root,
            new_spec_root,
            domain_digest,
            q_plus_query_digest: qp_digest,
            q_minus_query_digest: qm_digest,
            q_plus,
            q_minus,
            diff_class,
            non_vacuous,
            required_inputs_inhabited: non_vacuous,
            compatibility_impact: format!("{diff_class:?}"),
            reviewer_decision: decision.into(),
        })
    }

    /// For arbitrary existential relational specs `C(u, z)` over small public domains, check
    /// `Q+` and `Q-` via exhaustive projection `∃z. C(u, z)` so negating one private witness
    /// cannot falsely pass.
    pub fn verify_existential_finite<FO, FN, FD>(
        num_public: usize,
        domain: FD,
        old_exists: FO,
        new_exists: FN,
    ) -> Result<ExistentialDiffResult, VerifyError>
    where
        FD: Fn(&[bool]) -> bool,
        FO: Fn(&[bool]) -> bool,
        FN: Fn(&[bool]) -> bool,
    {
        if num_public > 16 {
            return Err(VerifyError::InvalidInput(
                "finite enumeration bounded to <= 16 public bits".into(),
            ));
        }
        let mut q_plus_witnesses = Vec::new();
        let mut q_minus_witnesses = Vec::new();
        for mask in 0usize..(1usize << num_public) {
            let u: Vec<bool> = (0..num_public).map(|i| ((mask >> i) & 1) == 1).collect();
            if !domain(&u) {
                continue;
            }
            let in_old = old_exists(&u);
            let in_new = new_exists(&u);
            if in_new && !in_old {
                q_plus_witnesses.push(u);
            } else if in_old && !in_new {
                q_minus_witnesses.push(u);
            }
        }
        let qp = if q_plus_witnesses.is_empty() {
            leonardo_core::QueryOutcome::CheckedUnsat
        } else {
            leonardo_core::QueryOutcome::ReplayedSat
        };
        let qm = if q_minus_witnesses.is_empty() {
            leonardo_core::QueryOutcome::CheckedUnsat
        } else {
            leonardo_core::QueryOutcome::ReplayedSat
        };
        Ok(ExistentialDiffResult {
            q_plus_witnesses,
            q_minus_witnesses,
            diff_class: classify_diff_outcomes(qp, qm),
        })
    }
}

fn run_query_and_replay(
    clauses: &[Vec<i32>],
    total_vars: usize,
    d: &BoolCircuit,
    o: &BoolCircuit,
    n: &BoolCircuit,
    expect_new_only: bool,
    deadline: Option<Instant>,
) -> VerifyResult<DirectionOutcome> {
    match solve_and_check_cnf(total_vars, clauses, &[], deadline)? {
        SatOutcome::Unsat { proof_digest, .. } => {
            Ok(DirectionOutcome::CheckedUnsat { proof_digest })
        }
        SatOutcome::Sat { model_lits, .. } => {
            let mut u = vec![false; d.num_public];
            for lit in &model_lits {
                let var = lit.unsigned_abs() as usize;
                if var >= 1 && var <= d.num_public {
                    u[var - 1] = *lit > 0;
                }
            }
            let dv = d.eval(&u).map_err(VerifyError::InvalidInput)?;
            let ov = o.eval(&u).map_err(VerifyError::InvalidInput)?;
            let nv = n.eval(&u).map_err(VerifyError::InvalidInput)?;
            let valid = if expect_new_only {
                dv && nv && !ov
            } else {
                dv && ov && !nv
            };
            if !valid {
                return Err(VerifyError::Violation(ViolationReport {
                    kind: ViolationKind::CounterexampleWitness,
                    message: "SAT differential witness failed original circuit replay".into(),
                    offending_node: None,
                    witness_payload: serde_json::to_vec(&u).ok(),
                }));
            }
            let witness = serde_json::to_vec(&u).map_err(|e| VerifyError::InvalidInput(e.to_string()))?;
            Ok(DirectionOutcome::ReplayedSat { witness })
        }
        SatOutcome::Unknown { reason } => Ok(DirectionOutcome::Unknown {
            reason: format!("{reason:?}"),
        }),
    }
}

/// Check required-input coverage: `∀ x ∈ required_inputs, ∃ y ∈ candidate_outputs: rel(x, y)`.
pub fn check_required_input_coverage<X: Clone, Y: Clone, F: Fn(&X, &Y) -> bool>(
    required_inputs: &[X],
    candidate_outputs: &[Y],
    spec_rel: F,
) -> Result<(), ViolationReport> {
    for (idx, x) in required_inputs.iter().enumerate() {
        let covered = candidate_outputs.iter().any(|y| spec_rel(x, y));
        if !covered {
            return Err(ViolationReport {
                kind: ViolationKind::VacuityFailure,
                message: format!("required input stratum index {idx} has no admissible output"),
                offending_node: None,
                witness_payload: None,
            });
        }
    }
    Ok(())
}

/// Verify equality trait laws (reflexivity, symmetry, transitivity) across a finite domain,
/// catching `AlwaysFalseEq`-style implementations that pass unequal-pair tests.
pub fn check_eq_laws<T: std::fmt::Debug>(
    domain: &[T],
    eq_fn: fn(&T, &T) -> bool,
) -> Result<(), ViolationReport> {
    let mk_err = |msg: String| ViolationReport {
        kind: ViolationKind::InvariantBreach,
        message: msg,
        offending_node: None,
        witness_payload: None,
    };
    for (i, a) in domain.iter().enumerate() {
        if !eq_fn(a, a) {
            return Err(mk_err(format!("reflexivity violated for element {i}: {a:?}")));
        }
        for (j, b) in domain.iter().enumerate() {
            let ab = eq_fn(a, b);
            if ab != eq_fn(b, a) {
                return Err(mk_err(format!("symmetry violated for ({i}, {j})")));
            }
            if ab && domain.iter().any(|c| eq_fn(b, c) && !eq_fn(a, c)) {
                return Err(mk_err(format!("transitivity violated at ({i}, {j})")));
            }
        }
    }
    Ok(())
}

/// Validate frozen Lean-style carrier/type pins and transitive axiom policy.
pub fn check_carrier_and_axioms(
    expected: &SpecFrame,
    reported_carrier: &str,
    reported_theorem_type: &str,
    transitive_axioms: &[String],
) -> Result<(), ViolationReport> {
    let expected_carrier = expected.observation_map.get("carrier").map(String::as_str).unwrap_or("");
    if reported_carrier != expected_carrier {
        return Err(ViolationReport {
            kind: ViolationKind::AuthorityViolation,
            message: format!("carrier mismatch: expected '{expected_carrier}', got '{reported_carrier}'"),
            offending_node: None,
            witness_payload: None,
        });
    }
    if !expected.expected_theorem_types.iter().any(|t| t == reported_theorem_type) {
        return Err(ViolationReport {
            kind: ViolationKind::NonReflectedObservable,
            message: format!("unexpected theorem type '{reported_theorem_type}'"),
            offending_node: None,
            witness_payload: None,
        });
    }
    let allowed: BTreeSet<&str> = expected.axiom_policy.iter().map(String::as_str).collect();
    for ax in transitive_axioms {
        if ax == "sorryAx" || !allowed.contains(ax.as_str()) {
            return Err(ViolationReport {
                kind: ViolationKind::AuthorityViolation,
                message: format!("disallowed transitive axiom '{ax}'"),
                offending_node: None,
                witness_payload: None,
            });
        }
    }
    Ok(())
}

fn hash_clauses(clauses: &[Vec<i32>]) -> ContentDigest {
    let mut h = CanonicalHasher::new("leonardo.cnf_query", CANONICAL_ENCODING_VERSION);
    h.update_u64(clauses.len() as u64);
    for c in clauses {
        h.update_u64(c.len() as u64);
        for &l in c {
            h.update_i64(i64::from(l));
        }
    }
    h.finish()
}
