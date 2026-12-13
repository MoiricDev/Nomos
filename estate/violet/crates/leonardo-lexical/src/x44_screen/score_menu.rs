//! `menu3` quotienting, union recoverability, selector accuracy, and disagreement metrics
//! for `score-x44-screen`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};

use crate::admission::{AdmissionMode, admit_draft_session};
use crate::b0_lexical::FrozenDraft;
use crate::x41::eval::{X41ClusterScore, score_selection_against_cluster};
use crate::x41::quotient::{quotient_menu_case, should_invoke_witness_judge};
use crate::x41::selector::{FrozenSelection, SelectorKind, select_from_quotient};
use crate::x41::types::{X41MenuCaseRecord, X41RawDraft};

use super::X44Panel;
use super::roots::X44Root;

#[derive(Deserialize)]
pub struct X44Menu3File {
    pub cases: Vec<X44Menu3Case>,
}

#[derive(Deserialize)]
pub struct X44Menu3Case {
    pub cluster_id: String,
    pub drafts: Vec<FrozenDraft>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AlphaDirectVsBoundDelta {
    pub arm_id: String,
    pub panel: X44Panel,
    pub groundable_n: usize,
    pub alpha_direct_pass: usize,
    pub alpha_bound_pass: usize,
    pub direct_minus_bound_pp: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PanelResidualSummary {
    pub panel: X44Panel,
    pub groundable_total: usize,
    pub qualifying_common_residuals: usize,
    pub qualifying_root_ids: Vec<String>,
    pub qualifying_union_strict: usize,
    pub qualifying_union_strict_ids: Vec<String>,
    pub qualifying_raw_residuals: usize,
    pub qualifying_raw_root_ids: Vec<String>,
    pub meets_gate_ge_4: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShadowF185ScreenReport {
    pub two_view_canonical_vs_alpha_bound: crate::x44_bridge::ShadowF185Summary,
    pub theta0_menu3_canonical_divergent: usize,
    pub theta0_menu3_canonical_q_ge_2: usize,
    pub theta0_menu3_raw_divergent: usize,
    pub theta0_menu3_raw_q_ge_2: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Menu3PerRootOutcome {
    pub cluster_id: String,
    pub panel: X44Panel,
    pub groundable: bool,
    pub q_ground: usize,
    pub divergent: bool,
    pub union_recoverable: bool,
    pub vote_passed: bool,
    pub lexcov_passed: bool,
    pub vote_wrong_admission: bool,
    pub lexcov_wrong_admission: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Menu3ViewSummary {
    pub arm_id: String,
    pub view: String,
    pub total_roots: usize,
    pub groundable_roots: usize,
    pub union_recoverable_groundable: usize,
    pub vote_pass_groundable: usize,
    pub lexcov_pass_groundable: usize,
    pub vote_pass_overall: usize,
    pub lexcov_pass_overall: usize,
    pub vote_wrong_admissions: usize,
    pub lexcov_wrong_admissions: usize,
    pub q_ge_2_count: usize,
    pub divergent_menu_count: usize,
    pub per_root: Vec<Menu3PerRootOutcome>,
}

pub fn load_and_score_menu3_file(
    arm_id: &str,
    view: &str,
    path: &Path,
    roots: &[X44Root],
    deadline_ms: u64,
    z3: &mut Z3Session,
) -> Result<Menu3ViewSummary> {
    let raw = fs::read(path).with_context(|| format!("read menu3 {}", path.display()))?;
    let doc: X44Menu3File =
        serde_json::from_slice(&raw).with_context(|| format!("parse menu3 {}", path.display()))?;
    let by_id: BTreeMap<String, Vec<FrozenDraft>> = doc
        .cases
        .into_iter()
        .map(|c| (c.cluster_id, c.drafts))
        .collect();

    let mut per_root = Vec::with_capacity(roots.len());
    let (mut groundable_roots, mut union_rec_g) = (0usize, 0usize);
    let (mut vote_g, mut lex_g, mut vote_all, mut lex_all) = (0usize, 0usize, 0usize, 0usize);
    let (mut vote_bad, mut lex_bad, mut q_ge_2, mut divergent_cnt) = (0usize, 0usize, 0usize, 0usize);

    let temps = [0.0, 0.7, 0.9];
    for root in roots {
        let drafts = by_id.get(&root.cluster_id).with_context(|| {
            format!("menu3 {arm_id}/{view} missing cluster_id `{}`", root.cluster_id)
        })?;
        let pub_case = root.to_canonical_public();
        let cluster = root.to_benchmark_cluster();

        let mut raw_drafts = Vec::with_capacity(drafts.len());
        let mut wall_ms = 0.0f64;
        let mut any_pass = false;

        for (i, d) in drafts.iter().enumerate() {
            let adm = admit_draft_session(&pub_case, d, AdmissionMode::Witness, z3);
            wall_ms += adm.total_latency_ms;
            let sel_i = FrozenSelection {
                cluster_id: root.cluster_id.clone(),
                selector_label: format!("{arm_id}_{view}_d{i}"),
                syntax_valid: adm.syntax_valid,
                admitted: adm.admitted && adm.total_latency_ms <= deadline_ms as f64,
                status: adm.status.clone(),
                proposal: adm.parsed_proposal.clone(),
                selected_class_id: None,
                timed_out: d.error.is_some() || adm.total_latency_ms > deadline_ms as f64,
                total_latency_ms: adm.total_latency_ms,
                detail: adm.detail.clone(),
            };
            let sc_i: X41ClusterScore = score_selection_against_cluster(&cluster, &sel_i, deadline_ms, z3);
            any_pass |= sc_i.verified_success;
            raw_drafts.push(X41RawDraft {
                draft_index: i,
                temperature: temps.get(i).copied().unwrap_or(0.9),
                seed: 1000 + i as u64,
                draft: d.clone(),
                admission: adm,
            });
        }

        let q = quotient_menu_case(&pub_case, &raw_drafts, deadline_ms, z3);
        let rec = X41MenuCaseRecord {
            cluster_id: root.cluster_id.clone(),
            drafts: raw_drafts,
            quotient: q.clone(),
            judge: None,
            menu_wall_ms: wall_ms,
        };
        let sel_vote = select_from_quotient(&pub_case, &rec, SelectorKind::Vote, deadline_ms);
        let sel_lex = select_from_quotient(&pub_case, &rec, SelectorKind::LexCoverage, deadline_ms);
        let sc_vote = score_selection_against_cluster(&cluster, &sel_vote, deadline_ms, z3);
        let sc_lex = score_selection_against_cluster(&cluster, &sel_lex, deadline_ms, z3);

        let is_g = root.kind.is_groundable_in_epoch_e();
        let divergent = should_invoke_witness_judge(&q);
        if q.q_ground >= 2 {
            q_ge_2 += 1;
        }
        if divergent {
            divergent_cnt += 1;
        }
        if is_g {
            groundable_roots += 1;
            union_rec_g += usize::from(any_pass);
            vote_g += usize::from(sc_vote.verified_success);
            lex_g += usize::from(sc_lex.verified_success);
        }
        vote_all += usize::from(sc_vote.verified_success);
        lex_all += usize::from(sc_lex.verified_success);
        vote_bad += usize::from(sc_vote.wrong_admission);
        lex_bad += usize::from(sc_lex.wrong_admission);

        per_root.push(Menu3PerRootOutcome {
            cluster_id: root.cluster_id.clone(),
            panel: root.panel,
            groundable: is_g,
            q_ground: q.q_ground,
            divergent,
            union_recoverable: any_pass,
            vote_passed: sc_vote.verified_success,
            lexcov_passed: sc_lex.verified_success,
            vote_wrong_admission: sc_vote.wrong_admission,
            lexcov_wrong_admission: sc_lex.wrong_admission,
        });
    }

    Ok(Menu3ViewSummary {
        arm_id: arm_id.into(),
        view: view.into(),
        total_roots: roots.len(),
        groundable_roots,
        union_recoverable_groundable: union_rec_g,
        vote_pass_groundable: vote_g,
        lexcov_pass_groundable: lex_g,
        vote_pass_overall: vote_all,
        lexcov_pass_overall: lex_all,
        vote_wrong_admissions: vote_bad,
        lexcov_wrong_admissions: lex_bad,
        q_ge_2_count: q_ge_2,
        divergent_menu_count: divergent_cnt,
        per_root,
    })
}
