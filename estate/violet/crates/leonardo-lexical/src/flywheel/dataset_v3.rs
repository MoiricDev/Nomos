//! Study X-43 `Split::Train` v3 (`N = 1,536`) Contrastive + Compositional Flywheel exporter
//! with strict 4-split (`Dev`, `Confirm`, `X41Dev`, `X41Confirm`) zero-overlap auditing.

use std::collections::{BTreeMap, BTreeSet};

use leonardo_verify::z3_adapter::Z3Adapter;

use crate::admission::AdmissionStatus;
use crate::benchmark::{
    Split, generate_split, generate_train_v3, system_prompt, user_prompt,
};
use crate::cir::cir_json_schema;
use crate::eval::check_semantic_equivalence;

use super::dataset::{
    FlywheelAcceptExample, FlywheelContrastivePair, OverlapAudit, TrainFlywheelDataset,
};
use super::dataset_v2::synthesize_v2_hard_negatives;
use super::{format_repair_prompt, gate_check_proposal};

/// Build Study X-43 `Split::Train` v3 (`N = 1,536`) verifying 0 ID/prose overlap across ALL 4 eval splits.
pub fn build_train_flywheel_v3(z3: &Z3Adapter) -> Result<TrainFlywheelDataset, String> {
    let train = generate_train_v3();
    let dev_all: Vec<_> = generate_split(Split::Dev)
        .into_iter()
        .chain(generate_split(Split::X41Dev))
        .collect();
    let conf_all: Vec<_> = generate_split(Split::Confirm)
        .into_iter()
        .chain(generate_split(Split::X41Confirm))
        .collect();

    let dev_ids: BTreeSet<&str> = dev_all.iter().map(|c| c.cluster_id.as_str()).collect();
    let conf_ids: BTreeSet<&str> = conf_all.iter().map(|c| c.cluster_id.as_str()).collect();
    let dev_prose: BTreeSet<&str> = dev_all.iter().map(|c| c.source_prose.as_str()).collect();
    let conf_prose: BTreeSet<&str> = conf_all.iter().map(|c| c.source_prose.as_str()).collect();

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
    if train.len() != 1536 || id_ov_dev > 0 || id_ov_conf > 0 || pr_ov_dev > 0 || pr_ov_conf > 0 {
        return Err(format!("train v3 overlap audit failed: {overlap_audit:?}"));
    }

    let mut stratum_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut accept_examples = Vec::with_capacity(train.len());
    let mut contrastive_pairs = Vec::new();

    for c in &train {
        *stratum_counts.entry(c.stratum.as_str().to_string()).or_insert(0) += 1;
        let pub_c = c.to_public();
        let up = user_prompt(&pub_c);
        let target_json = serde_json::to_string(&c.gold).map_err(|e| e.to_string())?;
        let gold_rep = gate_check_proposal(&pub_c, &target_json, "flywheel-v3-gold", "constrained", 0.0, z3);
        if c.stratum.is_groundable() && !gold_rep.admitted {
            return Err(format!(
                "live Witness gate rejected train v3 gold {} ({:?}): {} | prose={}",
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
            let rep = gate_check_proposal(&pub_c, &neg_json, "flywheel-v3-neg", "constrained", 0.0, z3);
            if c.stratum.is_groundable()
                && rep.admitted
                && let Some(p) = &rep.parsed_proposal
            {
                let (eq, _) = check_semantic_equivalence(&c.gold, p, z3);
                if eq { continue; }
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
        schema: "violet-x43-train-flywheel-v3".into(),
        split: Split::Train,
        system_prompt: system_prompt().into(),
        cir_json_schema: cir_json_schema(),
        overlap_audit,
        stratum_counts,
        accept_examples,
        contrastive_pairs,
    })
}
