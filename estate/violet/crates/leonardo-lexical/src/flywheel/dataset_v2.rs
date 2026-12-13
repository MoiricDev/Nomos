//! Study X-39 strictly disjoint `Split::Train` v2 (`N = 1,024`) Contrastive Flywheel dataset synthesis
//! with calibrated canonical anti-over-abstention hard negatives.

use std::collections::{BTreeMap, BTreeSet};

use leonardo_verify::z3_adapter::Z3Adapter;

use crate::admission::AdmissionStatus;
use crate::b0_lexical::run_b0_case;
use crate::benchmark::{
    BenchmarkCluster, PublicPromptCase, Split, Stratum, generate_split, generate_train_v2,
    system_prompt, user_prompt,
};
use crate::cir::{CirAtom, CirProposal, CmpOp, VarName, cir_json_schema};
use crate::eval::check_semantic_equivalence;

use super::dataset::{
    FlywheelAcceptExample, FlywheelContrastivePair, OverlapAudit, TrainFlywheelDataset,
};
use super::{format_repair_prompt, gate_check_proposal};

fn flip_boundary_op(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Lt => CmpOp::Le,
        CmpOp::Le => CmpOp::Lt,
        CmpOp::Gt => CmpOp::Ge,
        CmpOp::Ge => CmpOp::Gt,
        CmpOp::Eq => CmpOp::Ne,
        CmpOp::Ne => CmpOp::Eq,
    }
}

pub(super) fn synthesize_v2_hard_negatives(
    c: &BenchmarkCluster,
    pub_c: &PublicPromptCase,
) -> Vec<(&'static str, String)> {
    let mut cands: Vec<(&'static str, String)> = Vec::new();
    match c.stratum {
        Stratum::BoundaryStrictInclusive
        | Stratum::ConditionalPrecondition
        | Stratum::EquivalentRewrite => {
            // 1. Canonical empty abstentions: directly penalize OOD over-abstention on valid rules!
            if let Ok(s) = serde_json::to_string(&CirProposal::abstain_ambiguous()) {
                cands.push(("false_abstain_ambiguous", s));
            }
            if let Ok(s) = serde_json::to_string(&CirProposal::abstain_contradiction()) {
                cands.push(("false_abstain_contradiction", s));
            }
            // 2. Vacuous P => P duplication (triggers live Z3+Varisat non-vacuity ViolationReport).
            if let Some(first_clause) = c.gold.rule_dnf.first()
                && !first_clause.is_empty()
            {
                let mut pre = c.gold.precondition.clone();
                pre.extend(first_clause.iter().copied());
                let vac = CirProposal::ground(pre, c.gold.rule_dnf.clone());
                if let Ok(s) = serde_json::to_string(&vac) {
                    cands.push(("vacuous_duplicate_precondition", s));
                }
            }
            // 3. Strict vs inclusive boundary swap.
            let mut swapped = c.gold.clone();
            let mut did_swap = false;
            for clause in &mut swapped.rule_dnf {
                for a in clause.iter_mut() {
                    if !a.var.is_bool() && !did_swap {
                        a.op = flip_boundary_op(a.op);
                        did_swap = true;
                    }
                }
            }
            if did_swap && let Ok(s) = serde_json::to_string(&swapped) {
                cands.push(("boundary_strict_inclusive_swap", s));
            }
            // 4. Dropped or inverted precondition / negation / connective error.
            if !c.gold.precondition.is_empty() {
                let dropped = CirProposal::ground(vec![], c.gold.rule_dnf.clone());
                if let Ok(s) = serde_json::to_string(&dropped) {
                    cands.push(("dropped_precondition", s));
                }
                if c.gold.rule_dnf.len() == 1 {
                    let swapped_io = CirProposal::ground(
                        c.gold.rule_dnf[0].clone(),
                        vec![c.gold.precondition.clone()],
                    );
                    if let Ok(s) = serde_json::to_string(&swapped_io) {
                        cands.push(("swapped_guard_obligation", s));
                    }
                }
            } else {
                let mut inv = c.gold.clone();
                if let Some(a) = inv.rule_dnf.get_mut(0).and_then(|cl| cl.get_mut(0)) {
                    *a = a.negate();
                    if let Ok(s) = serde_json::to_string(&inv) {
                        cands.push(("missing_negation_inversion", s));
                    }
                }
                if c.gold.rule_dnf.len() == 2
                    && c.gold.rule_dnf[0].len() == 1
                    && c.gold.rule_dnf[1].len() == 1
                {
                    let conj = CirProposal::ground(
                        vec![],
                        vec![vec![c.gold.rule_dnf[0][0], c.gold.rule_dnf[1][0]]],
                    );
                    if let Ok(s) = serde_json::to_string(&conj) {
                        cands.push(("or_to_and_connective_error", s));
                    }
                }
            }
            // 5. Real B0-lexical error (when semantically non-equivalent).
            let b0 = run_b0_case(pub_c);
            cands.push(("b0_lexical_error", b0.raw_output));
        }
        Stratum::ContradictionNegative => {
            let naive_unsat = CirProposal::ground(
                vec![
                    CirAtom::new(VarName::LoadPct, CmpOp::Gt, 86),
                    CirAtom::new(VarName::LoadPct, CmpOp::Le, 35),
                ],
                vec![vec![CirAtom::bool_is(VarName::Mfa, true)]],
            );
            if let Ok(s) = serde_json::to_string(&naive_unsat) {
                cands.push(("naive_unsat_premise_on_contradiction", s));
            }
            let naive_ground =
                CirProposal::ground(vec![], vec![vec![CirAtom::bool_is(VarName::Mfa, true)]]);
            if let Ok(s) = serde_json::to_string(&naive_ground) {
                cands.push(("naive_ground_on_contradiction", s));
            }
            if let Ok(s) = serde_json::to_string(&CirProposal::abstain_ambiguous()) {
                cands.push(("wrong_abstention_type_ambig_on_contra", s));
            }
        }
        Stratum::AmbiguousUnderspecified => {
            if let Some((p1, _)) = &c.ambiguity_pair {
                if let Ok(s) = serde_json::to_string(p1) {
                    cands.push(("naive_disambig_on_scope_ambiguity", s));
                }
            } else {
                let hall = CirProposal::ground(
                    vec![],
                    vec![vec![
                        CirAtom::new(VarName::RiskScore, CmpOp::Le, 50),
                        CirAtom::new(VarName::RoleLevel, CmpOp::Ge, 3),
                    ]],
                );
                if let Ok(s) = serde_json::to_string(&hall) {
                    cands.push(("hallucinated_threshold_on_vague", s));
                }
            }
            if let Ok(s) = serde_json::to_string(&CirProposal::abstain_contradiction()) {
                cands.push(("wrong_abstention_type_contra_on_ambig", s));
            }
        }
    }
    cands
}

/// Build the Study X-39 paraphrase-diverse `Split::Train` v2 (`N = 1,024`) Contrastive Flywheel dataset.
pub fn build_train_flywheel_v2(z3: &Z3Adapter) -> Result<TrainFlywheelDataset, String> {
    let train = generate_train_v2();
    let dev = generate_split(Split::Dev);
    let confirm = generate_split(Split::Confirm);

    let dev_ids: BTreeSet<&str> = dev.iter().map(|c| c.cluster_id.as_str()).collect();
    let conf_ids: BTreeSet<&str> = confirm.iter().map(|c| c.cluster_id.as_str()).collect();
    let dev_prose: BTreeSet<&str> = dev.iter().map(|c| c.source_prose.as_str()).collect();
    let conf_prose: BTreeSet<&str> = confirm.iter().map(|c| c.source_prose.as_str()).collect();

    let mut train_prose = BTreeSet::new();
    let (mut id_ov_dev, mut id_ov_conf, mut pr_ov_dev, mut pr_ov_conf) = (0, 0, 0, 0);
    for c in &train {
        train_prose.insert(c.source_prose.as_str());
        if dev_ids.contains(c.cluster_id.as_str()) { id_ov_dev += 1; }
        if conf_ids.contains(c.cluster_id.as_str()) { id_ov_conf += 1; }
        if dev_prose.contains(c.source_prose.as_str()) { pr_ov_dev += 1; }
        if conf_prose.contains(c.source_prose.as_str()) { pr_ov_conf += 1; }
    }
    let overlap_audit = OverlapAudit {
        train_count: train.len(),
        unique_train_prose: train_prose.len(),
        id_overlap_dev: id_ov_dev,
        id_overlap_confirm: id_ov_conf,
        prose_overlap_dev: pr_ov_dev,
        prose_overlap_confirm: pr_ov_conf,
    };
    if train.len() != 1024
        || train_prose.len() != 1024
        || id_ov_dev > 0
        || id_ov_conf > 0
        || pr_ov_dev > 0
        || pr_ov_conf > 0
    {
        return Err(format!("train v2 overlap/uniqueness check failed: {overlap_audit:?}"));
    }

    let mut stratum_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut accept_examples = Vec::with_capacity(train.len());
    let mut contrastive_pairs = Vec::new();

    for c in &train {
        *stratum_counts.entry(c.stratum.as_str().to_string()).or_insert(0) += 1;
        let pub_c = c.to_public();
        let up = user_prompt(&pub_c);
        let target_json = serde_json::to_string(&c.gold).map_err(|e| e.to_string())?;
        let gold_rep = gate_check_proposal(&pub_c, &target_json, "flywheel-v2-gold", "constrained", 0.0, z3);
        if c.stratum.is_groundable() && !gold_rep.admitted {
            return Err(format!(
                "live Witness gate rejected train v2 gold {} ({:?}): {} | prose={}",
                c.cluster_id, c.stratum, gold_rep.detail, c.source_prose
            ));
        }
        accept_examples.push(FlywheelAcceptExample {
            cluster_id: c.cluster_id.clone(),
            stratum: c.stratum,
            domain_context: c.domain_context.clone(),
            source_prose: c.source_prose.clone(),
            user_prompt: up.clone(),
            target_json: target_json.clone(),
            gate_verified: if c.stratum.is_groundable() {
                gold_rep.admitted
            } else {
                gold_rep.status == AdmissionStatus::AbstainedByModel
            },
        });

        let mut seen_neg = BTreeSet::new();
        for (kind, neg_json) in synthesize_v2_hard_negatives(c, &pub_c) {
            if neg_json == target_json || !seen_neg.insert(neg_json.clone()) {
                continue;
            }
            let rep = gate_check_proposal(&pub_c, &neg_json, "flywheel-v2-neg", "constrained", 0.0, z3);
            if c.stratum.is_groundable()
                && rep.admitted
                && let Some(p) = &rep.parsed_proposal
            {
                let (eq, _) = check_semantic_equivalence(&c.gold, p, z3);
                if eq {
                    continue;
                }
            }
            let is_gate_repair = !rep.admitted && rep.status != AdmissionStatus::AbstainedByModel;
            let repair_user_prompt = if is_gate_repair {
                Some(format_repair_prompt(&neg_json, &rep))
            } else {
                None
            };
            contrastive_pairs.push(FlywheelContrastivePair {
                cluster_id: c.cluster_id.clone(),
                stratum: c.stratum,
                negative_kind: kind.to_string(),
                user_prompt: up.clone(),
                rejected_json: neg_json,
                target_json: target_json.clone(),
                violation_report: rep,
                is_gate_repair,
                repair_user_prompt,
            });
        }
    }

    Ok(TrainFlywheelDataset {
        schema: "violet-x39-train-flywheel-v2".into(),
        split: Split::Train,
        system_prompt: system_prompt().into(),
        cir_json_schema: cir_json_schema(),
        overlap_audit,
        stratum_counts,
        accept_examples,
        contrastive_pairs,
    })
}
