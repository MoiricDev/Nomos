//! Post-quotient selection arms (`Vote`, `LexCoverage`, `WitnessJudge`) and
//! uniform single-draft conversion for Study X-41.
#![forbid(unsafe_code)]

use std::cmp::Reverse;

use serde::{Deserialize, Serialize};

use crate::admission::AdmissionStatus;
use crate::benchmark::PublicPromptCase;
use crate::cir::CirProposal;
use crate::x41::backtrans::lexical_coverage_score;
use crate::x41::quotient::{QuotientClass, QuotientOutcome, should_invoke_witness_judge};
use crate::x41::types::{X41MenuCaseRecord, X41SingleCaseRecord};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SelectorKind {
    Vote,
    LexCoverage,
    WitnessJudge,
}

impl SelectorKind {
    pub fn arm_id(self) -> &'static str {
        match self {
            Self::Vote => "menu3_vote",
            Self::LexCoverage => "menu3_lexcov",
            Self::WitnessJudge => "menu3_witness_judge",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrozenSelection {
    pub cluster_id: String,
    pub selector_label: String,
    pub syntax_valid: bool,
    pub admitted: bool,
    pub status: AdmissionStatus,
    pub proposal: Option<CirProposal>,
    pub selected_class_id: Option<usize>,
    pub timed_out: bool,
    pub total_latency_ms: f64,
    pub detail: String,
}

#[derive(Deserialize)]
struct JudgeChoicePayload {
    choice: String,
}

struct SelCtx<'a> {
    cluster_id: &'a str,
    label: &'a str,
    lat: f64,
}

impl<'a> SelCtx<'a> {
    #[allow(clippy::too_many_arguments)]
    fn build(
        &self,
        syntax_valid: bool,
        admitted: bool,
        status: AdmissionStatus,
        proposal: Option<CirProposal>,
        selected_class_id: Option<usize>,
        timed_out: bool,
        detail: String,
    ) -> FrozenSelection {
        FrozenSelection {
            cluster_id: self.cluster_id.to_string(),
            selector_label: self.label.to_string(),
            syntax_valid,
            admitted,
            status,
            proposal,
            selected_class_id,
            timed_out,
            total_latency_ms: self.lat,
            detail,
        }
    }

    fn timeout(&self, detail: String) -> FrozenSelection {
        self.build(false, false, AdmissionStatus::RejectedTimeoutOrError, None, None, true, detail)
    }

    fn syntax_err(&self, detail: String) -> FrozenSelection {
        self.build(false, false, AdmissionStatus::RejectedSyntax, None, None, false, detail)
    }

    fn admit_class(&self, cls: &QuotientClass, detail: String) -> FrozenSelection {
        self.build(
            true,
            true,
            AdmissionStatus::Admitted,
            Some(cls.representative.clone()),
            Some(cls.class_id),
            false,
            detail,
        )
    }

    fn abstain(&self, prop: CirProposal, detail: String) -> FrozenSelection {
        self.build(true, false, AdmissionStatus::AbstainedByModel, Some(prop), None, false, detail)
    }
}

/// Parses `{"choice": "..."}` cleanly from raw LLM output (strict or extracted).
pub fn parse_judge_choice(raw: &str) -> Option<String> {
    if let Ok(v) = serde_json::from_str::<JudgeChoicePayload>(raw.trim()) {
        return Some(v.choice);
    }
    if let (Some(l), Some(r)) = (raw.find('{'), raw.rfind('}'))
        && l < r
        && let Ok(v) = serde_json::from_str::<JudgeChoicePayload>(&raw[l..=r])
    {
        return Some(v.choice);
    }
    None
}

/// Converts any frozen single-draft record into a `FrozenSelection` with strict deadline check.
pub fn single_record_to_selection(
    rec: &X41SingleCaseRecord,
    selector_label: &str,
    deadline_ms: u64,
) -> FrozenSelection {
    let lat = rec.admission.total_latency_ms.max(rec.draft.latency_ms);
    let ctx = SelCtx { cluster_id: &rec.cluster_id, label: selector_label, lat };
    if rec.draft.error.is_some()
        || rec.admission.status == AdmissionStatus::RejectedTimeoutOrError
        || lat > deadline_ms as f64
    {
        return ctx.timeout(format!("timeout/error or latency {lat:.1}ms > {deadline_ms}ms"));
    }
    ctx.build(
        rec.admission.syntax_valid,
        rec.admission.admitted,
        rec.admission.status.clone(),
        rec.admission.parsed_proposal.clone(),
        None,
        false,
        rec.admission.detail.clone(),
    )
}

fn dominant_abstain_proposal(q: &QuotientOutcome) -> Option<(usize, usize, CirProposal, &'static str)> {
    let ab = &q.abstains;
    if ab.total() == 0 {
        return None;
    }
    let c_key = ab.first_contradiction_idx.map(|i| (ab.contradiction_votes, Reverse(i)));
    let a_key = ab.first_ambiguous_idx.map(|i| (ab.ambiguous_votes, Reverse(i)));
    if c_key >= a_key {
        Some((
            ab.contradiction_votes,
            ab.first_contradiction_idx.unwrap_or(usize::MAX),
            CirProposal::abstain_contradiction(),
            "AbstainContradiction",
        ))
    } else {
        Some((
            ab.ambiguous_votes,
            ab.first_ambiguous_idx.unwrap_or(usize::MAX),
            CirProposal::abstain_ambiguous(),
            "AbstainAmbiguous",
        ))
    }
}

fn select_abstain_or_reject(rec: &X41MenuCaseRecord, q: &QuotientOutcome, ctx: &SelCtx<'_>) -> FrozenSelection {
    if let Some((_, _, prop, tag)) = dominant_abstain_proposal(q) {
        return ctx.abstain(
            prop,
            format!("selected model {tag} (contra={}, ambig={})", q.abstains.contradiction_votes, q.abstains.ambiguous_votes),
        );
    }
    if q.timed_out_any {
        return ctx.timeout("partial draft timeout prevented fallback verifier pass".to_string());
    }
    if let Some(d) = rec.drafts.iter().find(|d| d.admission.syntax_valid) {
        return ctx.build(
            true,
            false,
            d.admission.status.clone(),
            d.admission.parsed_proposal.clone(),
            None,
            false,
            format!("all drafts rejected; preserved draft {}: {}", d.draft_index, d.admission.detail),
        );
    }
    ctx.syntax_err(rec.drafts[0].admission.detail.clone())
}

fn pick_judge_selection(rec: &X41MenuCaseRecord, q: &QuotientOutcome, ctx: &SelCtx<'_>) -> FrozenSelection {
    let Some(judge) = &rec.judge else {
        return ctx.syntax_err("Missing witness judge reply on divergent quotient".to_string());
    };
    let choice = judge
        .parsed_choice
        .clone()
        .or_else(|| parse_judge_choice(&judge.raw_output));
    match choice.as_deref() {
        Some("ABSTAIN_CONTRADICTION") => {
            ctx.abstain(CirProposal::abstain_contradiction(), "WitnessJudge selected ABSTAIN_CONTRADICTION".to_string())
        }
        Some("ABSTAIN_AMBIGUOUS") => {
            ctx.abstain(CirProposal::abstain_ambiguous(), "WitnessJudge selected ABSTAIN_AMBIGUOUS".to_string())
        }
        Some(tag) if tag.starts_with("CANDIDATE_") => {
            if let Ok(idx) = tag["CANDIDATE_".len()..].parse::<usize>()
                && let Some(&class_id) = judge.candidate_order.get(idx)
                && let Some(cls) = q.classes.iter().find(|c| c.class_id == class_id)
            {
                return ctx.admit_class(cls, format!("WitnessJudge selected class {class_id} via {tag}"));
            }
            ctx.syntax_err(format!("WitnessJudge emitted out-of-range tag {tag}"))
        }
        _ => ctx.syntax_err("WitnessJudge emitted malformed JSON choice".to_string()),
    }
}

/// Applies the requested X-41 post-quotient selector cleanly to a frozen `menu3` record.
pub fn select_from_quotient(
    case: &PublicPromptCase,
    rec: &X41MenuCaseRecord,
    selector: SelectorKind,
    deadline_ms: u64,
) -> FrozenSelection {
    let judge_lat = if selector == SelectorKind::WitnessJudge {
        rec.judge.as_ref().map_or(0.0, |j| if j.called { j.latency_ms } else { 0.0 })
    } else {
        0.0
    };
    let lat = rec.menu_wall_ms + judge_lat;
    let ctx = SelCtx { cluster_id: &rec.cluster_id, label: selector.arm_id(), lat };

    let all_errored = rec.drafts.is_empty()
        || rec.drafts.iter().all(|d| {
            d.draft.error.is_some() || d.admission.status == AdmissionStatus::RejectedTimeoutOrError
        });
    let judge_errored = selector == SelectorKind::WitnessJudge
        && rec.judge.as_ref().is_some_and(|j| j.called && j.error.is_some());
    if all_errored || judge_errored || lat > deadline_ms as f64 {
        return ctx.timeout(format!("timeout/error or latency {lat:.1}ms > {deadline_ms}ms"));
    }

    let q = &rec.quotient;
    if q.q_ground == 0 {
        return select_abstain_or_reject(rec, q, &ctx);
    }

    match selector {
        SelectorKind::Vote => {
            let best_cls = q
                .classes
                .iter()
                .max_by_key(|c| (c.vote_count, Reverse(c.min_draft_idx), Reverse(c.ast_complexity)))
                .expect("q_ground > 0");
            if let Some((avotes, aidx, aprop, aname)) = dominant_abstain_proposal(q)
                && (avotes, Reverse(aidx)) > (best_cls.vote_count, Reverse(best_cls.min_draft_idx))
            {
                return ctx.abstain(aprop, format!("Vote selected {aname} ({avotes} votes) over ground ({})", best_cls.vote_count));
            }
            ctx.admit_class(best_cls, format!("Vote selected class {} ({} votes)", best_cls.class_id, best_cls.vote_count))
        }
        SelectorKind::LexCoverage => {
            let best_cls = q
                .classes
                .iter()
                .max_by_key(|c| {
                    (
                        lexical_coverage_score(case, &c.representative),
                        c.vote_count,
                        Reverse(c.ast_complexity),
                        Reverse(c.min_draft_idx),
                    )
                })
                .expect("q_ground > 0");
            let max_g_votes = q.classes.iter().map(|c| c.vote_count).max().unwrap_or(0);
            let ab_total = q.abstains.total();
            let ab_min_idx = q.abstains.min_draft_idx().unwrap_or(usize::MAX);
            if let Some((_, _, aprop, aname)) = dominant_abstain_proposal(q)
                && (ab_total, Reverse(ab_min_idx)) > (max_g_votes, Reverse(best_cls.min_draft_idx))
            {
                return ctx.abstain(aprop, format!("LexCoverage preserved {aname} (total_abstain={ab_total} vs max_g={max_g_votes})"));
            }
            let lscore = lexical_coverage_score(case, &best_cls.representative);
            ctx.admit_class(best_cls, format!("LexCoverage selected class {} (score={lscore}, votes={})", best_cls.class_id, best_cls.vote_count))
        }
        SelectorKind::WitnessJudge => {
            if !should_invoke_witness_judge(q) {
                return ctx.admit_class(&q.classes[0], "Singleton ground equivalence class (0 judge calls)".to_string());
            }
            pick_judge_selection(rec, q, &ctx)
        }
    }
}
