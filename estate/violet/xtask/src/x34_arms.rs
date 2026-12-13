//! Study X-34 solver arms (`B0-cdcl`, `B0-reduced`, `H-cheap`, `Menu(0..5)`).

use std::time::{Duration, Instant};

use leonardo_core::{ContentDigest, UnknownReason, VerificationOutcome};
use leonardo_verify::problem::lifted_evaluate;
use leonardo_verify::reducer::{ReducedProblem, ReducedStatus, reduce_cnf};
use leonardo_verify::sat_checker::{SatOutcome, certify_original_problem, solve_and_check_cnf};
use serde::{Deserialize, Serialize};

use crate::x34_gen::{NUM_CHOICES, X34Cluster};
use crate::x34_learn::extract_menu_features;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrialRecord {
    pub arm: String,
    pub certified: bool,
    pub outcome_tag: String,
    pub elapsed_ms: f64,
    pub overhead_ms: f64,
}

/// `B0-cdcl`: direct native CDCL + original-problem lifted evaluation / varisat-checker UNSAT.
pub fn run_b0_cdcl(cluster: &X34Cluster, deadline_ms: u64) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let out = certify_original_problem(&cluster.problem, &cluster.binding, Some(dl))
        .map_err(|e| e.to_string());
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record("B0-cdcl", out, elapsed_ms, 0.0)
}

/// `B0-reduced`: frozen pre-reducer followed by CDCL on residual + lifted/proof verification.
pub fn run_b0_reduced(cluster: &X34Cluster, deadline_ms: u64) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);
    let out = solve_reduced_and_verify(cluster, &reduced, None, dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record("B0-reduced", out, elapsed_ms, 0.0)
}

/// `H-cheap`: pre-reducer + minimum immediate root-cost choice continuation.
pub fn run_h_cheap(cluster: &X34Cluster, deadline_ms: u64) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);

    let f0 = Instant::now();
    let best_idx = (0..NUM_CHOICES)
        .min_by_key(|&k| (cluster.root_costs[k], k))
        .unwrap_or(0);
    let overhead_ms = f0.elapsed().as_secs_f64() * 1000.0;

    let out = solve_reduced_and_verify(cluster, &reduced, Some(best_idx), dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record("H-cheap", out, elapsed_ms, overhead_ms)
}

/// Exact two-stage continuation prioritizing choice `choice_idx` (`L_k` first, then fallback `~L_k`
/// if `L_k` is proof-checked UNSAT) so every arm preserves completeness for the original instance.
pub fn run_menu_choice(
    cluster: &X34Cluster,
    choice_idx: usize,
    deadline_ms: u64,
) -> (TrialRecord, f64) {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);

    let f0 = Instant::now();
    let feats = extract_menu_features(cluster, &reduced);
    let score_sum: f64 = feats
        .iter()
        .map(|f| f.iter().enumerate().map(|(i, x)| x * (i as f64 + 1.0)).sum::<f64>())
        .sum();
    std::hint::black_box(score_sum);
    let feature_overhead_ms = f0.elapsed().as_secs_f64() * 1000.0;

    let out = solve_reduced_and_verify(cluster, &reduced, Some(choice_idx), dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rec = outcome_to_record(&format!("menu_{choice_idx}"), out, elapsed_ms, feature_overhead_ms);
    (rec, feature_overhead_ms)
}

pub fn solve_reduced_and_verify(
    cluster: &X34Cluster,
    reduced: &ReducedProblem,
    first_choice: Option<usize>,
    dl: Instant,
) -> Result<VerificationOutcome, String> {
    if Instant::now() >= dl {
        return Ok(VerificationOutcome::Unknown { reason: UnknownReason::DeadlineExhausted });
    }
    match reduced.status {
        ReducedStatus::UnsatDetected => verify_full_unsat(cluster, dl),
        ReducedStatus::SolvedByReduction => lift_and_check(cluster, reduced, &[], ContentDigest::ZERO),
        ReducedStatus::Residual => {
            if let Some(choice_idx) = first_choice {
                let lit = i32::try_from(cluster.choice_vars[choice_idx]).unwrap();
                let mut branch = reduced.residual_clauses.clone();
                branch.push(vec![lit]);
                match solve_and_check_cnf(reduced.total_vars, &branch, &[], Some(dl))
                    .map_err(|e| e.to_string())?
                {
                    SatOutcome::Sat { model_lits, witness_digest } => {
                        return lift_and_check(cluster, reduced, &model_lits, witness_digest);
                    }
                    SatOutcome::Unsat { .. } => {
                        if Instant::now() >= dl {
                            return Ok(VerificationOutcome::Unknown { reason: UnknownReason::DeadlineExhausted });
                        }
                        let mut fallback = reduced.residual_clauses.clone();
                        fallback.push(vec![-lit]);
                        return match solve_and_check_cnf(reduced.total_vars, &fallback, &[], Some(dl))
                            .map_err(|e| e.to_string())?
                        {
                            SatOutcome::Sat { model_lits, witness_digest } => {
                                lift_and_check(cluster, reduced, &model_lits, witness_digest)
                            }
                            SatOutcome::Unsat { .. } => verify_full_unsat(cluster, dl),
                            SatOutcome::Unknown { reason } => Ok(VerificationOutcome::Unknown { reason }),
                        };
                    }
                    SatOutcome::Unknown { reason } => return Ok(VerificationOutcome::Unknown { reason }),
                }
            }
            match solve_and_check_cnf(reduced.total_vars, &reduced.residual_clauses, &[], Some(dl))
                .map_err(|e| e.to_string())?
            {
                SatOutcome::Sat { model_lits, witness_digest } => {
                    lift_and_check(cluster, reduced, &model_lits, witness_digest)
                }
                SatOutcome::Unsat { proof_digest, .. } => Ok(VerificationOutcome::CertifiedUnsat {
                    proof_digest,
                    core_size: reduced.residual_clauses.len(),
                }),
                SatOutcome::Unknown { reason } => Ok(VerificationOutcome::Unknown { reason }),
            }
        }
    }
}

fn verify_full_unsat(cluster: &X34Cluster, dl: Instant) -> Result<VerificationOutcome, String> {
    let lowered = cluster.problem.lower_to_cnf()?;
    match solve_and_check_cnf(lowered.total_vars, &lowered.clauses, &[], Some(dl))
        .map_err(|e| e.to_string())?
    {
        SatOutcome::Unsat { proof_digest, .. } => Ok(VerificationOutcome::CertifiedUnsat {
            proof_digest,
            core_size: lowered.clauses.len(),
        }),
        SatOutcome::Unknown { reason } => Ok(VerificationOutcome::Unknown { reason }),
        SatOutcome::Sat { .. } => Err("reduced unsat but full CNF sat".into()),
    }
}

fn lift_and_check(
    cluster: &X34Cluster,
    reduced: &ReducedProblem,
    model_lits: &[i32],
    witness_digest: ContentDigest,
) -> Result<VerificationOutcome, String> {
    let full = reduced.lift_assignment(model_lits)?;
    match lifted_evaluate(&cluster.problem, &cluster.binding, &full) {
        Ok(v) => Ok(VerificationOutcome::CertifiedSat {
            witness_digest,
            lifted_summary: format!("{} vars", v.len()),
        }),
        Err(report) => Ok(VerificationOutcome::Refuted { report }),
    }
}

pub fn outcome_to_record(
    arm: &str,
    out: Result<VerificationOutcome, String>,
    elapsed_ms: f64,
    overhead_ms: f64,
) -> TrialRecord {
    match out {
        Ok(VerificationOutcome::CertifiedSat { .. }) => TrialRecord {
            arm: arm.into(), certified: true, outcome_tag: "certified_sat".into(), elapsed_ms, overhead_ms,
        },
        Ok(VerificationOutcome::CertifiedUnsat { .. }) => TrialRecord {
            arm: arm.into(), certified: true, outcome_tag: "certified_unsat".into(), elapsed_ms, overhead_ms,
        },
        Ok(VerificationOutcome::Refuted { report }) => TrialRecord {
            arm: arm.into(), certified: false, outcome_tag: format!("refuted: {}", report.message), elapsed_ms, overhead_ms,
        },
        Ok(VerificationOutcome::Unknown { reason }) => TrialRecord {
            arm: arm.into(), certified: false, outcome_tag: format!("unknown_{reason:?}"), elapsed_ms, overhead_ms,
        },
        Err(err) => TrialRecord {
            arm: arm.into(), certified: false, outcome_tag: format!("error: {err}"), elapsed_ms, overhead_ms,
        },
    }
}
