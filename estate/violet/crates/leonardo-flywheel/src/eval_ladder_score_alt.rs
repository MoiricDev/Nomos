//! Legacy-confirm and SansIO (`rustc`) scoring helpers for `score-x46-ladder`.
#![forbid(unsafe_code)]

use anyhow::{Context, Result};
use leonardo_lexical::admission::{AdmissionMode, admit_draft_session};
use leonardo_lexical::benchmark::{Split, generate_split};
use leonardo_lexical::x41::{eval::score_selection_against_cluster, selector::FrozenSelection};
use leonardo_lexical::x44_study::frames::StudyDomain;
use leonardo_lexical::x44_study::stats::p95_latency_ms;
use leonardo_lexical::x45_study::sansio_swe::{
    SansIoGradeResult, SansIoTask, grade_sansio_rust_code,
};
use leonardo_lexical::x45_study::score_helpers::load_drafts_map;
use leonardo_lexical::x46_barb::X46EvalRepr;
use leonardo_verify::z3_pool::Z3Session;

use crate::eval_ladder_score_helpers::{
    DiscoveredRung, X46RungScoreSummary, decode_x46_candidate, make_summary,
};

pub(crate) fn score_legacy(
    r: &DiscoveredRung,
    deadline_ms: u64,
    z3: &mut Z3Session,
) -> Result<(X46RungScoreSummary, Vec<bool>)> {
    let (clusters, by_id, desc) = (
        generate_split(Split::Confirm),
        load_drafts_map(&r.drafts_path)?,
        StudyDomain::AccessControl.descriptor(),
    );
    let (mut ok_n, mut wa_n, mut ctrl_n, mut unc_ok, mut syn_err, mut ovf, mut ooc, mut timeouts) =
        (0, 0, 0, 0, 0, 0, 0, 0);
    let (mut outs, mut lats) = (
        Vec::with_capacity(clusters.len()),
        Vec::with_capacity(clusters.len()),
    );
    for c in &clusters {
        let draft = by_id
            .get(&c.cluster_id)
            .with_context(|| format!("{} missing {}", r.key, c.cluster_id))?;
        let eff = if r.repr != X46EvalRepr::DirectDnf && draft.error.is_none() {
            let (dp, is_ovf, is_ooc) = decode_x46_candidate(draft, r.repr, &desc);
            ovf += usize::from(is_ovf);
            ooc += usize::from(is_ooc);
            let mut d2 = draft.clone();
            if let Some(cir) = dp.and_then(|p| p.to_legacy().ok()) {
                d2.decoding_mode = "constrained".into();
                d2.raw_output = serde_json::to_string(&cir).unwrap_or_else(|_| "{}".into());
            } else {
                d2.raw_output = "{".into();
            }
            d2
        } else {
            draft.clone()
        };
        let adm = admit_draft_session(&c.to_public(), &eff, AdmissionMode::Witness, z3);
        let to = eff.error.is_some() || adm.total_latency_ms > deadline_ms as f64;
        timeouts += usize::from(to);
        syn_err += usize::from(!adm.syntax_valid);
        lats.push(adm.total_latency_ms);
        let sel = |timed_out: bool| FrozenSelection {
            cluster_id: c.cluster_id.clone(),
            selector_label: r.key.clone(),
            syntax_valid: adm.syntax_valid,
            admitted: adm.admitted && !timed_out,
            status: adm.status.clone(),
            proposal: adm.parsed_proposal.clone(),
            selected_class_id: None,
            timed_out,
            total_latency_ms: adm.total_latency_ms,
            detail: adm.detail.clone(),
        };
        let sc = score_selection_against_cluster(c, &sel(to), deadline_ms, z3);
        let su = score_selection_against_cluster(c, &sel(eff.error.is_some()), u64::MAX, z3);
        ok_n += usize::from(sc.verified_success);
        wa_n += usize::from(sc.wrong_admission);
        if !c.stratum.is_groundable() && sc.admitted {
            ctrl_n += 1;
        }
        unc_ok += usize::from(su.verified_success);
        outs.push(sc.verified_success);
    }
    Ok((
        make_summary(
            r,
            clusters.len(),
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

pub(crate) fn score_sansio(
    r: &DiscoveredRung,
    tasks: &[&SansIoTask],
    deadline_ms: u64,
) -> Result<(X46RungScoreSummary, Vec<bool>)> {
    let by_id = load_drafts_map(&r.drafts_path)?;
    let (mut ok_n, mut unc_ok, mut syn_err, mut timeouts, mut comp, mut pure, mut pass) =
        (0, 0, 0, 0, 0, 0, 0);
    let (mut outs, mut lats) = (
        Vec::with_capacity(tasks.len()),
        Vec::with_capacity(tasks.len()),
    );
    for t in tasks {
        let draft = by_id
            .get(t.task_id)
            .with_context(|| format!("{} missing {}", r.key, t.task_id))?;
        let err = draft.error.is_some();
        let to = err || draft.latency_ms > deadline_ms as f64;
        timeouts += usize::from(to);
        lats.push(draft.latency_ms);
        let g = if err {
            SansIoGradeResult {
                compiled: false,
                pure_sansio: true,
                tests_passed: false,
                detail: "draft error".into(),
                latency_ms: 0.0,
            }
        } else {
            grade_sansio_rust_code(t, &draft.raw_output, 5_000)
        };
        comp += usize::from(g.compiled);
        pure += usize::from(g.pure_sansio);
        pass += usize::from(g.tests_passed);
        if !err && !g.compiled {
            syn_err += 1;
        }
        let raw_ok = !err && g.compiled && g.pure_sansio && g.tests_passed;
        let joint = raw_ok && !to;
        unc_ok += usize::from(raw_ok);
        ok_n += usize::from(joint);
        outs.push(joint);
    }
    Ok((
        make_summary(
            r,
            tasks.len(),
            ok_n,
            0,
            0,
            unc_ok,
            syn_err,
            0,
            0,
            timeouts,
            comp,
            pure,
            pass,
            p95_latency_ms(&lats),
        ),
        outs,
    ))
}
