//! Rust-crate `Split::Train` generators (`X-36..X-45`) and programmatic `X-17`-style
//! 1-bit operator near-miss hard-negative synthesis for `/data/violet/barb-experiences-v0/`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::benchmark::{Stratum, generate_train_v3, system_prompt, user_prompt};
use crate::cir::{CmpOp, DomainVarKind, ProposalStatus, SpecFrameDescriptor};
use crate::flywheel::TrainFlywheelDataset;
use crate::surface_ir::{
    CompactSirProposal, H46aBranch, H46aBranchJoin, H46aProposal, H46aStatus,
    format_canonical_atom, parse_h46a_atom,
};
use crate::x44_study::RetrievalMode;
use crate::x44_study::frames::StudyDomain;
use crate::x44_study::worlds::{X44World, default_authority_policy};
use crate::x45_study::frames_x45::{
    X45Representation, h46a_system_prompt_for_domain, sansio_system_prompt,
};
use crate::x45_study::packet_norm::retrieve_and_normalize_world;
use crate::x45_study::sansio_swe::{parameterized_train_examples, train_sansio_tasks};
use crate::x45_study::worlds_x45::{generate_train_fit128_worlds, generate_train_worlds896};

use super::harvest_audit::{ExperienceRecordV0, sha256_hex};
use super::harvest_exercism::mutate_rust_one_bit;

fn flip_one_bit_cmp(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Lt => CmpOp::Le,
        CmpOp::Le => CmpOp::Lt,
        CmpOp::Gt => CmpOp::Ge,
        CmpOp::Ge => CmpOp::Gt,
        CmpOp::Eq => CmpOp::Ne,
        CmpOp::Ne => CmpOp::Eq,
    }
}

fn flip_branch_join(j: H46aBranchJoin) -> H46aBranchJoin {
    match j {
        H46aBranchJoin::And => H46aBranchJoin::Nand,
        H46aBranchJoin::Nand => H46aBranchJoin::And,
        H46aBranchJoin::Or => H46aBranchJoin::Nor,
        H46aBranchJoin::Nor => H46aBranchJoin::Or,
    }
}

fn synthesize_h46a_near_misses(
    gold: &H46aProposal,
    desc: &SpecFrameDescriptor,
) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    let push_if = |v: &mut Vec<(String, &'static str)>, p: &H46aProposal, k: &'static str| {
        if let Ok(s) = serde_json::to_string(p) {
            v.push((s, k));
        }
    };
    if gold.s != H46aStatus::Sat {
        let mut alt = gold.clone();
        alt.s = match gold.s {
            H46aStatus::Contradiction => H46aStatus::Abstain,
            H46aStatus::Unsat => H46aStatus::Abstain,
            H46aStatus::Abstain => H46aStatus::Contradiction,
            H46aStatus::Sat => H46aStatus::Abstain,
        };
        push_if(&mut out, &alt, "1bit_status_flip");
        return out;
    }

    // 1. 1-bit strict/inclusive or equality comparator flip on first atom.
    let mut cmp_flipped = gold.clone();
    let mut bool_sort_bad: Option<H46aProposal> = None;
    let mut done_cmp = false;
    for (b_idx, br) in cmp_flipped.b.iter_mut().enumerate() {
        for (a_idx, raw_atom) in br.a.iter_mut().enumerate() {
            if let Ok(mut atom) = parse_h46a_atom(raw_atom) {
                let is_bool = desc.var(&atom.var).is_some_and(|v| v.is_bool());
                if is_bool && bool_sort_bad.is_none() {
                    let mut bad = gold.clone();
                    let bad_op = if atom.val == 1 { "<" } else { ">" };
                    bad.b[b_idx].a[a_idx] = format!("{}{}{}", atom.var, bad_op, atom.val);
                    bool_sort_bad = Some(bad);
                }
                if !done_cmp {
                    atom.op = flip_one_bit_cmp(atom.op);
                    *raw_atom = format_canonical_atom(&atom);
                    done_cmp = true;
                }
            }
        }
    }
    if done_cmp {
        push_if(&mut out, &cmp_flipped, "1bit_cmp_op_flip");
    }
    if let Some(bad) = bool_sort_bad {
        push_if(&mut out, &bad, "1bit_bool_sort_violation");
    }

    // 2. 1-bit branch negation flip (`&` <-> `!&`, `|` <-> `!|`).
    if let Some(first_b) = gold.b.first() {
        let mut neg_flipped = gold.clone();
        neg_flipped.b[0] = H46aBranch {
            j: flip_branch_join(first_b.j),
            a: first_b.a.clone(),
        };
        push_if(&mut out, &neg_flipped, "1bit_negation_flip");
    }

    // 3. 1-bit integer threshold delta (+/-1) on first bounded int atom.
    let mut val_flipped = gold.clone();
    'val_loop: for br in &mut val_flipped.b {
        for raw_atom in &mut br.a {
            if let Ok(mut atom) = parse_h46a_atom(raw_atom)
                && let Some(DomainVarKind::BoundedInt { min: lo, max: hi }) =
                    desc.var(&atom.var).map(|v| v.kind)
            {
                let next_val = if atom.val < hi { atom.val + 1 } else { (atom.val - 1).max(lo) };
                if next_val != atom.val {
                    atom.val = next_val;
                    *raw_atom = format_canonical_atom(&atom);
                    push_if(&mut out, &val_flipped, "1bit_threshold_delta");
                    break 'val_loop;
                }
            }
        }
    }

    // 4. False contradiction/unsat flip.
    push_if(&mut out, &H46aProposal::contradiction(), "1bit_false_contradiction");
    out
}

#[allow(clippy::too_many_arguments)]
fn push_h46a_variants(
    out: &mut Vec<ExperienceRecordV0>,
    study_origin: &str,
    prefix: &str,
    cluster_id: &str,
    raw_rule_prose: &str,
    input_text: &str,
    gold: &H46aProposal,
    desc: &SpecFrameDescriptor,
    extra_meta: &[(&str, &str)],
) -> Result<()> {
    let pos = serde_json::to_string(gold)?;
    let verifier_label = match gold.s {
        H46aStatus::Sat => "sat",
        H46aStatus::Unsat => "unsat",
        H46aStatus::Contradiction => "contradiction",
        H46aStatus::Abstain => "abstain",
    };
    let mut meta = BTreeMap::new();
    meta.insert("cluster_id".into(), cluster_id.into());
    meta.insert("raw_rule_prose".into(), raw_rule_prose.into());
    meta.insert("frame_id".into(), desc.frame_id.clone());
    for (k, v) in extra_meta {
        meta.insert((*k).into(), (*v).into());
    }

    let negs = synthesize_h46a_near_misses(gold, desc);
    for (idx, (neg, kind)) in negs.into_iter().enumerate() {
        let mut m = meta.clone();
        m.insert("neg_variant".into(), idx.to_string());
        let p_hash = sha256_hex(input_text.as_bytes());
        let rec_key = format!("{prefix}|{cluster_id}|{kind}|{p_hash}");
        out.push(ExperienceRecordV0 {
            record_id: format!("{prefix}-{}", &sha256_hex(rec_key.as_bytes())[..16]),
            study_origin: study_origin.to_string(),
            modality: "verifier_contrastive_1bit".to_string(),
            split: "train".to_string(),
            prompt_sha256: p_hash,
            input_text: input_text.to_string(),
            positive_transition: pos.clone(),
            negative_transition: Some(neg),
            negative_kind: Some(kind.to_string()),
            verifier_label: verifier_label.to_string(),
            metadata: m,
        });
    }
    Ok(())
}

pub fn harvest_crate_train_corpora(
    data_root: Option<&Path>,
    out: &mut Vec<ExperienceRecordV0>,
) -> Result<()> {
    let access_desc = StudyDomain::AccessControl.descriptor();
    let base_sys = system_prompt();
    for c in generate_train_v3() {
        let pub_c = c.to_public();
        let prompt = format!("{base_sys}\n{}", user_prompt(&pub_c));
        let h46a = H46aProposal::from_core_cir(&c.gold);
        let stratum = c.stratum.as_str();
        let origin = if c.cluster_id.starts_with("x43-") { "X-43" } else { "X-39" };
        push_h46a_variants(
            out,
            origin,
            "cir-h46a",
            &c.cluster_id,
            &c.source_prose,
            &prompt,
            &h46a,
            &access_desc,
            &[("stratum", stratum)],
        )?;
        // Also add raw positive CirProposal representation for legacy compatibility.
        let cir_pos = serde_json::to_string(&c.gold)?;
        let p_hash = sha256_hex(prompt.as_bytes());
        let mut meta = BTreeMap::new();
        meta.insert("cluster_id".into(), c.cluster_id.clone());
        meta.insert("raw_rule_prose".into(), c.source_prose.clone());
        meta.insert("stratum".into(), stratum.into());
        out.push(ExperienceRecordV0 {
            record_id: format!("cir-pos-{}", &sha256_hex(p_hash.as_bytes())[..16]),
            study_origin: origin.into(),
            modality: "formal_spec_cir".into(),
            split: "train".into(),
            prompt_sha256: p_hash,
            input_text: prompt,
            positive_transition: cir_pos,
            negative_transition: None,
            negative_kind: None,
            verifier_label: if matches!(c.stratum, Stratum::ContradictionNegative | Stratum::AmbiguousUnderspecified) {
                "abstain"
            } else {
                "sat"
            }.into(),
            metadata: meta,
        });
    }

    // X-43 Z3+Varisat contrastive flywheel dataset if present on disk.
    if let Some(root) = data_root {
        let fw_path = root.join("x43-runs/train_flywheel_v3.json");
        if fw_path.exists() {
            let text = fs::read_to_string(&fw_path).with_context(|| fw_path.display().to_string())?;
            let ds: TrainFlywheelDataset = serde_json::from_str(&text)?;
            for (idx, cp) in ds.contrastive_pairs.into_iter().enumerate() {
                let p_hash = sha256_hex(cp.user_prompt.as_bytes());
                let rec_key = format!("fwv3|{}|{}|{idx}", cp.cluster_id, cp.negative_kind);
                let mut meta = BTreeMap::new();
                meta.insert("cluster_id".into(), cp.cluster_id);
                meta.insert("violation_code".into(), cp.violation_report.code);
                out.push(ExperienceRecordV0 {
                    record_id: format!("fwv3-{}", &sha256_hex(rec_key.as_bytes())[..16]),
                    study_origin: "X-43".into(),
                    modality: "verifier_contrastive_z3".into(),
                    split: "train".into(),
                    prompt_sha256: p_hash,
                    input_text: cp.user_prompt,
                    positive_transition: cp.target_json,
                    negative_transition: Some(cp.rejected_json),
                    negative_kind: Some(cp.negative_kind),
                    verifier_label: "contrastive_pair".into(),
                    metadata: meta,
                });
            }
        }
    }

    // X-44/X-45 multi-session bitemporal worlds (TrainFit128 + TrainWorlds896).
    let policy = default_authority_policy();
    let worlds: Vec<(X44World, &str)> = generate_train_fit128_worlds()
        .into_iter()
        .map(|w| (w, "X-44_fit128"))
        .chain(generate_train_worlds896().into_iter().map(|w| (w, "X-45_train896")))
        .collect();
    for (w, origin) in worlds {
        let desc = w.domain.descriptor();
        let (_, env_sir) = retrieve_and_normalize_world(&w, RetrievalMode::Hybrid, &policy, X45Representation::CompactSir)?;
        let sys_h46a = h46a_system_prompt_for_domain(w.domain);
        let env_h46a = env_sir.replace("output CompactSirProposal JSON:", "output H46a JSON:");
        let full_h46a_input = format!("{sys_h46a}\n{env_h46a}");
        let h46a = H46aProposal::from_surface_wire(&w.gold_wire);
        let status_lbl = if w.gold_direct_dnf.status == ProposalStatus::Ground { "sat" } else { "abstain" };
        push_h46a_variants(
            out,
            origin,
            "world-h46a",
            &w.cluster_id,
            &w.rule_prose,
            &full_h46a_input,
            &h46a,
            &desc,
            &[("archetype", w.archetype.as_str()), ("domain", w.domain.frame_id())],
        )?;

        let csir = serde_json::to_string(&CompactSirProposal::from_surface_wire(&w.gold_wire))?;
        let p_hash = sha256_hex(env_sir.as_bytes());
        let mut meta = BTreeMap::new();
        meta.insert("cluster_id".into(), w.cluster_id);
        meta.insert("raw_rule_prose".into(), w.rule_prose);
        meta.insert("archetype".into(), w.archetype);
        out.push(ExperienceRecordV0 {
            record_id: format!("world-sir-{}", &sha256_hex(p_hash.as_bytes())[..16]),
            study_origin: origin.into(),
            modality: "formal_spec_compact_sir".into(),
            split: "train".into(),
            prompt_sha256: p_hash,
            input_text: env_sir,
            positive_transition: csir,
            negative_transition: None,
            negative_kind: None,
            verifier_label: status_lbl.into(),
            metadata: meta,
        });
    }

    // X-45 Sans-I/O Train (12 fixed + 256 parameterized, excluding any 5-gram touching holdouts).
    let sio_sys = sansio_system_prompt();
    let excl_5g = super::harvest_audit::holdout_sansio_5grams();
    let mut push_sansio = |prefix: &str, tid: &str, mech: &str, prompt: &str, gold: &str| {
        if super::sansio_bench48::word_5grams(prompt).iter().any(|g| excl_5g.contains(g)) {
            return;
        }
        let input = format!("{sio_sys}\n{prompt}");
        let p_hash = sha256_hex(input.as_bytes());
        let mut meta = BTreeMap::new();
        meta.insert("task_id".into(), tid.into());
        meta.insert("mechanism".into(), mech.into());
        meta.insert("raw_rule_prose".into(), prompt.into());
        let neg = mutate_rust_one_bit(gold);
        out.push(ExperienceRecordV0 {
            record_id: format!("{prefix}-{}", &sha256_hex(p_hash.as_bytes())[..16]),
            study_origin: "X-45".into(),
            modality: "sansio_rust".into(),
            split: "train".into(),
            prompt_sha256: p_hash,
            input_text: input,
            positive_transition: gold.into(),
            negative_transition: neg.as_ref().map(|(n, _)| n.clone()),
            negative_kind: neg.map(|(_, k)| k.into()),
            verifier_label: "pass_rustc".into(),
            metadata: meta,
        });
    };
    for t in train_sansio_tasks() {
        push_sansio("sio-tr", t.task_id, t.mechanism, t.user_prompt, t.gold_fn);
    }
    for (tid, mech, prompt, gold) in parameterized_train_examples(256) {
        push_sansio("sio-pt", &tid, &mech, &prompt, &gold);
    }
    Ok(())
}
