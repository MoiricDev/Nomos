//! Post-freeze scorer (`score-x46-ladder`) supporting `direct_dnf`, `compact_sir`, `h46a`,
//! `legacy_confirm`, `sansio_train`, `sansio_holdout`, and `sansio_bench48`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result};
use leonardo_core::{DiffClass, FrameVersion};
use leonardo_lexical::cir::DescriptorProposal;
use leonardo_lexical::x44_study::frames::StudyDomain;
use leonardo_lexical::x44_study::stats::{evaluate_paired_contrast, p95_latency_ms};
use leonardo_lexical::x44_study::worlds::{
    X44World, generate_calib32_worlds, generate_confirm256_worlds,
};
use leonardo_lexical::x45_study::sansio_swe::{holdout_sansio_tasks, train_sansio_tasks};
use leonardo_lexical::x45_study::score_helpers::{
    check_world_bitemporal, load_drafts_map, witness_admit_descriptor,
};
use leonardo_lexical::x45_study::worlds_x45::{
    generate_train_fit128_worlds, generate_train_holdout128_worlds,
};
use leonardo_lexical::x46_barb::custodian1024::generate_custodian1024_worlds;
use leonardo_lexical::x46_barb::sansio_bench48_tasks;
use leonardo_verify::z3_pool::Z3Session;

use crate::eval_ladder_score_alt::{score_legacy, score_sansio};
use crate::eval_ladder_score_helpers::{
    DiscoveredRung, decode_x46_candidate, discover_rungs, make_summary,
};
pub use crate::eval_ladder_score_helpers::{
    X46_EDGE_VRAM_CAP_BYTES, X46LadderReport, X46RungScoreSummary, X46ScoreSplit,
};

pub fn score_x46_ladder(
    runs_dir: &Path,
    split: X46ScoreSplit,
    deadline_ms: u64,
    out_dir: &Path,
) -> Result<X46LadderReport> {
    score_x46_ladder_with_outcomes(runs_dir, split, deadline_ms, out_dir).map(|(r, _)| r)
}

pub fn score_x46_ladder_with_outcomes(
    runs_dir: &Path,
    split: X46ScoreSplit,
    deadline_ms: u64,
    out_dir: &Path,
) -> Result<(X46LadderReport, BTreeMap<String, Vec<bool>>)> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let rungs = discover_rungs(runs_dir, split)?;
    let mut z3_by_dom = BTreeMap::new();
    for d in StudyDomain::ALL {
        let desc = d.descriptor();
        z3_by_dom.insert(
            d,
            Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2())?,
        );
    }

    let worlds = match split {
        X46ScoreSplit::Trainfit => Some(generate_train_fit128_worlds()),
        X46ScoreSplit::Trainholdout => Some(generate_train_holdout128_worlds()),
        X46ScoreSplit::Calib => Some(generate_calib32_worlds()),
        X46ScoreSplit::Confirm256 => Some(generate_confirm256_worlds()),
        X46ScoreSplit::Custodian1024 => Some(generate_custodian1024_worlds()),
        _ => None,
    };

    let mut summaries = BTreeMap::new();
    let mut outcomes_by_rung: BTreeMap<String, Vec<bool>> = BTreeMap::new();
    for r in &rungs {
        let (sum, outs) = match (&worlds, split) {
            (Some(ws), _) => score_worlds(r, ws, deadline_ms, &mut z3_by_dom)?,
            (None, X46ScoreSplit::LegacyConfirm) => {
                let z3 = z3_by_dom.get_mut(&StudyDomain::AccessControl).expect("z3");
                score_legacy(r, deadline_ms, z3)?
            }
            (None, X46ScoreSplit::SansioTrain) => {
                score_sansio(r, &train_sansio_tasks(), deadline_ms)?
            }
            (None, X46ScoreSplit::SansioHoldout) => {
                score_sansio(r, &holdout_sansio_tasks(), deadline_ms)?
            }
            (None, X46ScoreSplit::SansioBench48) => {
                score_sansio(r, &sansio_bench48_tasks(), deadline_ms)?
            }
            (None, _) => unreachable!(),
        };
        outcomes_by_rung.insert(r.key.clone(), outs);
        summaries.insert(r.key.clone(), sum);
    }

    let mut contrasts = Vec::new();
    let keys: Vec<String> = summaries.keys().cloned().collect();
    if let Some(base) = keys
        .iter()
        .find(|k| k.contains("x45-parent") || k.contains("qwen-alone"))
        .or_else(|| keys.first())
    {
        for ch in &keys {
            if ch != base {
                contrasts.push(evaluate_paired_contrast(
                    &format!("{ch}_vs_{base}"),
                    &format!("{ch} vs {base}"),
                    ch,
                    base,
                    &outcomes_by_rung[ch],
                    &outcomes_by_rung[base],
                ));
            }
        }
    }
    let report = X46LadderReport {
        schema: "violet-x46-ladder-report-v1".into(),
        split,
        deadline_ms,
        rung_summaries: summaries,
        contrasts,
    };
    let out_file = out_dir.join(format!("x46_ladder_{}_report.json", split.as_str()));
    fs::write(out_file, serde_json::to_string_pretty(&report)? + "\n")?;
    Ok((report, outcomes_by_rung))
}

fn score_worlds(
    r: &DiscoveredRung,
    worlds: &[X44World],
    deadline_ms: u64,
    z3_by_dom: &mut BTreeMap<StudyDomain, Z3Session>,
) -> Result<(X46RungScoreSummary, Vec<bool>)> {
    let by_id = load_drafts_map(&r.drafts_path)?;
    let (mut ok_n, mut wa_n, mut ctrl_n, mut unc_ok, mut syn_err, mut ovf, mut ooc, mut timeouts) =
        (0, 0, 0, 0, 0, 0, 0, 0);
    let (mut outs, mut lats) = (
        Vec::with_capacity(worlds.len()),
        Vec::with_capacity(worlds.len()),
    );
    for w in worlds {
        let (desc, draft) = (
            w.domain.descriptor(),
            by_id
                .get(&w.cluster_id)
                .with_context(|| format!("{} missing {}", r.key, w.cluster_id))?,
        );
        let t0 = Instant::now();
        let err = draft.error.is_some();
        let (cand, is_ovf, is_ooc) = if err {
            (None, false, false)
        } else {
            decode_x46_candidate(draft, r.repr, &desc)
        };
        ovf += usize::from(is_ovf);
        ooc += usize::from(is_ooc);
        if !err && cand.is_none() && !is_ovf && !is_ooc {
            syn_err += 1;
        }
        let z3 = z3_by_dom.get_mut(&w.domain).expect("z3");
        let adm = cand
            .as_ref()
            .is_some_and(|dp| witness_admit_descriptor(dp, &desc, z3));
        let tot_ms = draft.latency_ms + t0.elapsed().as_secs_f64() * 1000.0;
        let to = err || tot_ms > deadline_ms as f64;
        timeouts += usize::from(to);
        lats.push(tot_ms);
        let (bt_ok, val_post) = check_world_bitemporal(w, &desc)?;
        let (raw_ok, raw_wa, raw_ctrl) = if w.kind.expects_ground() {
            if !err && adm {
                let dp = cand.as_ref().expect("admitted");
                let equiv = DescriptorProposal::build_diff_smt_spec(&w.gold_direct_dnf, dp, &desc)
                    .ok()
                    .and_then(|s| {
                        z3.verify_diff_with_models(
                            FrameVersion::v1(1),
                            (desc.digest(), desc.digest()),
                            &s,
                            |u| desc.eval_domain(u),
                            |u| w.gold_direct_dnf.eval_spec(&desc, u).unwrap_or(false),
                            |u| dp.eval_spec(&desc, u).unwrap_or(false),
                        )
                        .ok()
                    })
                    .is_some_and(|(rep, _, _)| rep.diff_class == DiffClass::Equivalent);
                let post_ok = val_post.as_ref().is_some_and(|v| {
                    dp.eval_spec(&desc, v) == w.gold_direct_dnf.eval_spec(&desc, v)
                });
                (equiv && post_ok && bt_ok, !equiv, false)
            } else {
                (false, false, false)
            }
        } else if !err && adm {
            (false, true, true)
        } else {
            (
                !err && bt_ok
                    && cand
                        .as_ref()
                        .is_some_and(|dp| dp.status == w.kind.expected_status()),
                false,
                false,
            )
        };
        unc_ok += usize::from(raw_ok);
        let joint = !to && raw_ok;
        if !to {
            wa_n += usize::from(raw_wa);
            ctrl_n += usize::from(raw_ctrl);
        }
        ok_n += usize::from(joint);
        outs.push(joint);
    }
    Ok((
        make_summary(
            r,
            worlds.len(),
            ok_n,
            wa_n,
            ctrl_n,
            unc_ok,
            syn_err,
            ovf,
            ooc,
            timeouts,
            0,
            0,
            0,
            p95_latency_ms(&lats),
        ),
        outs,
    ))
}
