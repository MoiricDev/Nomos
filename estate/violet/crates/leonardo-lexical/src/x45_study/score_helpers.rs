//! Helpers for `score-x45-study`: dynamic slot discovery, representation auto-detection,
//! `CompactSirProposal` + `Direct-DNF` decoding, Witness Z3+Varisat gate, and shadow `F-185`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use leonardo_core::{DiffClass, FrameVersion};
use leonardo_verify::bitemporal::{engine::TwoClockStore, types::AdmissionOutcome};
use leonardo_verify::{ceremony::DifferentialEngine, z3_adapter::SmtVal, z3_pool::Z3Session};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::b0_lexical::FrozenDraft;
use crate::cir::{DescriptorBoolProjection, DescriptorProposal, ProposalStatus, SpecFrameDescriptor};
use crate::surface_ir::{LowerOutcome, lower_to_core_cir, parse_compact_sir_proposal};
use crate::x44_bridge::{AdapterError, AsOfEvidencePacket};
use crate::x44_study::frames::{StudyDomain, extract_balanced_json, parse_direct_dnf_for_descriptor};
use crate::x44_study::stats::{X44PairedContrast, X44PromotionGate, X44ShadowF185Summary};
use crate::x44_study::worlds::{T_HIST, T_POST, T_WITHDRAW, X44World, default_authority_policy};

use super::frames_x45::X45Representation;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X45ScoreSplit {
    Trainfit,
    Trainholdout,
    Calib,
    Confirm256,
    LegacyConfirm,
    SansioTrain,
    SansioHoldout,
}

impl X45ScoreSplit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trainfit => "trainfit",
            Self::Trainholdout => "trainholdout",
            Self::Calib => "calib",
            Self::Confirm256 => "confirm256",
            Self::LegacyConfirm => "legacy_confirm",
            Self::SansioTrain => "sansio_train",
            Self::SansioHoldout => "sansio_holdout",
        }
    }

    pub fn slot_prefix(self) -> &'static str {
        match self {
            Self::Trainfit => "x45-study-trainfit-",
            Self::Trainholdout => "x45-study-trainholdout-",
            Self::Calib => "x45-study-calib-",
            Self::Confirm256 => "x45-study-confirm256-",
            Self::LegacyConfirm => "x45-study-legacy-confirm-",
            Self::SansioTrain => "x45-study-sansio-train-",
            Self::SansioHoldout => "x45-study-sansio-holdout-",
        }
    }

    pub fn suffixes(self) -> Vec<(&'static str, Option<&'static str>)> {
        match self {
            Self::Trainfit => vec![("trainfit_lexical", Some("lexical")), ("trainfit_hybrid", Some("hybrid"))],
            Self::Trainholdout => vec![("trainholdout_lexical", Some("lexical")), ("trainholdout_hybrid", Some("hybrid"))],
            Self::Calib => vec![("calib_lexical", Some("lexical")), ("calib_hybrid", Some("hybrid"))],
            Self::Confirm256 => vec![("confirm256_lexical", Some("lexical")), ("confirm256_hybrid", Some("hybrid"))],
            Self::LegacyConfirm => vec![("legacy_confirm", None)],
            Self::SansioTrain => vec![("sansio_train", None)],
            Self::SansioHoldout => vec![("sansio_holdout", None)],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X45ArmEvalSummary {
    pub arm_key: String,
    pub representation: String,
    pub total_roots: usize,
    pub joint_successes: usize,
    pub joint_success_rate: f64,
    pub wrong_admissions: usize,
    pub control_failures: usize,
    pub uncensored_ok: usize,
    pub uncensored_wa: usize,
    pub uncensored_ctrl: usize,
    pub syntax_errors: usize,
    pub out_of_contract_dnf_overflow: usize,
    pub out_of_contract_other: usize,
    pub timeouts: usize,
    pub compiled_count: usize,
    pub pure_sansio_count: usize,
    pub tests_passed_count: usize,
    pub p95_latency_ms: f64,
    pub p95_within_2500ms: bool,
    pub h1_sufficiency_ge_231: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X45StudyReport {
    pub schema: String,
    pub split: X45ScoreSplit,
    pub deadline_ms: u64,
    pub arm_summaries: BTreeMap<String, X45ArmEvalSummary>,
    pub contrasts: Vec<X44PairedContrast>,
    pub promotion_gate: Option<X44PromotionGate>,
    pub shadow_f185: Option<X44ShadowF185Summary>,
}

#[derive(Deserialize)]
struct DraftsDoc { drafts: Vec<FrozenDraft> }

pub struct DiscoveredArmDrafts {
    pub arm_id: String,
    pub arm_key: String,
    pub retriever: Option<String>,
    pub drafts_path: PathBuf,
    pub repr: X45Representation,
}

pub fn load_drafts_map(path: &Path) -> Result<BTreeMap<String, FrozenDraft>> {
    let doc: DraftsDoc = serde_json::from_slice(&fs::read(path).with_context(|| format!("read {}", path.display()))?)?;
    Ok(doc.drafts.into_iter().map(|d| (d.cluster_id.clone(), d)).collect())
}

pub fn discover_slot_drafts(runs_dir: &Path, split: X45ScoreSplit) -> Result<Vec<DiscoveredArmDrafts>> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(runs_dir).with_context(|| format!("read_dir {}", runs_dir.display()))? {
        let entry = entry?;
        let p = entry.path();
        if !p.is_dir() { continue; }
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(arm_id) = name.strip_prefix(split.slot_prefix()) && !arm_id.is_empty() {
            dirs.push((arm_id.to_string(), p));
        }
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::new();
    for (arm_id, slot_dir) in dirs {
        let rcpt_repr = read_receipt_repr(&slot_dir);
        for (suffix, ret_opt) in split.suffixes() {
            let dp = slot_dir.join(format!("drafts_{arm_id}_{suffix}.json"));
            if !dp.exists() { continue; }
            let repr = rcpt_repr.unwrap_or_else(|| infer_repr_from_drafts(&dp, &arm_id));
            let arm_key = match ret_opt {
                Some(r) => format!("{arm_id}/{r}"),
                None => arm_id.clone(),
            };
            out.push(DiscoveredArmDrafts {
                arm_id: arm_id.clone(),
                arm_key,
                retriever: ret_opt.map(str::to_string),
                drafts_path: dp,
                repr,
            });
        }
    }
    Ok(out)
}

fn read_receipt_repr(slot_dir: &Path) -> Option<X45Representation> {
    let raw = fs::read(slot_dir.join("receipt.json")).ok()?;
    let val: Value = serde_json::from_slice(&raw).ok()?;
    match val.get("representation").and_then(|v| v.as_str()) {
        Some("compact_sir") => Some(X45Representation::CompactSir),
        Some("direct_dnf") => Some(X45Representation::DirectDnf),
        _ => None,
    }
}

fn infer_repr_from_drafts(drafts_path: &Path, arm_id: &str) -> X45Representation {
    if let Ok(bytes) = fs::read(drafts_path) && let Ok(doc) = serde_json::from_slice::<DraftsDoc>(&bytes) {
        for d in &doc.drafts {
            if let Ok(v) = serde_json::from_str::<Value>(d.raw_output.trim()) && let Some(obj) = v.as_object() {
                if obj.contains_key("s") && obj.contains_key("b") { return X45Representation::CompactSir; }
                if obj.contains_key("status") && obj.contains_key("rule_dnf") { return X45Representation::DirectDnf; }
            }
        }
    }
    if arm_id.contains("compact") || arm_id.contains("sir") { X45Representation::CompactSir } else { X45Representation::DirectDnf }
}

pub fn decode_x45_candidate(
    draft: &FrozenDraft, repr: X45Representation, desc: &SpecFrameDescriptor,
) -> (Option<DescriptorProposal>, bool, bool) {
    let allow_ext = draft.decoding_mode == "free";
    match repr {
        X45Representation::DirectDnf => (parse_direct_dnf_for_descriptor(&draft.raw_output, desc, allow_ext).ok(), false, false),
        X45Representation::CompactSir => {
            let wire = parse_compact_sir_proposal(&draft.raw_output).or_else(|_| {
                if allow_ext {
                    extract_balanced_json(draft.raw_output.trim()).ok_or_else(|| "no json".into()).and_then(parse_compact_sir_proposal)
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

pub fn witness_admit_descriptor(dp: &DescriptorProposal, desc: &SpecFrameDescriptor, z3: &mut Z3Session) -> bool {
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

pub fn check_world_bitemporal(w: &X44World, desc: &SpecFrameDescriptor) -> Result<(bool, Option<BTreeMap<String, SmtVal>>)> {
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

pub struct ShadowArmView<'a> {
    pub key: &'a str,
    pub proposals: &'a [Option<DescriptorProposal>],
    pub admitted: &'a [bool],
    pub outcomes: &'a [bool],
}

pub fn compute_shadow_f185(
    primary: &ShadowArmView<'_>,
    shadow: &ShadowArmView<'_>,
    worlds: &[X44World],
    z3_by_dom: &mut BTreeMap<StudyDomain, Z3Session>,
) -> X44ShadowF185Summary {
    let (mut dis, mut wit, mut w_prev, mut a_lost, mut p_adm, mut p_wrong, mut sg_adm, mut sg_wrong) = (0, 0, 0, 0, 0, 0, 0, 0);
    for (i, w) in worlds.iter().enumerate() {
        let (desc, z3) = (w.domain.descriptor(), z3_by_dom.get_mut(&w.domain).expect("z3"));
        let (differ, has_wit) = match (&primary.proposals[i], &shadow.proposals[i]) {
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
        if primary.admitted[i] {
            p_adm += 1; let wrong = !primary.outcomes[i]; p_wrong += usize::from(wrong);
            if differ { if wrong { w_prev += 1; } else if w.kind.expects_ground() { a_lost += 1; } }
            else { sg_adm += 1; sg_wrong += usize::from(wrong); }
        }
    }
    let pe = if p_adm == 0 { 0.0 } else { p_wrong as f64 / p_adm as f64 };
    let se = if sg_adm == 0 { 0.0 } else { sg_wrong as f64 / sg_adm as f64 };
    X44ShadowF185Summary {
        primary_arm: primary.key.into(), shadow_arm: shadow.key.into(), total_roots: worlds.len(),
        disagreements_total: dis, replayable_witness_count: wit, wrong_admissions_prevented: w_prev,
        groundable_answers_lost: a_lost, primary_selective_error: pe, shadow_gate_selective_error: se,
        matched_coverage_error_reduction: pe - se,
    }
}
