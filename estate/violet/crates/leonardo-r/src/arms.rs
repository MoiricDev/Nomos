//! Study X-38 solver arms with exact end-to-end verification and selector-overhead accounting.
#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use leonardo_core::{ContentDigest, UnknownReason, VerificationOutcome};
use leonardo_verify::problem::lifted_evaluate;
use leonardo_verify::reducer::{ReducedProblem, ReducedStatus, reduce_cnf};
use leonardo_verify::sat_checker::{SatOutcome, certify_original_problem, solve_and_check_cnf};
use serde::{Deserialize, Serialize};

use crate::dataset::{NUM_CHOICES, X38Cluster};
use crate::features::extract_choice_features;
use crate::models::{
    GnnMlpRanker, LinearRanker, apply_sham_permutation, score_h_bcp, select_best_choice,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrialRecord {
    pub arm: String,
    pub chosen_idx: Option<usize>,
    pub certified: bool,
    pub outcome_tag: String,
    pub elapsed_ms: f64,
    pub overhead_ms: f64,
}

/// `B0-cdcl`: direct native CDCL + lifted original evaluation / `varisat-checker` UNSAT proof.
pub fn run_b0_cdcl(cluster: &X38Cluster, deadline_ms: u64) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let out = certify_original_problem(&cluster.problem, &cluster.binding, Some(dl))
        .map_err(|e| e.to_string());
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record("B0-cdcl", None, out, elapsed_ms, 0.0)
}

/// `B0-reduced`: frozen `reduce_cnf` + CDCL on residual + lifted/proof verification.
pub fn run_b0_reduced(cluster: &X38Cluster, deadline_ms: u64) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);
    let out = solve_reduced_and_verify(cluster, &reduced, None, dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record("B0-reduced", None, out, elapsed_ms, 0.0)
}

/// `H-cheap`: `reduce_cnf` + minimum immediate root-cost choice continuation.
pub fn run_h_cheap(cluster: &X38Cluster, deadline_ms: u64) -> TrialRecord {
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
    outcome_to_record("H-cheap", Some(best_idx), out, elapsed_ms, overhead_ms)
}

/// `H-bcp`: deterministic non-learned 1-step BCP conflict-avoidance + propagation heuristic.
pub fn run_h_bcp(cluster: &X38Cluster, deadline_ms: u64) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);

    let f0 = Instant::now();
    let feats = extract_choice_features(cluster, &reduced);
    let scores = score_h_bcp(&feats);
    let best_idx = select_best_choice(&scores);
    let overhead_ms = f0.elapsed().as_secs_f64() * 1000.0;

    let out = solve_reduced_and_verify(cluster, &reduced, Some(best_idx), dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record("H-bcp", Some(best_idx), out, elapsed_ms, overhead_ms)
}

/// `R-linear` (or `R-sham` when `sham_seed.is_some()`).
pub fn run_r_linear(
    arm_name: &str,
    cluster: &X38Cluster,
    model: &LinearRanker,
    sham_seed: Option<u64>,
    deadline_ms: u64,
) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);

    let f0 = Instant::now();
    let feats = extract_choice_features(cluster, &reduced);
    let mut scores = model.score_all(&feats);
    if let Some(seed) = sham_seed {
        scores = apply_sham_permutation(&scores, seed, cluster.cluster_id);
    }
    let best_idx = select_best_choice(&scores);
    let overhead_ms = f0.elapsed().as_secs_f64() * 1000.0;

    let out = solve_reduced_and_verify(cluster, &reduced, Some(best_idx), dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record(arm_name, Some(best_idx), out, elapsed_ms, overhead_ms)
}

/// `R-gnn-mlp` (or `R-sham` when `sham_seed.is_some()`).
pub fn run_r_gnn_mlp(
    arm_name: &str,
    cluster: &X38Cluster,
    model: &GnnMlpRanker,
    sham_seed: Option<u64>,
    deadline_ms: u64,
) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);

    let f0 = Instant::now();
    let feats = extract_choice_features(cluster, &reduced);
    let mut scores = model.score_all(&feats);
    if let Some(seed) = sham_seed {
        scores = apply_sham_permutation(&scores, seed, cluster.cluster_id);
    }
    let best_idx = select_best_choice(&scores);
    let overhead_ms = f0.elapsed().as_secs_f64() * 1000.0;

    let out = solve_reduced_and_verify(cluster, &reduced, Some(best_idx), dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record(arm_name, Some(best_idx), out, elapsed_ms, overhead_ms)
}

/// Execute menu choice `k` charging real measured 2-hop + BCP + `GnnMlpRanker` overhead.
pub fn run_menu_choice_charged(
    cluster: &X38Cluster,
    choice_idx: usize,
    gnn: &GnnMlpRanker,
    deadline_ms: u64,
) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);

    let f0 = Instant::now();
    let feats = extract_choice_features(cluster, &reduced);
    let scores = gnn.score_all(&feats);
    std::hint::black_box(scores);
    let overhead_ms = f0.elapsed().as_secs_f64() * 1000.0;

    let out = solve_reduced_and_verify(cluster, &reduced, Some(choice_idx), dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record(&format!("menu_{choice_idx}"), Some(choice_idx), out, elapsed_ms, overhead_ms)
}

/// Execute menu choice `k` for `train` oracle labeling (no model scoring needed).
pub fn run_menu_choice_raw(
    cluster: &X38Cluster,
    choice_idx: usize,
    deadline_ms: u64,
) -> TrialRecord {
    let t0 = Instant::now();
    let dl = t0 + Duration::from_millis(deadline_ms);
    let lowered = cluster.problem.lower_to_cnf().expect("lowering valid");
    let reduced = reduce_cnf(lowered.total_vars, &lowered.clauses);
    let out = solve_reduced_and_verify(cluster, &reduced, Some(choice_idx), dl);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    outcome_to_record(&format!("train_menu_{choice_idx}"), Some(choice_idx), out, elapsed_ms, 0.0)
}

/// Complete two-stage verified continuation (`L_k` first, fallback `~L_k` if refuted).
pub fn solve_reduced_and_verify(
    cluster: &X38Cluster,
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
                            return Ok(VerificationOutcome::Unknown {
                                reason: UnknownReason::DeadlineExhausted,
                            });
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
                            SatOutcome::Unknown { reason } => {
                                Ok(VerificationOutcome::Unknown { reason })
                            }
                        };
                    }
                    SatOutcome::Unknown { reason } => {
                        return Ok(VerificationOutcome::Unknown { reason });
                    }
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

fn verify_full_unsat(cluster: &X38Cluster, dl: Instant) -> Result<VerificationOutcome, String> {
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
    cluster: &X38Cluster,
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
    chosen_idx: Option<usize>,
    out: Result<VerificationOutcome, String>,
    elapsed_ms: f64,
    overhead_ms: f64,
) -> TrialRecord {
    match out {
        Ok(VerificationOutcome::CertifiedSat { .. }) => TrialRecord {
            arm: arm.into(), chosen_idx, certified: true, outcome_tag: "certified_sat".into(), elapsed_ms, overhead_ms,
        },
        Ok(VerificationOutcome::CertifiedUnsat { .. }) => TrialRecord {
            arm: arm.into(), chosen_idx, certified: true, outcome_tag: "certified_unsat".into(), elapsed_ms, overhead_ms,
        },
        Ok(VerificationOutcome::Refuted { report }) => TrialRecord {
            arm: arm.into(), chosen_idx, certified: false, outcome_tag: format!("refuted: {}", report.message), elapsed_ms, overhead_ms,
        },
        Ok(VerificationOutcome::Unknown { reason }) => TrialRecord {
            arm: arm.into(), chosen_idx, certified: false, outcome_tag: format!("unknown_{reason:?}"), elapsed_ms, overhead_ms,
        },
        Err(err) => TrialRecord {
            arm: arm.into(), chosen_idx, certified: false, outcome_tag: format!("error: {err}"), elapsed_ms, overhead_ms,
        },
    }
}
