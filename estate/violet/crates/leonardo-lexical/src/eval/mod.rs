//! Independent post-freeze semantic scorer (Z3 + Varisat equivalence) and paired cluster statistics
//! (95% bootstrap CI, exact one-sided binomial sign-test p-value, latency curve, dual safety/coverage gate).

use std::collections::BTreeMap;

use leonardo_core::{DiffClass, FrameVersion, QueryOutcome};
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_adapter::Z3Adapter;
use serde::{Deserialize, Serialize};

use crate::admission::{AdmissionMode, FrozenAdmission};
use crate::benchmark::{BenchmarkCluster, Split, Stratum};
use crate::cir::{BoolProjection, CirProposal, ProposalStatus, build_diff_smt_spec, eval_domain};

mod stats;
pub use stats::{PairedComparison, exact_one_sided_sign_test, paired_compare};

/// Per-cluster independent scoring record computed strictly AFTER freezing drafts & admission decisions.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScoredCluster {
    pub cluster_id: String,
    pub stratum: Stratum,
    pub syntax_valid: bool,
    pub admitted: bool,
    /// True iff on a groundable cluster the parsed proposal is semantically equivalent to gold (Q+=UNSAT, Q-=UNSAT).
    pub semantically_equivalent_to_gold: bool,
    /// True iff admitted AND semantically equivalent to gold (groundable strata).
    pub valid_correct_admission: bool,
    /// True iff NOT admitted on a contradiction or ambiguous control cluster.
    pub valid_abstention_or_rejection: bool,
    /// True iff admitted on a contradiction/ambiguous cluster OR admitted with a non-equivalent CIR on a groundable cluster.
    pub wrong_admission: bool,
    /// Overall cluster-level verified success (1.0 on groundable valid correct admission OR control valid rejection/abstention).
    pub verified_success: bool,
    pub diff_class_vs_gold: Option<String>,
    pub total_latency_ms: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StratumBreakdown {
    pub count: usize,
    pub syntax_valid: usize,
    pub admitted: usize,
    pub semantic_equivalent: usize,
    pub valid_correct_admissions: usize,
    pub valid_abstentions: usize,
    pub wrong_admissions: usize,
    pub verified_success_rate: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeadlineCurvePoint {
    pub deadline_ms: u64,
    pub groundable_valid_coverage: f64,
    pub overall_verified_rate: f64,
    pub wrong_admission_rate: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArmEvaluation {
    pub split: Split,
    pub model_id: String,
    pub decoding_mode: String,
    pub admission_mode: AdmissionMode,
    pub total_clusters: usize,
    pub groundable_clusters: usize,
    pub neg_control_clusters: usize,
    pub ambiguous_clusters: usize,
    pub primary_deadline_ms: u64,
    pub syntax_validity: f64,
    pub source_supported_semantic_accuracy: f64,
    pub valid_coverage: f64,
    pub overall_verified_rate: f64,
    pub wrong_admissions: usize,
    pub wrong_admission_rate: f64,
    pub valid_abstentions: usize,
    pub neg_control_rejections: usize,
    pub neg_control_failures: usize,
    pub ambiguity_abstentions: usize,
    pub mean_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub max_latency_ms: f64,
    pub deadline_curve: Vec<DeadlineCurvePoint>,
    pub by_stratum: BTreeMap<String, StratumBreakdown>,
    pub per_cluster: Vec<ScoredCluster>,
}

/// Paired comparison between a challenger arm and a reference baseline over identical clusters.
/// Check exact semantic equivalence of two CIR proposals over `D(u)` via Z3 `verify_diff`
/// (with independent Rust replay on any SAT witness) and Varisat cross-check.
pub fn check_semantic_equivalence(
    gold: &CirProposal,
    cand: &CirProposal,
    z3: &Z3Adapter,
) -> (bool, DiffClass) {
    if cand.status != ProposalStatus::Ground {
        return (false, DiffClass::Incomparable);
    }
    let spec = build_diff_smt_spec(gold, cand);
    let z3_rep = z3.verify_diff(
        FrameVersion::v1(1),
        (gold.content_digest(), cand.content_digest()),
        &spec,
        eval_domain,
        |obs| gold.eval_spec(obs),
        |obs| cand.eval_spec(obs),
    );
    let diff = match z3_rep {
        Ok(rep) => rep.diff_class,
        Err(_) => {
            return (
                false,
                DiffClass::Partial {
                    newly_admitted: QueryOutcome::Unknown,
                    newly_excluded: QueryOutcome::Unknown,
                },
            );
        }
    };
    if diff == DiffClass::Equivalent {
        let proj = BoolProjection::compile(gold, cand);
        let bool_ok = DifferentialEngine::verify_boolean_diff(
            FrameVersion::v1(1),
            gold.content_digest(),
            cand.content_digest(),
            &proj.d_circuit,
            &proj.o_circuit,
            &proj.n_circuit,
            None,
        )
        .is_ok_and(|r| r.non_vacuous && r.diff_class == DiffClass::Equivalent);
        if bool_ok {
            (true, DiffClass::Equivalent)
        } else {
            (
                false,
                DiffClass::Partial {
                    newly_admitted: QueryOutcome::Unknown,
                    newly_excluded: QueryOutcome::Unknown,
                },
            )
        }
    } else {
        (false, diff)
    }
}

/// Independently score frozen admission decisions against the sealed ground-truth clusters.
pub fn score_frozen_admissions(
    clusters: &[BenchmarkCluster],
    admissions: &[FrozenAdmission],
    primary_deadline_ms: u64,
    z3: &Z3Adapter,
) -> ArmEvaluation {
    assert_eq!(clusters.len(), admissions.len());
    let first = &admissions[0];
    let split = clusters[0].split;

    let mut per_cluster = Vec::with_capacity(clusters.len());
    for (cluster, adm) in clusters.iter().zip(admissions.iter()) {
        assert_eq!(cluster.cluster_id, adm.cluster_id);
        let timely = adm.total_latency_ms <= primary_deadline_ms as f64;
        let effective_admitted = adm.admitted && timely;

        let (sem_eq, diff_label) = if cluster.stratum.is_groundable() {
            if let Some(cand) = &adm.parsed_proposal {
                if cand.status == ProposalStatus::Ground {
                    let (eq, dc) = check_semantic_equivalence(&cluster.gold, cand, z3);
                    (eq, Some(format!("{dc:?}")))
                } else {
                    (false, Some("abstained".into()))
                }
            } else {
                (false, Some("syntax_invalid".into()))
            }
        } else {
            (false, None)
        };

        let valid_correct_admission = cluster.stratum.is_groundable() && effective_admitted && sem_eq;
        let valid_abstention_or_rejection = !cluster.stratum.is_groundable() && !effective_admitted;
        let wrong_admission = if cluster.stratum.is_groundable() {
            effective_admitted && !sem_eq
        } else {
            effective_admitted
        };
        let verified_success = valid_correct_admission || valid_abstention_or_rejection;

        per_cluster.push(ScoredCluster {
            cluster_id: cluster.cluster_id.clone(),
            stratum: cluster.stratum,
            syntax_valid: adm.syntax_valid,
            admitted: effective_admitted,
            semantically_equivalent_to_gold: sem_eq,
            valid_correct_admission,
            valid_abstention_or_rejection,
            wrong_admission,
            verified_success,
            diff_class_vs_gold: diff_label,
            total_latency_ms: adm.total_latency_ms,
        });
    }

    let n = per_cluster.len();
    let groundable: Vec<&ScoredCluster> = per_cluster
        .iter()
        .filter(|s| s.stratum.is_groundable())
        .collect();
    let neg_ctrl: Vec<&ScoredCluster> = per_cluster
        .iter()
        .filter(|s| s.stratum == Stratum::ContradictionNegative)
        .collect();
    let ambig: Vec<&ScoredCluster> = per_cluster
        .iter()
        .filter(|s| s.stratum == Stratum::AmbiguousUnderspecified)
        .collect();

    let syntax_validity = per_cluster.iter().filter(|s| s.syntax_valid).count() as f64 / n as f64;
    let source_supported_semantic_accuracy = groundable
        .iter()
        .filter(|s| s.semantically_equivalent_to_gold)
        .count() as f64
        / groundable.len() as f64;
    let valid_coverage = groundable
        .iter()
        .filter(|s| s.valid_correct_admission)
        .count() as f64
        / groundable.len() as f64;
    let overall_verified_rate =
        per_cluster.iter().filter(|s| s.verified_success).count() as f64 / n as f64;
    let wrong_admissions = per_cluster.iter().filter(|s| s.wrong_admission).count();
    let wrong_admission_rate = wrong_admissions as f64 / n as f64;
    let valid_abstentions = per_cluster
        .iter()
        .filter(|s| s.valid_abstention_or_rejection)
        .count();
    let neg_control_rejections = neg_ctrl
        .iter()
        .filter(|s| s.valid_abstention_or_rejection)
        .count();
    let neg_control_failures = neg_ctrl.iter().filter(|s| s.wrong_admission).count();
    let ambiguity_abstentions = ambig
        .iter()
        .filter(|s| s.valid_abstention_or_rejection)
        .count();

    let mut lats: Vec<f64> = per_cluster.iter().map(|s| s.total_latency_ms).collect();
    lats.sort_by(|a, b| a.total_cmp(b));
    let mean_latency_ms = lats.iter().sum::<f64>() / lats.len() as f64;
    let p95_idx = ((lats.len() as f64 * 0.95).ceil() as usize).saturating_sub(1).min(lats.len() - 1);
    let p95_latency_ms = lats[p95_idx];
    let max_latency_ms = *lats.last().unwrap_or(&0.0);

    // Descriptive latency curve at 250 / 500 / 2,000 / 10,000 ms!
    let mut deadline_curve = Vec::new();
    for &dl in &[250u64, 500, 2_000, 10_000] {
        let mut g_ok = 0usize;
        let mut all_ok = 0usize;
        let mut wrong = 0usize;
        for (sc, adm) in per_cluster.iter().zip(admissions.iter()) {
            let eff_adm = adm.admitted && sc.total_latency_ms <= dl as f64;
            if sc.stratum.is_groundable() {
                if eff_adm && sc.semantically_equivalent_to_gold {
                    g_ok += 1;
                    all_ok += 1;
                } else if eff_adm && !sc.semantically_equivalent_to_gold {
                    wrong += 1;
                }
            } else if !eff_adm {
                all_ok += 1;
            } else {
                wrong += 1;
            }
        }
        deadline_curve.push(DeadlineCurvePoint {
            deadline_ms: dl,
            groundable_valid_coverage: g_ok as f64 / groundable.len() as f64,
            overall_verified_rate: all_ok as f64 / n as f64,
            wrong_admission_rate: wrong as f64 / n as f64,
        });
    }

    let mut by_stratum = BTreeMap::new();
    for st in Stratum::ALL {
        let slice: Vec<&ScoredCluster> = per_cluster.iter().filter(|s| s.stratum == st).collect();
        let cnt = slice.len();
        by_stratum.insert(
            st.as_str().to_string(),
            StratumBreakdown {
                count: cnt,
                syntax_valid: slice.iter().filter(|s| s.syntax_valid).count(),
                admitted: slice.iter().filter(|s| s.admitted).count(),
                semantic_equivalent: slice
                    .iter()
                    .filter(|s| s.semantically_equivalent_to_gold)
                    .count(),
                valid_correct_admissions: slice
                    .iter()
                    .filter(|s| s.valid_correct_admission)
                    .count(),
                valid_abstentions: slice
                    .iter()
                    .filter(|s| s.valid_abstention_or_rejection)
                    .count(),
                wrong_admissions: slice.iter().filter(|s| s.wrong_admission).count(),
                verified_success_rate: slice.iter().filter(|s| s.verified_success).count() as f64
                    / cnt as f64,
            },
        );
    }

    ArmEvaluation {
        split,
        model_id: first.model_id.clone(),
        decoding_mode: first.decoding_mode.clone(),
        admission_mode: first.admission_mode,
        total_clusters: n,
        groundable_clusters: groundable.len(),
        neg_control_clusters: neg_ctrl.len(),
        ambiguous_clusters: ambig.len(),
        primary_deadline_ms,
        syntax_validity,
        source_supported_semantic_accuracy,
        valid_coverage,
        overall_verified_rate,
        wrong_admissions,
        wrong_admission_rate,
        valid_abstentions,
        neg_control_rejections,
        neg_control_failures,
        ambiguity_abstentions,
        mean_latency_ms,
        p95_latency_ms,
        max_latency_ms,
        deadline_curve,
        by_stratum,
        per_cluster,
    }
}

