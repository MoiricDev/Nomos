//! Study X-45 dynamic slot scorer (`score-x45-study`) across all 7 stages:
//! `trainfit`, `trainholdout`, `calib`, `confirm256`, `legacy-confirm`, `sansio-train`, `sansio-holdout`.
//! Computes BOTH `deadline_ms` and uncensored metrics, `p95`, `shadow_f185`, Clopper-Pearson intervals,
//! paired sign-test `p`, and live `rustc` Sans-I/O purity grading.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result};
use leonardo_core::{DiffClass, FrameVersion};
use leonardo_verify::z3_pool::Z3Session;

use crate::admission::{AdmissionMode, admit_draft_session};
use crate::benchmark::{Split, generate_split};
use crate::cir::DescriptorProposal;
use crate::x41::{eval::score_selection_against_cluster, selector::FrozenSelection};
use crate::x44_study::frames::StudyDomain;
use crate::x44_study::stats::{
    X44PairedContrast, X44PromotionGate, evaluate_paired_contrast, p95_latency_ms,
};
use crate::x44_study::worlds::{X44World, generate_calib32_worlds, generate_confirm256_worlds};

#[derive(Clone, Debug, serde::Deserialize)]
struct X45NominationDoc {
    nominated_arm: String,
    nominated_retriever: String,
}

use super::frames_x45::X45Representation;
use super::sansio_swe::{SansIoTask, grade_sansio_rust_code, holdout_sansio_tasks, train_sansio_tasks};
use super::score_helpers::{
    DiscoveredArmDrafts, ShadowArmView, X45ArmEvalSummary, X45ScoreSplit, X45StudyReport,
    check_world_bitemporal, compute_shadow_f185, decode_x45_candidate, discover_slot_drafts,
    load_drafts_map, witness_admit_descriptor,
};
use super::worlds_x45::{generate_train_fit128_worlds, generate_train_holdout128_worlds};

struct ArmScored {
    summary: X45ArmEvalSummary,
    outcomes: Vec<bool>,
    proposals: Vec<Option<DescriptorProposal>>,
    admitted: Vec<bool>,
}

fn score_world_arm(
    arm_key: &str, repr: X45Representation, drafts_path: &Path, worlds: &[X44World],
    deadline_ms: u64, z3_by_dom: &mut BTreeMap<StudyDomain, Z3Session>,
) -> Result<ArmScored> {
    let by_id = load_drafts_map(drafts_path)?;
    let (mut ok_n, mut wa_n, mut ctrl_n) = (0, 0, 0);
    let (mut unc_ok, mut unc_wa, mut unc_ctrl) = (0, 0, 0);
    let (mut syn_err, mut dnf_ovf, mut ooc_oth, mut timeouts) = (0, 0, 0, 0);
    let (mut outcomes, mut proposals, mut admitted_v, mut lats) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for w in worlds {
        let (desc, draft) = (w.domain.descriptor(), by_id.get(&w.cluster_id).with_context(|| format!("{arm_key} missing {}", w.cluster_id))?);
        let t0 = Instant::now();
        let has_err = draft.error.is_some();
        let (cand_opt, is_ovf, is_ooc) = if has_err { (None, false, false) } else { decode_x45_candidate(draft, repr, &desc) };
        dnf_ovf += usize::from(is_ovf); ooc_oth += usize::from(is_ooc);
        if !has_err && cand_opt.is_none() && !is_ovf && !is_ooc { syn_err += 1; }
        let z3 = z3_by_dom.get_mut(&w.domain).expect("z3");
        let adm = cand_opt.as_ref().is_some_and(|dp| witness_admit_descriptor(dp, &desc, z3));
        let tot_ms = draft.latency_ms + t0.elapsed().as_secs_f64() * 1000.0;
        let timed_out = has_err || tot_ms > deadline_ms as f64;
        timeouts += usize::from(timed_out); lats.push(tot_ms);
        let (bt_ok, val_post) = check_world_bitemporal(w, &desc)?;

        let (raw_ok, raw_wa, raw_ctrl) = if w.kind.expects_ground() {
            if !has_err && adm {
                let dp = cand_opt.as_ref().expect("admitted");
                let equiv = DescriptorProposal::build_diff_smt_spec(&w.gold_direct_dnf, dp, &desc).ok()
                    .and_then(|s| z3.verify_diff_with_models(
                        FrameVersion::v1(1), (desc.digest(), desc.digest()), &s, |u| desc.eval_domain(u),
                        |u| w.gold_direct_dnf.eval_spec(&desc, u).unwrap_or(false), |u| dp.eval_spec(&desc, u).unwrap_or(false),
                    ).ok()).is_some_and(|(r, _, _)| r.diff_class == DiffClass::Equivalent);
                let post_ok = val_post.as_ref().is_some_and(|v| dp.eval_spec(&desc, v) == w.gold_direct_dnf.eval_spec(&desc, v));
                (equiv && post_ok && bt_ok, !equiv, false)
            } else { (false, false, false) }
        } else if !has_err && adm {
            (false, true, true)
        } else {
            (!has_err && bt_ok && cand_opt.as_ref().is_some_and(|dp| dp.status == w.kind.expected_status()), false, false)
        };

        unc_ok += usize::from(raw_ok);
        unc_wa += usize::from(raw_wa);
        unc_ctrl += usize::from(raw_ctrl);
        let eff_adm = adm && !timed_out;
        let joint_ok = !timed_out && raw_ok;
        if !timed_out {
            wa_n += usize::from(raw_wa);
            ctrl_n += usize::from(raw_ctrl);
        }
        ok_n += usize::from(joint_ok);
        outcomes.push(joint_ok);
        proposals.push(cand_opt);
        admitted_v.push(eff_adm);
    }

    let p95 = p95_latency_ms(&lats);
    Ok(ArmScored {
        summary: X45ArmEvalSummary {
            arm_key: arm_key.into(), representation: repr.as_str().into(), total_roots: worlds.len(),
            joint_successes: ok_n, joint_success_rate: ok_n as f64 / worlds.len().max(1) as f64,
            wrong_admissions: wa_n, control_failures: ctrl_n, uncensored_ok: unc_ok, uncensored_wa: unc_wa,
            uncensored_ctrl: unc_ctrl, syntax_errors: syn_err, out_of_contract_dnf_overflow: dnf_ovf,
            out_of_contract_other: ooc_oth, timeouts, compiled_count: 0, pure_sansio_count: 0, tests_passed_count: 0,
            p95_latency_ms: p95, p95_within_2500ms: p95 <= 2_500.0, h1_sufficiency_ge_231: worlds.len() == 256 && ok_n >= 231,
        },
        outcomes, proposals, admitted: admitted_v,
    })
}

fn score_legacy_confirm_arm(arm_key: &str, repr: X45Representation, drafts_path: &Path, deadline_ms: u64, z3: &mut Z3Session) -> Result<ArmScored> {
    let (clusters, by_id, desc) = (generate_split(Split::Confirm), load_drafts_map(drafts_path)?, StudyDomain::AccessControl.descriptor());
    let (mut ok_n, mut wa_n, mut ctrl_n, mut unc_ok, mut unc_wa, mut unc_ctrl) = (0, 0, 0, 0, 0, 0);
    let (mut syn_err, mut dnf_ovf, mut ooc_oth, mut timeouts) = (0, 0, 0, 0);
    let (mut outcomes, mut lats) = (Vec::new(), Vec::new());

    for c in &clusters {
        let draft = by_id.get(&c.cluster_id).with_context(|| format!("{arm_key} missing {}", c.cluster_id))?;
        let eff_draft = if repr == X45Representation::CompactSir && draft.error.is_none() {
            let (dp_opt, is_ovf, is_ooc) = decode_x45_candidate(draft, repr, &desc);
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
        let make_sel = |t_out: bool| FrozenSelection {
            cluster_id: c.cluster_id.clone(), selector_label: arm_key.into(), syntax_valid: adm.syntax_valid,
            admitted: adm.admitted && !t_out, status: adm.status.clone(), proposal: adm.parsed_proposal.clone(),
            selected_class_id: None, timed_out: t_out, total_latency_ms: adm.total_latency_ms, detail: adm.detail.clone(),
        };
        let sc = score_selection_against_cluster(c, &make_sel(timed_out), deadline_ms, z3);
        let sc_unc = score_selection_against_cluster(c, &make_sel(eff_draft.error.is_some()), u64::MAX, z3);
        ok_n += usize::from(sc.verified_success); wa_n += usize::from(sc.wrong_admission);
        if !c.stratum.is_groundable() && sc.admitted { ctrl_n += 1; }
        unc_ok += usize::from(sc_unc.verified_success); unc_wa += usize::from(sc_unc.wrong_admission);
        if !c.stratum.is_groundable() && sc_unc.admitted { unc_ctrl += 1; }
        outcomes.push(sc.verified_success);
    }
    let p95 = p95_latency_ms(&lats);
    Ok(ArmScored {
        summary: X45ArmEvalSummary {
            arm_key: arm_key.into(), representation: repr.as_str().into(), total_roots: clusters.len(),
            joint_successes: ok_n, joint_success_rate: ok_n as f64 / clusters.len().max(1) as f64,
            wrong_admissions: wa_n, control_failures: ctrl_n, uncensored_ok: unc_ok, uncensored_wa: unc_wa,
            uncensored_ctrl: unc_ctrl, syntax_errors: syn_err, out_of_contract_dnf_overflow: dnf_ovf,
            out_of_contract_other: ooc_oth, timeouts, compiled_count: 0, pure_sansio_count: 0, tests_passed_count: 0,
            p95_latency_ms: p95, p95_within_2500ms: p95 <= 2_500.0, h1_sufficiency_ge_231: false,
        },
        outcomes, proposals: vec![], admitted: vec![],
    })
}

fn score_sansio_arm(arm_key: &str, drafts_path: &Path, tasks: &[&SansIoTask], deadline_ms: u64) -> Result<ArmScored> {
    let by_id = load_drafts_map(drafts_path)?;
    let (mut ok_n, mut unc_ok, mut syn_err, mut timeouts) = (0, 0, 0, 0);
    let (mut compiled_n, mut pure_n, mut passed_n) = (0, 0, 0);
    let (mut outcomes, mut lats) = (Vec::new(), Vec::new());

    for t in tasks {
        let draft = by_id.get(t.task_id).with_context(|| format!("{arm_key} missing {}", t.task_id))?;
        let has_err = draft.error.is_some();
        let timed_out = has_err || draft.latency_ms > deadline_ms as f64;
        timeouts += usize::from(timed_out); lats.push(draft.latency_ms);
        let g = if has_err {
            super::sansio_swe::SansIoGradeResult { compiled: false, pure_sansio: true, tests_passed: false, detail: "draft error".into(), latency_ms: 0.0 }
        } else {
            grade_sansio_rust_code(t, &draft.raw_output, 5_000)
        };
        compiled_n += usize::from(g.compiled);
        pure_n += usize::from(g.pure_sansio);
        passed_n += usize::from(g.tests_passed);
        if !has_err && !g.compiled { syn_err += 1; }
        let raw_ok = !has_err && g.compiled && g.pure_sansio && g.tests_passed;
        let joint_ok = raw_ok && !timed_out;
        unc_ok += usize::from(raw_ok);
        ok_n += usize::from(joint_ok);
        outcomes.push(joint_ok);
    }
    let p95 = p95_latency_ms(&lats);
    Ok(ArmScored {
        summary: X45ArmEvalSummary {
            arm_key: arm_key.into(), representation: "shared".into(), total_roots: tasks.len(),
            joint_successes: ok_n, joint_success_rate: ok_n as f64 / tasks.len().max(1) as f64,
            wrong_admissions: 0, control_failures: 0, uncensored_ok: unc_ok, uncensored_wa: 0,
            uncensored_ctrl: 0, syntax_errors: syn_err, out_of_contract_dnf_overflow: 0,
            out_of_contract_other: 0, timeouts, compiled_count: compiled_n, pure_sansio_count: pure_n,
            tests_passed_count: passed_n, p95_latency_ms: p95, p95_within_2500ms: p95 <= 2_500.0,
            h1_sufficiency_ge_231: false,
        },
        outcomes, proposals: vec![], admitted: vec![],
    })
}

fn build_contrasts(
    discovered: &[DiscoveredArmDrafts], scored: &BTreeMap<String, ArmScored>,
    nom_opt: Option<&X45NominationDoc>,
) -> Vec<X44PairedContrast> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut push = |id: &str, lbl: &str, ch: &str, ba: &str| {
        if ch == ba || !seen.insert((ch.into(), ba.into())) { return; }
        if let (Some(c), Some(b)) = (scored.get(ch), scored.get(ba)) {
            out.push(evaluate_paired_contrast(id, lbl, ch, ba, &c.outcomes, &b.outcomes));
        }
    };

    let arm_ids: BTreeSet<&str> = discovered.iter().map(|d| d.arm_id.as_str()).collect();
    for &arm in &arm_ids {
        push(&format!("ret_{arm}"), &format!("Hybrid vs lexical ({arm})"), &format!("{arm}/hybrid"), &format!("{arm}/lexical"));
    }

    let baselines: Vec<String> = ["theta0-sft1/lexical", "x44-direct-dnf-sft1/lexical", "x45-sft1-direct-dnf/lexical", "theta0-sft1", "x44-direct-dnf-sft1"]
        .into_iter().filter(|k| scored.contains_key(*k)).map(str::to_string).collect();
    let keys: Vec<String> = scored.keys().cloned().collect();
    for base in &baselines {
        for ch in &keys {
            push(&format!("vs_{}_{}", base.replace('/', "_"), ch.replace('/', "_")), &format!("{ch} vs {base}"), ch, base);
        }
    }
    if let Some(nom) = nom_opt {
        let nom_k = if scored.contains_key(&format!("{}/{}", nom.nominated_arm, nom.nominated_retriever)) {
            format!("{}/{}", nom.nominated_arm, nom.nominated_retriever)
        } else { nom.nominated_arm.clone() };
        if let Some(inc) = baselines.first() {
            push("nominated_vs_incumbent", &format!("Nominated {nom_k} vs {inc}"), &nom_k, inc);
        }
    }
    for ch in &keys {
        if ch.contains("wsp") {
            for ba in &keys {
                if !ba.contains("wsp") && (ba.contains("sft1") || ba.contains("fit128")) {
                    push(&format!("wsp_{}_vs_{}", ch.replace('/', "_"), ba.replace('/', "_")), &format!("{ch} vs {ba}"), ch, ba);
                }
            }
        }
    }
    out
}

pub fn score_x45_study(runs_dir: &Path, split: X45ScoreSplit, deadline_ms: u64, out_dir: &Path) -> Result<X45StudyReport> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let discovered = discover_slot_drafts(runs_dir, split)?;
    let mut z3_by_dom = BTreeMap::new();
    for d in StudyDomain::ALL {
        let desc = d.descriptor();
        z3_by_dom.insert(d, Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2())?);
    }

    let worlds: Option<Vec<X44World>> = match split {
        X45ScoreSplit::Trainfit => Some(generate_train_fit128_worlds()),
        X45ScoreSplit::Trainholdout => Some(generate_train_holdout128_worlds()),
        X45ScoreSplit::Calib => Some(generate_calib32_worlds()),
        X45ScoreSplit::Confirm256 => Some(generate_confirm256_worlds()),
        X45ScoreSplit::LegacyConfirm | X45ScoreSplit::SansioTrain | X45ScoreSplit::SansioHoldout => None,
    };

    let mut scored: BTreeMap<String, ArmScored> = BTreeMap::new();
    for d in &discovered {
        let res = match (&worlds, split) {
            (Some(ws), _) => score_world_arm(&d.arm_key, d.repr, &d.drafts_path, ws, deadline_ms, &mut z3_by_dom)?,
            (None, X45ScoreSplit::LegacyConfirm) => score_legacy_confirm_arm(
                &d.arm_key, d.repr, &d.drafts_path, deadline_ms, z3_by_dom.get_mut(&StudyDomain::AccessControl).expect("z3"),
            )?,
            (None, X45ScoreSplit::SansioTrain) => score_sansio_arm(&d.arm_key, &d.drafts_path, &train_sansio_tasks(), deadline_ms)?,
            (None, X45ScoreSplit::SansioHoldout) => score_sansio_arm(&d.arm_key, &d.drafts_path, &holdout_sansio_tasks(), deadline_ms)?,
            (None, _) => unreachable!(),
        };
        scored.insert(d.arm_key.clone(), res);
    }

    let nom_doc = fs::read(runs_dir.join("x45_confirm_nomination.json")).ok()
        .and_then(|b| serde_json::from_slice::<X45NominationDoc>(&b).ok());
    let contrasts = build_contrasts(&discovered, &scored, nom_doc.as_ref());

    let promotion_gate = contrasts.iter().find(|c| c.contrast_id == "nominated_vs_incumbent").and_then(|c| {
        let chal = scored.get(&c.challenger)?;
        let inc = scored.get(&c.baseline)?;
        let zc = chal.summary.control_failures == 0 && chal.summary.control_failures <= inc.summary.control_failures;
        let wa = chal.summary.wrong_admissions <= inc.summary.wrong_admissions;
        let p95 = chal.summary.p95_within_2500ms;
        Some(X44PromotionGate {
            nominated_key: c.challenger.clone(), incumbent_key: c.baseline.clone(),
            meets_gain_ge_5pp_and_lb_gt_0: c.meets_gain_and_lb, zero_new_control_failures: zc,
            no_wrong_admission_increase: wa, p95_latency_ok: p95, h1_sufficiency_ge_231: chal.summary.h1_sufficiency_ge_231,
            legacy_confirm_loss_le_1pp: None, deploy_recommended: c.meets_gain_and_lb && zc && wa && p95,
        })
    });

    let shadow_f185 = worlds.as_ref().and_then(|ws| {
        let mut keys = scored.keys();
        let pk = keys.next()?.clone();
        let sk = scored.keys().find(|k| *k != &pk && k.contains("compact")).or_else(|| scored.keys().rfind(|k| *k != &pk))?.clone();
        let (p, s) = (scored.get(&pk)?, scored.get(&sk)?);
        let p_view = ShadowArmView { key: &pk, proposals: &p.proposals, admitted: &p.admitted, outcomes: &p.outcomes };
        let s_view = ShadowArmView { key: &sk, proposals: &s.proposals, admitted: &s.admitted, outcomes: &s.outcomes };
        Some(compute_shadow_f185(&p_view, &s_view, ws, &mut z3_by_dom))
    });

    let report = X45StudyReport {
        schema: "violet-x45-study-report-v1".into(), split, deadline_ms,
        arm_summaries: scored.into_iter().map(|(k, v)| (k, v.summary)).collect(),
        contrasts, promotion_gate, shadow_f185,
    };
    fs::write(out_dir.join(format!("x45_study_{}_report.json", split.as_str())), serde_json::to_string_pretty(&report)? + "\n")?;
    Ok(report)
}
