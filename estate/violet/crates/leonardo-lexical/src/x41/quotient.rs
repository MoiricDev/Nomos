//! Persistent Z3 `(Q_+, Q_-)` + Varisat `BoolProjection` equivalence quotienting for Study X-41.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Instant;

use leonardo_core::frames::{DiffClass, FrameVersion, QueryOutcome};
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_adapter::SmtVal;
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};

use crate::admission::AdmissionStatus;
use crate::benchmark::PublicPromptCase;
use crate::cir::{
    BoolProjection, CirProposal, ProposalStatus, build_diff_smt_spec, eval_domain,
};
use crate::x41::backtrans::{ast_complexity, render_witness_english};
use crate::x41::types::X41RawDraft;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuotientClass {
    pub class_id: usize,
    pub representative: CirProposal,
    pub member_indices: Vec<usize>,
    pub vote_count: usize,
    pub min_draft_idx: usize,
    pub ast_complexity: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeparatingWitness {
    pub class_a: usize,
    pub class_b: usize,
    pub assignment: BTreeMap<String, SmtVal>,
    pub english: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AbstainVoteSummary {
    pub contradiction_votes: usize,
    pub ambiguous_votes: usize,
    pub first_contradiction_idx: Option<usize>,
    pub first_ambiguous_idx: Option<usize>,
}

impl AbstainVoteSummary {
    pub fn total(&self) -> usize {
        self.contradiction_votes + self.ambiguous_votes
    }

    pub fn min_draft_idx(&self) -> Option<usize> {
        match (self.first_contradiction_idx, self.first_ambiguous_idx) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuotientOutcome {
    pub cluster_id: String,
    pub q_ground: usize,
    pub classes: Vec<QuotientClass>,
    pub witnesses: Vec<SeparatingWitness>,
    pub abstains: AbstainVoteSummary,
    pub rejected_count: usize,
    pub timed_out_any: bool,
    pub malformed_any: bool,
    pub z3_quotient_ms: f64,
    pub varisat_checked: bool,
    pub z3_varisat_disagree: bool,
    pub z3_unknown_pairs: usize,
}

/// Shared trigger determining when `WitnessJudge` must adjudicate a divergent quotient.
pub fn should_invoke_witness_judge(q: &QuotientOutcome) -> bool {
    q.q_ground >= 2 || (q.q_ground == 1 && q.abstains.total() > 0)
}

pub struct PairEquivOutcome {
    pub equivalent: bool,
    pub unknown_or_partial: bool,
    pub varisat_checked: bool,
    pub varisat_disagree: bool,
    pub witness: Option<BTreeMap<String, SmtVal>>,
}

/// Checks semantic equivalence between two `Ground` CIR proposals via pooled Z3 `(Q_+, Q_-)`
/// plus `BoolProjection` + Varisat double-checking on `Equivalent` outcomes.
pub fn check_pair_session(
    a: &CirProposal,
    b: &CirProposal,
    z3: &mut Z3Session,
) -> PairEquivOutcome {
    if a.status != ProposalStatus::Ground || b.status != ProposalStatus::Ground {
        return PairEquivOutcome {
            equivalent: a.status == b.status,
            unknown_or_partial: false,
            varisat_checked: false,
            varisat_disagree: false,
            witness: None,
        };
    }
    let spec = build_diff_smt_spec(a, b);
    let Ok((rep, qp_m, qm_m)) = z3.verify_diff_with_models(
        FrameVersion::v1(1),
        (a.content_digest(), b.content_digest()),
        &spec,
        eval_domain,
        |m| a.eval_spec(m),
        |m| b.eval_spec(m),
    ) else {
        return PairEquivOutcome {
            equivalent: false,
            unknown_or_partial: true,
            varisat_checked: false,
            varisat_disagree: false,
            witness: None,
        };
    };

    if rep.diff_class == DiffClass::Equivalent {
        let proj = BoolProjection::compile(a, b);
        let bool_ok = DifferentialEngine::verify_boolean_diff(
            FrameVersion::v1(1),
            a.content_digest(),
            b.content_digest(),
            &proj.d_circuit,
            &proj.o_circuit,
            &proj.n_circuit,
            None,
        )
        .map(|r| r.diff_class == DiffClass::Equivalent)
        .unwrap_or(false);
        return PairEquivOutcome {
            equivalent: bool_ok,
            unknown_or_partial: !bool_ok,
            varisat_checked: true,
            varisat_disagree: !bool_ok,
            witness: None,
        };
    }

    let is_partial = matches!(
        rep.diff_class,
        DiffClass::Partial {
            newly_admitted: QueryOutcome::Unknown,
            ..
        } | DiffClass::Partial {
            newly_excluded: QueryOutcome::Unknown,
            ..
        }
    );
    let witness = qp_m
        .into_iter()
        .chain(qm_m)
        .find(|u| eval_domain(u) && a.eval_spec(u) != b.eval_spec(u));

    PairEquivOutcome {
        equivalent: false,
        unknown_or_partial: is_partial,
        varisat_checked: false,
        varisat_disagree: false,
        witness,
    }
}

/// Partitions admitted `Ground` drafts of a `menu3` case into semantic equivalence classes
/// and extracts pairwise separating witnesses `u* in D(u)`.
pub fn quotient_menu_case(
    case: &PublicPromptCase,
    raw_drafts: &[X41RawDraft],
    deadline_ms: u64,
    z3: &mut Z3Session,
) -> QuotientOutcome {
    let t0 = Instant::now();
    let mut classes: Vec<QuotientClass> = Vec::new();
    let mut abstains = AbstainVoteSummary::default();
    let mut rejected_count = 0_usize;
    let mut timed_out_any = false;
    let mut malformed_any = false;
    let mut varisat_checked = false;
    let mut z3_varisat_disagree = false;
    let mut z3_unknown_pairs = 0_usize;

    for rd in raw_drafts {
        let adm = &rd.admission;
        if rd.draft.error.is_some()
            || adm.status == AdmissionStatus::RejectedTimeoutOrError
            || adm.total_latency_ms > deadline_ms as f64
        {
            timed_out_any = true;
        }
        if !adm.syntax_valid || adm.status == AdmissionStatus::RejectedSyntax {
            malformed_any = true;
        }

        if adm.admitted
            && let Some(prop) = &adm.parsed_proposal
            && prop.status == ProposalStatus::Ground
        {
            let mut matched_idx = None;
            for (c_idx, cls) in classes.iter().enumerate() {
                let pair = check_pair_session(&cls.representative, prop, z3);
                varisat_checked |= pair.varisat_checked;
                z3_varisat_disagree |= pair.varisat_disagree;
                if pair.unknown_or_partial {
                    z3_unknown_pairs += 1;
                }
                if pair.equivalent {
                    matched_idx = Some(c_idx);
                    break;
                }
            }
            if let Some(c_idx) = matched_idx {
                let cls = &mut classes[c_idx];
                cls.member_indices.push(rd.draft_index);
                cls.vote_count += 1;
                cls.min_draft_idx = cls.min_draft_idx.min(rd.draft_index);
                let comp = ast_complexity(prop);
                if comp < cls.ast_complexity {
                    cls.representative = prop.clone();
                    cls.ast_complexity = comp;
                }
            } else {
                let id = classes.len();
                classes.push(QuotientClass {
                    class_id: id,
                    representative: prop.clone(),
                    member_indices: vec![rd.draft_index],
                    vote_count: 1,
                    min_draft_idx: rd.draft_index,
                    ast_complexity: ast_complexity(prop),
                });
            }
        } else if adm.status == AdmissionStatus::AbstainedByModel
            && let Some(prop) = &adm.parsed_proposal
        {
            match prop.status {
                ProposalStatus::AbstainContradiction => {
                    abstains.contradiction_votes += 1;
                    abstains.first_contradiction_idx.get_or_insert(rd.draft_index);
                }
                ProposalStatus::AbstainAmbiguous => {
                    abstains.ambiguous_votes += 1;
                    abstains.first_ambiguous_idx.get_or_insert(rd.draft_index);
                }
                ProposalStatus::Ground => rejected_count += 1,
            }
        } else {
            rejected_count += 1;
        }
    }

    let mut witnesses = Vec::new();
    for i in 0..classes.len() {
        for j in (i + 1)..classes.len() {
            let pair = check_pair_session(&classes[i].representative, &classes[j].representative, z3);
            varisat_checked |= pair.varisat_checked;
            z3_varisat_disagree |= pair.varisat_disagree;
            if pair.unknown_or_partial {
                z3_unknown_pairs += 1;
            }
            if let Some(u) = pair.witness {
                let eng = render_witness_english(
                    &u,
                    &classes[i].representative,
                    &classes[j].representative,
                );
                witnesses.push(SeparatingWitness {
                    class_a: i,
                    class_b: j,
                    assignment: u,
                    english: eng,
                });
            }
        }
    }

    QuotientOutcome {
        cluster_id: case.cluster_id.clone(),
        q_ground: classes.len(),
        classes,
        witnesses,
        abstains,
        rejected_count,
        timed_out_any,
        malformed_any,
        z3_quotient_ms: t0.elapsed().as_secs_f64() * 1000.0,
        varisat_checked,
        z3_varisat_disagree,
        z3_unknown_pairs,
    }
}
