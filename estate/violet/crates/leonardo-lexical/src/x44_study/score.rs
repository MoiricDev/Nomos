//! Study X-44 joint binary root scorer (`score-x44-study`) across `calib`, `confirm256`,
//! and `legacy-confirm`: `SurfaceWireProposal` lowering (tracking `out_of_contract_dnf_overflow`),
//! Witness Z3+Varisat + `TwoClockStore`, 6 prospective paired contrasts with simultaneous
//! Clopper-Pearson `1 - 0.05/12` bounds, promotion gates, `p95` latency, and shadow `F-185`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result};
use leonardo_core::{DiffClass, FrameVersion};
use leonardo_verify::bitemporal::{engine::TwoClockStore, types::AdmissionOutcome};
use leonardo_verify::{ceremony::DifferentialEngine, z3_adapter::SmtVal, z3_pool::Z3Session};
use serde::Deserialize;

use crate::admission::{AdmissionMode, admit_draft_session};
use crate::b0_lexical::FrozenDraft;
use crate::benchmark::{Split, generate_split};
use crate::cir::{DescriptorBoolProjection, DescriptorProposal, ProposalStatus, SpecFrameDescriptor};
use crate::surface_ir::{LowerOutcome, lower_to_core_cir, parse_surface_wire_proposal};
use crate::x41::{eval::score_selection_against_cluster, selector::FrozenSelection};
use crate::x44_bridge::{AdapterError, AsOfEvidencePacket};

use super::frames::{StudyDomain, StudyRepresentation, extract_balanced_json, parse_direct_dnf_for_descriptor};
use super::retrieval::RetrievalMode;
pub use super::stats::{
    X44ArmEvalSummary, X44NominationDoc, X44PromotionGate, X44ScoreSplit, X44ShadowF185Summary,
    X44StudyReport,
};
use super::stats::{evaluate_paired_contrast, p95_latency_ms};
use super::worlds::{T_HIST, T_POST, T_WITHDRAW, X44World, default_authority_policy, generate_calib32_worlds, generate_confirm256_worlds};

pub const X44_STUDY_ARMS: [(&str, StudyRepresentation); 3] = [
    ("theta0-sft1", StudyRepresentation::DirectDnf),
    ("x44-direct-dnf", StudyRepresentation::DirectDnf),
    ("x44-surface-ir", StudyRepresentation::SurfaceIr),
];

#[derive(Deserialize)]
struct DraftsDoc { drafts: Vec<FrozenDraft> }

struct ArmScored {
    summary: X44ArmEvalSummary,
    outcomes: Vec<bool>,
    proposals: Vec<Option<DescriptorProposal>>,
    admitted: Vec<bool>,
}

fn load_drafts_map(path: &Path) -> Result<BTreeMap<String, FrozenDraft>> {
    let doc: DraftsDoc = serde_json::from_slice(&fs::read(path).with_context(|| format!("read {}", path.display()))?)?;
    Ok(doc.drafts.into_iter().map(|d| (d.cluster_id.clone(), d)).collect())
}

fn decode_candidate(draft: &FrozenDraft, repr: StudyRepresentation, desc: &SpecFrameDescriptor) -> (Option<DescriptorProposal>, bool, bool) {
    let allow_ext = draft.decoding_mode == "free";
    match repr {
        StudyRepresentation::DirectDnf => (parse_direct_dnf_for_descriptor(&draft.raw_output, desc, allow_ext).ok(), false, false),
        StudyRepresentation::SurfaceIr => {
            let wire = parse_surface_wire_proposal(&draft.raw_output).or_else(|_| {
                if allow_ext {
                    extract_balanced_json(draft.raw_output.trim()).ok_or_else(|| "no json".into()).and_then(parse_surface_wire_proposal)
                } else { Err("strict parse failed".into()) }
            });
            let Ok(w) = wire else { return (None, false, false); };
            let Ok(sir) = w.to_surface_ir(desc) else { return (None, false, true); };
            match lower_to_core_cir(&sir, desc) {
                LowerOutcome::Lowered(l) => (Some(l.descriptor_proposal), false, false),
                LowerOutcome::OutOfContractDnfOverflow { .. } => (None, true, false),
                _ => (None, false, true),
            }
        }
    }
}

fn witness_admit_descriptor(dp: &DescriptorProposal, desc: &SpecFrameDescriptor, z3: &mut Z3Session) -> bool {
    if dp.status != ProposalStatus::Ground { return false; }
    let pre_smt = if dp.precondition.is_empty() {
        "true".into()
    } else {
        let Ok(parts) = dp.precondition.iter().map(|a| a.to_smt2(desc)).collect::<Result<Vec<_>, _>>() else { return false; };
        if parts.len() == 1 { parts[0].clone() } else { format!("(and {})", parts.join(" ")) }
    };
    let rule_dp = DescriptorProposal { status: ProposalStatus::Ground, frame_digest: dp.frame_digest.clone(), precondition: vec![], rule_dnf: dp.rule_dnf.clone() };
    let Ok(rule_smt) = rule_dp.spec_smt2(desc) else { return false; };
    if !(z3.check_reachable(&pre_smt).unwrap_or(false)
        && z3.check_reachable(&format!("(and {pre_smt} {rule_smt})")).unwrap_or(false)
        && z3.check_reachable(&format!("(and {pre_smt} (not {rule_smt}))")).unwrap_or(false))
    { return false; }
    let Ok(proj) = DescriptorBoolProjection::compile(desc, dp, dp) else { return false; };
    let dig = desc.digest();
    DifferentialEngine::verify_boolean_diff(FrameVersion::v1(1), dig, dig, &proj.d_circuit, &proj.o_circuit, &proj.n_circuit, None)
        .is_ok_and(|r| r.non_vacuous && r.diff_class == DiffClass::Equivalent)
}

fn check_world_bitemporal(w: &X44World, desc: &SpecFrameDescriptor) -> Result<(bool, Option<BTreeMap<String, SmtVal>>)> {
    let mut store = TwoClockStore::open_in_memory()?;
    let policy = default_authority_policy();
    let (mut imag, mut unauth) = (false, false);
    for ev in &w.events {
        let o = store.apply_event(ev, &policy)?;
        imag |= o == AdmissionOutcome::QuarantinedImagined;
        unauth |= o == AdmissionOutcome::QuarantinedUnauthorized;
    }
    let hist = AsOfEvidencePacket::from_two_clock_store(desc, &store, &w.subject, T_HIST, T_HIST, None)?;
    let post = AsOfEvidencePacket::from_two_clock_store(desc, &store, &w.subject, T_POST, T_POST, None)?;
    let with = AsOfEvidencePacket::from_two_clock_store(desc, &store, &w.subject, T_WITHDRAW, T_WITHDRAW, None)?;
    let ok = imag && unauth
        && hist.values.get(&w.corrected_var) == Some(&SmtVal::Int(w.v_old))
        && post.values.get(&w.corrected_var) == Some(&SmtVal::Int(w.v_new))
        && matches!(with.to_valuation(desc), Err(AdapterError::MissingVariables(_)));
    Ok((ok, post.to_valuation(desc).ok()))
}

fn score_world_arm(
    arm_key: &str, repr: StudyRepresentation, drafts_path: &Path, worlds: &[X44World],
    deadline_ms: u64, z3_by_dom: &mut BTreeMap<StudyDomain, Z3Session>,
) -> Result<ArmScored> {
    let by_id = load_drafts_map(drafts_path)?;
    let (mut ok_n, mut wrong_adm, mut ctrl_fail, mut syn_err, mut dnf_ovf, mut ooc_oth, mut timeouts) = (0, 0, 0, 0, 0, 0, 0);
    let (mut outcomes, mut proposals, mut admitted_v, mut lats) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for w in worlds {
        let (desc, draft) = (w.domain.descriptor(), by_id.get(&w.cluster_id).with_context(|| format!("{arm_key} missing {}", w.cluster_id))?);
        let t0 = Instant::now();
        let (cand_opt, is_ovf, is_ooc) = if draft.error.is_some() { (None, false, false) } else { decode_candidate(draft, repr, &desc) };
        dnf_ovf += usize::from(is_ovf); ooc_oth += usize::from(is_ooc);
        if draft.error.is_none() && cand_opt.is_none() && !is_ovf && !is_ooc { syn_err += 1; }
        let z3 = z3_by_dom.get_mut(&w.domain).expect("z3");
        let adm = cand_opt.as_ref().is_some_and(|dp| witness_admit_descriptor(dp, &desc, z3));
        let tot_ms = draft.latency_ms + t0.elapsed().as_secs_f64() * 1000.0;
        let timed_out = draft.error.is_some() || tot_ms > deadline_ms as f64;
        timeouts += usize::from(timed_out); lats.push(tot_ms);
        let (bt_ok, val_post) = check_world_bitemporal(w, &desc)?;
        let eff_adm = adm && !timed_out;
        let joint_ok = if w.kind.expects_ground() {
            if eff_adm {
                let dp = cand_opt.as_ref().expect("admitted");
                let equiv = DescriptorProposal::build_diff_smt_spec(&w.gold_direct_dnf, dp, &desc).ok()
                    .and_then(|s| z3.verify_diff_with_models(
                        FrameVersion::v1(1), (desc.digest(), desc.digest()), &s, |u| desc.eval_domain(u),
                        |u| w.gold_direct_dnf.eval_spec(&desc, u).unwrap_or(false), |u| dp.eval_spec(&desc, u).unwrap_or(false),
                    ).ok()).is_some_and(|(r, _, _)| r.diff_class == DiffClass::Equivalent);
                let post_ok = val_post.as_ref().is_some_and(|v| dp.eval_spec(&desc, v) == w.gold_direct_dnf.eval_spec(&desc, v));
                if !equiv { wrong_adm += 1; }
                equiv && post_ok && bt_ok
            } else { false }
        } else if eff_adm { wrong_adm += 1; ctrl_fail += 1; false }
        else { !timed_out && bt_ok && cand_opt.as_ref().is_some_and(|dp| dp.status == w.kind.expected_status()) };
        ok_n += usize::from(joint_ok); outcomes.push(joint_ok); proposals.push(cand_opt); admitted_v.push(eff_adm);
    }
    let p95 = p95_latency_ms(&lats);
    Ok(ArmScored {
        summary: X44ArmEvalSummary {
            arm_key: arm_key.into(), representation: repr, total_roots: worlds.len(),
            joint_successes: ok_n, joint_success_rate: ok_n as f64 / worlds.len().max(1) as f64,
            wrong_admissions: wrong_adm, control_failures: ctrl_fail, syntax_errors: syn_err,
            out_of_contract_dnf_overflow: dnf_ovf, out_of_contract_other: ooc_oth, timeouts,
            p95_latency_ms: p95, p95_within_2500ms: p95 <= 2_500.0, h1_sufficiency_ge_231: worlds.len() == 256 && ok_n >= 231,
        },
        outcomes, proposals, admitted: admitted_v,
    })
}

fn score_legacy_confirm_arm(arm_key: &str, repr: StudyRepresentation, drafts_path: &Path, deadline_ms: u64, z3: &mut Z3Session) -> Result<ArmScored> {
    let (clusters, by_id, desc) = (generate_split(Split::Confirm), load_drafts_map(drafts_path)?, StudyDomain::AccessControl.descriptor());
    let (mut ok_n, mut wrong_adm, mut ctrl_fail, mut syn_err, mut dnf_ovf, mut ooc_oth, mut timeouts) = (0, 0, 0, 0, 0, 0, 0);
    let (mut outcomes, mut lats) = (Vec::new(), Vec::new());
    for c in &clusters {
        let draft = by_id.get(&c.cluster_id).with_context(|| format!("{arm_key} missing {}", c.cluster_id))?;
        let eff_draft = if repr == StudyRepresentation::SurfaceIr && draft.error.is_none() {
            let (dp_opt, is_ovf, is_ooc) = decode_candidate(draft, repr, &desc);
            dnf_ovf += usize::from(is_ovf); ooc_oth += usize::from(is_ooc);
            let mut d2 = draft.clone();
            if let Some(cir) = dp_opt.and_then(|dp| dp.to_legacy().ok()) {
                d2.decoding_mode = "constrained".into(); d2.raw_output = serde_json::to_string(&cir).unwrap_or_else(|_| "{}".into());
            } else { d2.raw_output = "{".into(); }
            d2
        } else { draft.clone() };
        let adm = admit_draft_session(&c.to_public(), &eff_draft, AdmissionMode::Witness, z3);
        let timed_out = eff_draft.error.is_some() || adm.total_latency_ms > deadline_ms as f64;
        timeouts += usize::from(timed_out); syn_err += usize::from(!adm.syntax_valid); lats.push(adm.total_latency_ms);
        let sel = FrozenSelection {
            cluster_id: c.cluster_id.clone(), selector_label: arm_key.into(), syntax_valid: adm.syntax_valid,
            admitted: adm.admitted && !timed_out, status: adm.status, proposal: adm.parsed_proposal,
            selected_class_id: None, timed_out, total_latency_ms: adm.total_latency_ms, detail: adm.detail,
        };
        let sc = score_selection_against_cluster(c, &sel, deadline_ms, z3);
        ok_n += usize::from(sc.verified_success); wrong_adm += usize::from(sc.wrong_admission);
        if !c.stratum.is_groundable() && sc.admitted { ctrl_fail += 1; }
        outcomes.push(sc.verified_success);
    }
    let p95 = p95_latency_ms(&lats);
    Ok(ArmScored {
        summary: X44ArmEvalSummary {
            arm_key: arm_key.into(), representation: repr, total_roots: clusters.len(),
            joint_successes: ok_n, joint_success_rate: ok_n as f64 / clusters.len().max(1) as f64,
            wrong_admissions: wrong_adm, control_failures: ctrl_fail, syntax_errors: syn_err,
            out_of_contract_dnf_overflow: dnf_ovf, out_of_contract_other: ooc_oth, timeouts,
            p95_latency_ms: p95, p95_within_2500ms: p95 <= 2_500.0, h1_sufficiency_ge_231: false,
        },
        outcomes, proposals: vec![], admitted: vec![],
    })
}

fn compute_shadow_f185(
    primary_key: &str, shadow_key: &str, p: &ArmScored, s: &ArmScored,
    worlds: &[X44World], z3_by_dom: &mut BTreeMap<StudyDomain, Z3Session>,
) -> X44ShadowF185Summary {
    let (mut dis, mut wit, mut w_prev, mut a_lost, mut p_adm, mut p_wrong, mut sg_adm, mut sg_wrong) = (0, 0, 0, 0, 0, 0, 0, 0);
    for (i, w) in worlds.iter().enumerate() {
        let (desc, z3) = (w.domain.descriptor(), z3_by_dom.get_mut(&w.domain).expect("z3"));
        let (differ, has_wit) = match (&p.proposals[i], &s.proposals[i]) {
            (Some(a), Some(b)) if a.status == ProposalStatus::Ground && b.status == ProposalStatus::Ground => {
                match DescriptorProposal::build_diff_smt_spec(a, b, &desc).ok().and_then(|spec| {
                    z3.verify_diff_with_models(
                        FrameVersion::v1(1), (desc.digest(), desc.digest()), &spec, |u| desc.eval_domain(u),
                        |u| a.eval_spec(&desc, u).unwrap_or(false), |u| b.eval_spec(&desc, u).unwrap_or(false),
                    ).ok()
                }) {
                    Some((r, qp, qm)) if r.diff_class != DiffClass::Equivalent => (true, qp.is_some() || qm.is_some()),
                    _ => (false, false),
                }
            }
            (Some(a), Some(b)) => (a.status != b.status, false),
            (None, None) => (false, false),
            _ => (true, false),
        };
        dis += usize::from(differ); wit += usize::from(has_wit);
        if p.admitted[i] {
            p_adm += 1; let wrong = !p.outcomes[i]; p_wrong += usize::from(wrong);
            if differ { if wrong { w_prev += 1; } else if w.kind.expects_ground() { a_lost += 1; } }
            else { sg_adm += 1; sg_wrong += usize::from(wrong); }
        }
    }
    let pe = if p_adm == 0 { 0.0 } else { p_wrong as f64 / p_adm as f64 };
    let se = if sg_adm == 0 { 0.0 } else { sg_wrong as f64 / sg_adm as f64 };
    X44ShadowF185Summary {
        primary_arm: primary_key.into(), shadow_arm: shadow_key.into(), total_roots: worlds.len(),
        disagreements_total: dis, replayable_witness_count: wit, wrong_admissions_prevented: w_prev,
        groundable_answers_lost: a_lost, primary_selective_error: pe, shadow_gate_selective_error: se,
        matched_coverage_error_reduction: pe - se,
    }
}

fn find_arm_drafts(runs_dir: &Path, split: X44ScoreSplit, arm: &str, suffix: &str) -> Option<std::path::PathBuf> {
    let candidates: [&str; 2] = match arm {
        "x44-direct-dnf" => ["x44-direct-dnf-sft1", "x44-direct-dnf"],
        "x44-surface-ir" => ["x44-surface-ir-sft1", "x44-surface-ir"],
        _ => [arm, arm],
    };
    candidates.into_iter().find_map(|c| {
        let p = runs_dir.join(format!("{}{c}", split.slot_prefix())).join(format!("drafts_{c}_{suffix}.json"));
        p.exists().then_some(p)
    })
}

pub fn score_x44_study(runs_dir: &Path, split: X44ScoreSplit, deadline_ms: u64, out_dir: &Path) -> Result<X44StudyReport> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let mut z3_by_dom = BTreeMap::new();
    for d in StudyDomain::ALL {
        let desc = d.descriptor();
        z3_by_dom.insert(d, Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2())?);
    }
    let mut scored: BTreeMap<String, ArmScored> = BTreeMap::new();
    let worlds = match split {
        X44ScoreSplit::Calib => Some(generate_calib32_worlds()),
        X44ScoreSplit::Confirm256 => Some(generate_confirm256_worlds()),
        X44ScoreSplit::LegacyConfirm => None,
    };
    if let Some(ref ws) = worlds {
        for (arm, repr) in X44_STUDY_ARMS {
            for ret in RetrievalMode::ALL {
                let suffix = format!("{}_{}", split.as_str(), ret.as_str());
                if let Some(p) = find_arm_drafts(runs_dir, split, arm, &suffix) {
                    let key = format!("{arm}/{}", ret.as_str());
                    scored.insert(key.clone(), score_world_arm(&key, repr, &p, ws, deadline_ms, &mut z3_by_dom)?);
                }
            }
        }
    } else {
        let z3_acc = z3_by_dom.get_mut(&StudyDomain::AccessControl).expect("z3");
        for (arm, repr) in X44_STUDY_ARMS {
            if let Some(p) = find_arm_drafts(runs_dir, split, arm, "legacy_confirm") {
                scored.insert(arm.into(), score_legacy_confirm_arm(arm, repr, &p, deadline_ms, z3_acc)?);
            }
        }
    }
    let nom_key = fs::read(runs_dir.join("x44_confirm_nomination.json")).ok()
        .and_then(|b| serde_json::from_slice::<X44NominationDoc>(&b).ok())
        .map(|n| format!("{}/{}", n.nominated_arm.trim_end_matches("-sft1").replace("theta0", "theta0-sft1"), n.nominated_retriever))
        .unwrap_or_else(|| "x44-surface-ir/hybrid".into());
    let specs: Vec<(&str, &str, &str, &str)> = if worlds.is_some() {
        vec![
            ("c1_sft_update", "Matched Direct-DNF SFT vs released theta0-sft1 (lexical)", "x44-direct-dnf/lexical", "theta0-sft1/lexical"),
            ("c2_repr_lexical", "SurfaceIR vs matched Direct-DNF (lexical)", "x44-surface-ir/lexical", "x44-direct-dnf/lexical"),
            ("c3_ret_direct", "Hybrid vs lexical (Direct-DNF)", "x44-direct-dnf/hybrid", "x44-direct-dnf/lexical"),
            ("c4_ret_surface", "Hybrid vs lexical (SurfaceIR)", "x44-surface-ir/hybrid", "x44-surface-ir/lexical"),
            ("c5_repr_hybrid", "SurfaceIR vs Direct-DNF (hybrid)", "x44-surface-ir/hybrid", "x44-direct-dnf/hybrid"),
            ("c6_deploy_vs_incumbent", "Nominated deployment vs released incumbent (lexical)", nom_key.as_str(), "theta0-sft1/lexical"),
        ]
    } else {
        vec![
            ("legacy_dnf_vs_incumbent", "Legacy Confirm: Direct-DNF vs theta0-sft1", "x44-direct-dnf", "theta0-sft1"),
            ("legacy_sir_vs_incumbent", "Legacy Confirm: SurfaceIR vs theta0-sft1", "x44-surface-ir", "theta0-sft1"),
        ]
    };
    let contrasts: Vec<_> = specs.into_iter().filter_map(|(id, lbl, ch, ba)| {
        Some(evaluate_paired_contrast(id, lbl, ch, ba, &scored.get(ch)?.outcomes, &scored.get(ba)?.outcomes))
    }).collect();
    let promotion_gate = if let (Some(c6), Some(chal), Some(inc)) = (
        contrasts.iter().find(|c| c.contrast_id == "c6_deploy_vs_incumbent"), scored.get(&nom_key), scored.get("theta0-sft1/lexical"),
    ) {
        let zc = chal.summary.control_failures == 0 && chal.summary.control_failures <= inc.summary.control_failures;
        let wa = chal.summary.wrong_admissions <= inc.summary.wrong_admissions;
        let p95 = chal.summary.p95_within_2500ms;
        Some(X44PromotionGate {
            nominated_key: nom_key.clone(), incumbent_key: "theta0-sft1/lexical".into(),
            meets_gain_ge_5pp_and_lb_gt_0: c6.meets_gain_and_lb, zero_new_control_failures: zc,
            no_wrong_admission_increase: wa, p95_latency_ok: p95, h1_sufficiency_ge_231: chal.summary.h1_sufficiency_ge_231,
            legacy_confirm_loss_le_1pp: None, deploy_recommended: c6.meets_gain_and_lb && zc && wa && p95,
        })
    } else if split == X44ScoreSplit::LegacyConfirm {
        scored.get("theta0-sft1").and_then(|inc| scored.get("x44-surface-ir").or_else(|| scored.get("x44-direct-dnf")).map(|chal| {
            let le1 = chal.summary.joint_success_rate >= inc.summary.joint_success_rate - 0.01;
            X44PromotionGate {
                nominated_key: chal.summary.arm_key.clone(), incumbent_key: "theta0-sft1".into(),
                meets_gain_ge_5pp_and_lb_gt_0: false, zero_new_control_failures: chal.summary.control_failures <= inc.summary.control_failures,
                no_wrong_admission_increase: chal.summary.wrong_admissions <= inc.summary.wrong_admissions,
                p95_latency_ok: chal.summary.p95_within_2500ms, h1_sufficiency_ge_231: false,
                legacy_confirm_loss_le_1pp: Some(le1), deploy_recommended: le1,
            }
        }))
    } else { None };
    let shadow_f185 = worlds.as_ref().and_then(|ws| {
        let pk = if scored.contains_key("theta0-sft1/lexical") { "theta0-sft1/lexical" } else { "x44-direct-dnf/lexical" };
        Some(compute_shadow_f185(pk, "x44-surface-ir/hybrid", scored.get(pk)?, scored.get("x44-surface-ir/hybrid")?, ws, &mut z3_by_dom))
    });
    let report = X44StudyReport {
        schema: "violet-x44-study-report-v1".into(), split, deadline_ms,
        arm_summaries: scored.into_iter().map(|(k, v)| (k, v.summary)).collect(),
        contrasts, promotion_gate, shadow_f185,
    };
    fs::write(out_dir.join(format!("x44_study_{}_report.json", split.as_str())), serde_json::to_string_pretty(&report)? + "\n")?;
    Ok(report)
}
