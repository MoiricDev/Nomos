//! Strict terminal-state + opening-gate scorer (`score-x44-screen`) across all 4 frozen arms,
//! 5 prompt views (`alpha_direct` inverse-mapped!), `menu3`, shadow `F-185`, and per-panel
//! qualifying common residuals (`OPEN_X44` iff `panel_a >= 4 && panel_b >= 4` else `HOLD_X44`).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};

use crate::admission::{AdmissionMode, AdmissionStatus, FrozenAdmission, admit_draft_session};
use crate::b0_lexical::FrozenDraft;
use crate::cir::{CirProposal, domain_smt2, public_smt_vars};
use crate::x41::eval::{X41ArmSummary, X41ClusterScore, score_selection_against_cluster, summarize_arm};
use crate::x41::selector::FrozenSelection;
use crate::x44_bridge::{ShadowF185Input, evaluate_shadow_f185_batch};

use super::frames::parse_alpha_direct_to_legacy;
use super::roots::{X44Root, generate_x44_screen_roots};
pub use super::score_menu::{
    AlphaDirectVsBoundDelta, Menu3ViewSummary, PanelResidualSummary, ShadowF185ScreenReport,
    load_and_score_menu3_file,
};
use super::{X44Panel, X44PromptView, X44RootKind};

pub const X44_K1_ARMS: [&str; 4] = [
    "x39-15b-full",
    "theta0-sft1",
    "arm1-verifier-sft",
    "arm2-rloo",
];
pub const X44_MENU3_ARMS: [&str; 2] = ["x39-15b-full", "theta0-sft1"];
pub const X44_MENU3_VIEWS: [&str; 2] = ["canonical", "raw"];

#[derive(Deserialize)]
struct DraftsDoc {
    drafts: Vec<FrozenDraft>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44ScreenReport {
    pub schema: String,
    pub deadline_ms: u64,
    pub k1_summaries: BTreeMap<String, X41ArmSummary>,
    pub alpha_direct_vs_bound: Vec<AlphaDirectVsBoundDelta>,
    pub menu3_summaries: BTreeMap<String, Menu3ViewSummary>,
    pub shadow_f185: ShadowF185ScreenReport,
    pub panel_a: PanelResidualSummary,
    pub panel_b: PanelResidualSummary,
    pub opening_verdict: String,
}

struct K1ViewScored {
    summary: X41ArmSummary,
    scores: BTreeMap<String, X41ClusterScore>,
    admissions: BTreeMap<String, FrozenAdmission>,
}

fn load_drafts_map(path: &Path) -> Result<BTreeMap<String, FrozenDraft>> {
    let raw = fs::read(path).with_context(|| format!("read drafts {}", path.display()))?;
    let doc: DraftsDoc =
        serde_json::from_slice(&raw).with_context(|| format!("parse drafts {}", path.display()))?;
    Ok(doc.drafts.into_iter().map(|d| (d.cluster_id.clone(), d)).collect())
}

fn admit_k1_draft(
    root: &X44Root,
    draft: &FrozenDraft,
    view: X44PromptView,
    z3: &mut Z3Session,
) -> FrozenAdmission {
    let pub_case = root.to_canonical_public();
    if matches!(view, X44PromptView::AlphaDirectPanelA | X44PromptView::AlphaDirectPanelB) {
        if draft.error.is_some() {
            return admit_draft_session(&pub_case, draft, AdmissionMode::Witness, z3);
        }
        let allow_extract = draft.decoding_mode == "free";
        match parse_alpha_direct_to_legacy(&draft.raw_output, root.panel, allow_extract) {
            Ok(mapped) => {
                let mut canonical_draft = draft.clone();
                canonical_draft.decoding_mode = "constrained".into();
                canonical_draft.raw_output =
                    serde_json::to_string(&mapped).unwrap_or_else(|_| "{}".into());
                admit_draft_session(&pub_case, &canonical_draft, AdmissionMode::Witness, z3)
            }
            Err(e) => FrozenAdmission {
                cluster_id: root.cluster_id.clone(),
                model_id: draft.model_id.clone(),
                decoding_mode: draft.decoding_mode.clone(),
                admission_mode: AdmissionMode::Witness,
                syntax_valid: false,
                admitted: false,
                status: AdmissionStatus::RejectedSyntax,
                detail: format!("alpha_direct inverse-map error: {e}"),
                parsed_proposal: None,
                draft_latency_ms: draft.latency_ms,
                admission_latency_ms: 0.0,
                total_latency_ms: draft.latency_ms,
                separating_witness: None,
                varisat_checked: false,
                z3_checked: false,
            },
        }
    } else {
        admit_draft_session(&pub_case, draft, AdmissionMode::Witness, z3)
    }
}

fn score_k1_view(
    arm_id: &str,
    view: X44PromptView,
    path: &Path,
    roots: &[X44Root],
    deadline_ms: u64,
    z3: &mut Z3Session,
) -> Result<K1ViewScored> {
    let by_id = load_drafts_map(path)?;
    let subset: Vec<&X44Root> = match view {
        X44PromptView::AlphaDirectPanelA => roots.iter().filter(|r| r.panel == X44Panel::PanelA).collect(),
        X44PromptView::AlphaDirectPanelB => roots.iter().filter(|r| r.panel == X44Panel::PanelB).collect(),
        _ => roots.iter().collect(),
    };

    let mut score_vec = Vec::with_capacity(subset.len());
    let mut scores = BTreeMap::new();
    let mut admissions = BTreeMap::new();
    let label = format!("{arm_id}/{}", view.as_str());

    for root in subset {
        let draft = by_id
            .get(&root.cluster_id)
            .with_context(|| format!("{label} missing cluster_id `{}`", root.cluster_id))?;
        let adm = admit_k1_draft(root, draft, view, z3);
        let timed_out = adm.status == AdmissionStatus::RejectedTimeoutOrError
            || adm.total_latency_ms > deadline_ms as f64;
        let sel = FrozenSelection {
            cluster_id: root.cluster_id.clone(),
            selector_label: label.clone(),
            syntax_valid: adm.syntax_valid,
            admitted: adm.admitted && !timed_out,
            status: adm.status.clone(),
            proposal: adm.parsed_proposal.clone(),
            selected_class_id: None,
            timed_out,
            total_latency_ms: adm.total_latency_ms,
            detail: adm.detail.clone(),
        };
        let sc = score_selection_against_cluster(&root.to_benchmark_cluster(), &sel, deadline_ms, z3);
        scores.insert(root.cluster_id.clone(), sc.clone());
        admissions.insert(root.cluster_id.clone(), adm);
        score_vec.push(sc);
    }

    let summary = summarize_arm(&label, &score_vec, None, None);
    Ok(K1ViewScored { summary, scores, admissions })
}

/// Score all frozen `X-44-Screen` runs under `<runs_dir>/x44-screen-<arm>/`, write reports to
/// `<out_dir>`, and compute Astra's binding opening verdict (`OPEN_X44` vs `HOLD_X44`).
pub fn score_x44_screen(runs_dir: &Path, deadline_ms: u64, out_dir: &Path) -> Result<X44ScreenReport> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let roots = generate_x44_screen_roots();
    let mut z3 = Z3Session::verify_default(public_smt_vars(), domain_smt2())
        .context("initialize Z3Session for score-x44-screen")?;

    let mut k1_scored: BTreeMap<(String, X44PromptView), K1ViewScored> = BTreeMap::new();
    let mut k1_summaries = BTreeMap::new();
    for arm in X44_K1_ARMS {
        let arm_dir = runs_dir.join(format!("x44-screen-{arm}"));
        for view in X44PromptView::ALL {
            let path = arm_dir.join(format!("drafts_{arm}_{}_k1.json", view.as_str()));
            let scored = score_k1_view(arm, view, &path, &roots, deadline_ms, &mut z3)?;
            k1_summaries.insert(format!("{arm}/{}", view.as_str()), scored.summary.clone());
            k1_scored.insert((arm.to_string(), view), scored);
        }
    }

    let mut menu3_summaries = BTreeMap::new();
    for arm in X44_MENU3_ARMS {
        let arm_dir = runs_dir.join(format!("x44-screen-{arm}"));
        for view in X44_MENU3_VIEWS {
            let path = arm_dir.join(format!("menu3_{arm}_{view}.json"));
            let msum = load_and_score_menu3_file(arm, view, &path, &roots, deadline_ms, &mut z3)?;
            menu3_summaries.insert(format!("{arm}/{view}"), msum);
        }
    }

    // Record direct-vs-bound delta per arm and per panel.
    let mut alpha_direct_vs_bound = Vec::new();
    for arm in X44_K1_ARMS {
        let bound = &k1_scored[&(arm.to_string(), X44PromptView::AlphaBound)];
        for (panel, dview) in [
            (X44Panel::PanelA, X44PromptView::AlphaDirectPanelA),
            (X44Panel::PanelB, X44PromptView::AlphaDirectPanelB),
        ] {
            let direct = &k1_scored[&(arm.to_string(), dview)];
            let g_roots: Vec<&X44Root> = roots
                .iter()
                .filter(|r| r.panel == panel && r.kind == X44RootKind::SufficientUnique)
                .collect();
            let d_pass = g_roots
                .iter()
                .filter(|r| direct.scores[&r.cluster_id].verified_success)
                .count();
            let b_pass = g_roots
                .iter()
                .filter(|r| bound.scores[&r.cluster_id].verified_success)
                .count();
            let n = g_roots.len().max(1) as f64;
            alpha_direct_vs_bound.push(AlphaDirectVsBoundDelta {
                arm_id: arm.into(),
                panel,
                groundable_n: g_roots.len(),
                alpha_direct_pass: d_pass,
                alpha_bound_pass: b_pass,
                direct_minus_bound_pp: ((d_pass as f64 - b_pass as f64) / n) * 100.0,
            });
        }
    }

    // Shadow F-185 on theta0-sft1 (`canonical` primary vs `alpha_bound` shadow) + menu3 disagreement.
    let t0_can = &k1_scored[&("theta0-sft1".to_string(), X44PromptView::Canonical)];
    let t0_bnd = &k1_scored[&("theta0-sft1".to_string(), X44PromptView::AlphaBound)];
    let shadow_inputs: Vec<ShadowF185Input> = roots
        .iter()
        .map(|r| {
            let p_adm = &t0_can.admissions[&r.cluster_id];
            let s_adm = &t0_bnd.admissions[&r.cluster_id];
            let p_sc = &t0_can.scores[&r.cluster_id];
            ShadowF185Input {
                root_id: r.cluster_id.clone(),
                primary: p_adm
                    .parsed_proposal
                    .clone()
                    .unwrap_or_else(CirProposal::abstain_ambiguous),
                shadow: s_adm
                    .parsed_proposal
                    .clone()
                    .unwrap_or_else(CirProposal::abstain_ambiguous),
                primary_admitted: p_sc.admitted,
                primary_correct: if p_sc.admitted { Some(p_sc.verified_success) } else { None },
                root_is_groundable: r.kind.is_groundable_in_epoch_e(),
                missing_observable: r.kind == X44RootKind::FrameCollision,
                resolvable_from_authorized_source: r.kind == X44RootKind::SufficientUnique,
            }
        })
        .collect();
    let (_shadow_recs, shadow_sum) = evaluate_shadow_f185_batch(&shadow_inputs, &mut z3);
    let t0_m_can = &menu3_summaries["theta0-sft1/canonical"];
    let t0_m_raw = &menu3_summaries["theta0-sft1/raw"];
    let shadow_f185 = ShadowF185ScreenReport {
        two_view_canonical_vs_alpha_bound: shadow_sum,
        theta0_menu3_canonical_divergent: t0_m_can.divergent_menu_count,
        theta0_menu3_canonical_q_ge_2: t0_m_can.q_ge_2_count,
        theta0_menu3_raw_divergent: t0_m_raw.divergent_menu_count,
        theta0_menu3_raw_q_ge_2: t0_m_raw.q_ge_2_count,
    };

    let panel_a = compute_panel_residuals(X44Panel::PanelA, &roots, &k1_scored, &menu3_summaries);
    let panel_b = compute_panel_residuals(X44Panel::PanelB, &roots, &k1_scored, &menu3_summaries);
    let opening_verdict = if panel_a.meets_gate_ge_4 && panel_b.meets_gate_ge_4 {
        "OPEN_X44"
    } else {
        "HOLD_X44"
    }
    .to_string();

    let report = X44ScreenReport {
        schema: "violet-x44-screen-report-v1".into(),
        deadline_ms,
        k1_summaries,
        alpha_direct_vs_bound,
        menu3_summaries,
        shadow_f185,
        panel_a,
        panel_b,
        opening_verdict,
    };
    let report_raw = serde_json::to_string_pretty(&report)? + "\n";
    fs::write(out_dir.join("x44_screen_report.json"), &report_raw)?;
    Ok(report)
}

fn compute_panel_residuals(
    panel: X44Panel,
    roots: &[X44Root],
    k1: &BTreeMap<(String, X44PromptView), K1ViewScored>,
    menu3: &BTreeMap<String, Menu3ViewSummary>,
) -> PanelResidualSummary {
    let m_x39_can: BTreeMap<&str, _> = menu3["x39-15b-full/canonical"]
        .per_root.iter().map(|r| (r.cluster_id.as_str(), r)).collect();
    let m_t0_can: BTreeMap<&str, _> = menu3["theta0-sft1/canonical"]
        .per_root.iter().map(|r| (r.cluster_id.as_str(), r)).collect();
    let m_x39_raw: BTreeMap<&str, _> = menu3["x39-15b-full/raw"]
        .per_root.iter().map(|r| (r.cluster_id.as_str(), r)).collect();
    let m_t0_raw: BTreeMap<&str, _> = menu3["theta0-sft1/raw"]
        .per_root.iter().map(|r| (r.cluster_id.as_str(), r)).collect();

    let (mut g_tot, mut q_ids, mut u_ids, mut raw_ids) = (0usize, Vec::new(), Vec::new(), Vec::new());
    for r in roots.iter().filter(|r| r.panel == panel && r.kind == X44RootKind::SufficientUnique) {
        g_tot += 1;
        let id = r.cluster_id.as_str();
        let all_k1_can_fail = X44_K1_ARMS
            .iter()
            .all(|a| !k1[&(a.to_string(), X44PromptView::Canonical)].scores[id].verified_success);
        let x39_mc = m_x39_can[id];
        let t0_mc = m_t0_can[id];
        let menu_can_sel_fail =
            !x39_mc.vote_passed && !x39_mc.lexcov_passed && !t0_mc.vote_passed && !t0_mc.lexcov_passed;
        if all_k1_can_fail && menu_can_sel_fail {
            q_ids.push(r.cluster_id.clone());
            if !x39_mc.union_recoverable && !t0_mc.union_recoverable {
                u_ids.push(r.cluster_id.clone());
            }
        }
        let all_k1_raw_fail = X44_K1_ARMS
            .iter()
            .all(|a| !k1[&(a.to_string(), X44PromptView::Raw)].scores[id].verified_success);
        let x39_mr = m_x39_raw[id];
        let t0_mr = m_t0_raw[id];
        if all_k1_raw_fail
            && !x39_mr.vote_passed
            && !x39_mr.lexcov_passed
            && !t0_mr.vote_passed
            && !t0_mr.lexcov_passed
        {
            raw_ids.push(r.cluster_id.clone());
        }
    }
    let qualifying = q_ids.len();
    PanelResidualSummary {
        panel,
        groundable_total: g_tot,
        qualifying_common_residuals: qualifying,
        qualifying_root_ids: q_ids,
        qualifying_union_strict: u_ids.len(),
        qualifying_union_strict_ids: u_ids,
        qualifying_raw_residuals: raw_ids.len(),
        qualifying_raw_root_ids: raw_ids,
        meets_gate_ge_4: qualifying >= 4,
    }
}
