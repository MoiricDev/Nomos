//! Varisat 0.2.2 + varisat-checker 0.2.2 proof-checked SAT/UNSAT solver.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use leonardo_core::{
    ContentDigest, LoweringBinding, UnknownReason, VerificationOutcome,
    canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher},
};
use varisat::checker::{
    CheckedProofStep, Checker, CheckerData, ProofProcessor, ProofTranscriptProcessor,
    ProofTranscriptStep,
};
use varisat::{ExtendFormula, Lit, ProofFormat, Solver, Var};

use crate::problem::{OriginalProblem, lifted_evaluate};
use crate::{VerifyError, VerifyResult};

/// Proof outcome returned by `solve_and_check_cnf`.
#[derive(Clone, Debug)]
pub enum SatOutcome {
    Sat {
        model_lits: Vec<i32>,
        witness_digest: ContentDigest,
    },
    Unsat {
        proof_bytes: Vec<u8>,
        proof_digest: ContentDigest,
        checked_unsat_events: usize,
    },
    Unknown {
        reason: UnknownReason,
    },
}

struct DeadlineProcessor {
    deadline: Option<Instant>,
    steps: u64,
}

impl ProofProcessor for DeadlineProcessor {
    fn process_step(
        &mut self,
        _step: &CheckedProofStep,
        _data: CheckerData,
    ) -> Result<(), anyhow::Error> {
        self.steps += 1;
        if let Some(dl) = self.deadline
            && self.steps.is_multiple_of(32)
            && Instant::now() >= dl
        {
            anyhow::bail!("deadline exceeded");
        }
        Ok(())
    }
}

/// Transcript recorder binding exact loaded clauses & assumptions and rejecting undeclared additions.
struct TranscriptGuard {
    expected_clauses: BTreeSet<Vec<i32>>,
    seen_loading_clauses: BTreeSet<Vec<i32>>,
    loading_finished: Arc<AtomicBool>,
    expected_assumptions: Option<Vec<i32>>,
    unsat_events: usize,
    failed_assumption_events: usize,
    model_events: usize,
}

impl TranscriptGuard {
    fn new(clauses: &[Vec<i32>], assumptions: &[i32], loading_finished: Arc<AtomicBool>) -> Self {
        let mut expected_clauses = BTreeSet::new();
        for c in clauses {
            let mut norm = canonical_lits(c);
            if !is_tautology(&norm) {
                norm.shrink_to_fit();
                expected_clauses.insert(norm);
            }
        }
        let expected_assumptions = (!assumptions.is_empty()).then(|| canonical_lits(assumptions));
        Self {
            expected_clauses,
            seen_loading_clauses: BTreeSet::new(),
            loading_finished,
            expected_assumptions,
            unsat_events: 0,
            failed_assumption_events: 0,
            model_events: 0,
        }
    }
}

impl ProofTranscriptProcessor for TranscriptGuard {
    fn process_step(&mut self, step: &ProofTranscriptStep) -> Result<(), anyhow::Error> {
        match step {
            ProofTranscriptStep::AddClause { clause } => {
                if self.loading_finished.load(Ordering::Acquire) {
                    anyhow::bail!("undeclared clause addition inside proof stream");
                }
                let norm = canonical_lits(&lits_to_i32(clause));
                if !self.expected_clauses.contains(&norm) {
                    anyhow::bail!("clause added to checker is not in declared input formula");
                }
                self.seen_loading_clauses.insert(norm);
            }
            ProofTranscriptStep::Unsat => {
                self.unsat_events += 1;
            }
            ProofTranscriptStep::Assume { assumptions } => {
                let got = canonical_lits(&lits_to_i32(assumptions));
                if self.expected_assumptions.as_ref() != Some(&got) {
                    anyhow::bail!("proof assumptions do not match declared assumptions");
                }
            }
            ProofTranscriptStep::FailedAssumptions { failed_core } => {
                self.failed_assumption_events += 1;
                if let Some(expected) = &self.expected_assumptions {
                    for lit in lits_to_i32(failed_core) {
                        if !expected.contains(&lit) {
                            anyhow::bail!("failed assumption core contains undeclared literal");
                        }
                    }
                } else {
                    anyhow::bail!("failed assumptions step without declared assumptions");
                }
            }
            ProofTranscriptStep::Model { .. } => {
                self.model_events += 1;
            }
            _ => {}
        }
        Ok(())
    }
}

fn canonical_lits(lits: &[i32]) -> Vec<i32> {
    let mut out = lits.to_vec();
    out.sort_unstable();
    out.dedup();
    out
}

fn is_tautology(sorted_lits: &[i32]) -> bool {
    sorted_lits.windows(2).any(|w| w[0] == -w[1])
}

fn to_varisat_lit(lit: i32) -> Result<Lit, VerifyError> {
    if lit == 0 {
        return Err(VerifyError::InvalidInput("zero DIMACS literal".into()));
    }
    let idx = usize::try_from(lit.unsigned_abs() - 1)
        .map_err(|_| VerifyError::InvalidInput("literal index overflow".into()))?;
    Ok(Var::from_index(idx).lit(lit > 0))
}

fn lits_to_i32(lits: &[Lit]) -> Vec<i32> {
    lits.iter()
        .map(|l| {
            let v = i32::try_from(l.var().index() + 1).expect("var index overflow");
            if l.is_positive() { v } else { -v }
        })
        .collect()
}

/// Solve CNF with optional assumptions and deadline, producing checked SAT models or
/// `varisat-checker`-verified UNSAT proofs.
pub fn solve_and_check_cnf(
    num_vars: usize,
    clauses: &[Vec<i32>],
    assumptions: &[i32],
    deadline: Option<Instant>,
) -> VerifyResult<SatOutcome> {
    let mut proof_buf: Vec<u8> = Vec::new();
    let mut dl_proc = DeadlineProcessor { deadline, steps: 0 };
    let sat_model: Option<Vec<i32>>;
    let solve_ok: bool;
    {
        let mut solver = Solver::new();
        solver.write_proof(&mut proof_buf, ProofFormat::Varisat);
        if deadline.is_some() {
            solver.add_proof_processor(&mut dl_proc);
        }
        for _ in 0..num_vars {
            let _ = solver.new_var();
        }
        for c in clauses {
            let vlits: Vec<Lit> = c.iter().map(|&l| to_varisat_lit(l)).collect::<VerifyResult<_>>()?;
            solver.add_clause(&vlits);
        }
        if !assumptions.is_empty() {
            let vass: Vec<Lit> = assumptions
                .iter()
                .map(|&l| to_varisat_lit(l))
                .collect::<VerifyResult<_>>()?;
            solver.assume(&vass);
        }
        match solver.solve() {
            Ok(true) => {
                solve_ok = true;
                sat_model = solver.model().map(|m| lits_to_i32(&m));
            }
            Ok(false) => {
                solve_ok = false;
                sat_model = None;
            }
            Err(_) => {
                return Ok(SatOutcome::Unknown {
                    reason: UnknownReason::DeadlineExhausted,
                });
            }
        }
        solver
            .close_proof()
            .map_err(|e| VerifyError::SolverFailure(e.to_string()))?;
    }

    if solve_ok {
        let model_lits = sat_model
            .ok_or_else(|| VerifyError::SolverFailure("solver returned SAT without model".into()))?;
        let mut h = CanonicalHasher::new("leonardo.sat_witness", CANONICAL_ENCODING_VERSION);
        h.update_u64(model_lits.len() as u64);
        for &l in &model_lits {
            h.update_i64(i64::from(l));
        }
        return Ok(SatOutcome::Sat {
            model_lits,
            witness_digest: h.finish(),
        });
    }

    let checked_unsat_events = verify_raw_varisat_proof(clauses, assumptions, &proof_buf)?;
    let mut h = CanonicalHasher::new("leonardo.unsat_proof", CANONICAL_ENCODING_VERSION);
    h.update_bytes(&proof_buf);
    Ok(SatOutcome::Unsat {
        proof_bytes: proof_buf,
        proof_digest: h.finish(),
        checked_unsat_events,
    })
}

/// Independently check a native Varisat UNSAT proof by registering a `ProofTranscriptProcessor`
/// BEFORE adding clauses and requiring checked `Unsat` (or `FailedAssumptions` when assumed).
pub fn verify_raw_varisat_proof(
    clauses: &[Vec<i32>],
    assumptions: &[i32],
    proof_bytes: &[u8],
) -> VerifyResult<usize> {
    let loading_finished = Arc::new(AtomicBool::new(false));
    let mut guard = TranscriptGuard::new(clauses, assumptions, Arc::clone(&loading_finished));
    let mut checker = Checker::new();
    checker.add_transcript(&mut guard);
    for c in clauses {
        let vlits: Vec<Lit> = c.iter().map(|&l| to_varisat_lit(l)).collect::<VerifyResult<_>>()?;
        checker.add_clause(&vlits).map_err(|e| VerifyError::ProofRejected(e.to_string()))?;
    }
    loading_finished.store(true, Ordering::Release);
    checker.check_proof(proof_bytes).map_err(|e| VerifyError::ProofRejected(e.to_string()))?;
    let verified_events = if assumptions.is_empty() {
        guard.unsat_events
    } else {
        guard.unsat_events + guard.failed_assumption_events
    };
    if verified_events == 0 {
        return Err(VerifyError::ProofRejected("proof checked without Unsat/FailedAssumptions".into()));
    }
    if guard.seen_loading_clauses != guard.expected_clauses && guard.unsat_events == 0 {
        return Err(VerifyError::ProofRejected("transcript did not bind all input clauses".into()));
    }
    Ok(verified_events)
}

/// Solve an `OriginalProblem` via `LoweringBinding`, certifying SAT via lifted eval or UNSAT via checker.
pub fn certify_original_problem(
    problem: &OriginalProblem,
    binding: &LoweringBinding,
    deadline: Option<Instant>,
) -> VerifyResult<VerificationOutcome> {
    let lowered = problem.lower_to_cnf().map_err(VerifyError::InvalidInput)?;
    match solve_and_check_cnf(lowered.total_vars, &lowered.clauses, &[], deadline)? {
        SatOutcome::Sat { model_lits, witness_digest } => match lifted_evaluate(problem, binding, &model_lits) {
            Ok(orig) => Ok(VerificationOutcome::CertifiedSat {
                witness_digest,
                lifted_summary: format!("{} original vars verified", orig.len()),
            }),
            Err(report) => Ok(VerificationOutcome::Refuted { report }),
        },
        SatOutcome::Unsat { proof_digest, .. } => Ok(VerificationOutcome::CertifiedUnsat {
            proof_digest,
            core_size: lowered.clauses.len(),
        }),
        SatOutcome::Unknown { reason } => Ok(VerificationOutcome::Unknown { reason }),
    }
}
