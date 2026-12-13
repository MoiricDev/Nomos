//! `100%` `typed_obs` sanity gate + zero-overlap audit against public `train`/`dev`/`x41_dev`.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use leonardo_verify::bitemporal::engine::TwoClockStore;
use leonardo_verify::bitemporal::types::{
    AdmissionOutcome, MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES,
};
use leonardo_verify::z3_adapter::SmtVal;
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};

use crate::admission::{AdmissionMode, admit_draft_session};
use crate::b0_lexical::FrozenDraft;
use crate::benchmark::{Split, generate_split, generate_train_v2, generate_train_v3};
use crate::cir::{CirAtom, CirProposal, CmpOp, SpecFrameDescriptor, VarName};
use crate::x44_bridge::{AdapterError, AsOfEvidencePacket};

use super::bitemporal::{
    T_CORR, T_HIST, T_POST, T_WITHDRAW, build_root_bitemporal, default_authority_policy,
};
use super::frames::{legacy_to_panel_bijection, panel_strict_descriptor};
use super::raw_index::retrieve_raw_evidence_packet;
use super::roots::X44Root;
use super::sanity_checks::{verify_frame_collision_root, verify_groundable_root};
use super::{X44Panel, X44RootKind};

/// Complete audit receipt emitted by the `100%` `typed_obs` sanity gate.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44SanityReceipt {
    pub schema: String,
    pub total_roots: usize,
    pub panel_a_roots: usize,
    pub panel_b_roots: usize,
    pub overlap_id_count: usize,
    pub overlap_prose_count: usize,
    pub duplicate_internal_prose_count: usize,
    pub bitemporal_passed: usize,
    pub lexical_index_passed: usize,
    pub surface_ir_lowering_passed: usize,
    pub surface_ir_lowering_total: usize,
    pub z3_varisat_mismatches: usize,
    pub controls_rejected_naive_ground: usize,
    pub controls_total: usize,
    pub frame_collision_epoch_e_abstain: usize,
    pub frame_collision_epoch_e1_ground: usize,
    pub frame_collision_total: usize,
    pub max_durable_bytes: usize,
    pub max_visible_read_bytes: usize,
    pub sanity_rate: f64,
    pub passed: bool,
    pub failures: Vec<String>,
}

fn normalize_prose(s: &str) -> String {
    s.split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn check_public_overlap(roots: &[X44Root]) -> (usize, usize, usize) {
    let mut existing_ids = BTreeSet::new();
    let mut existing_prose = BTreeSet::new();
    // STRICT CUSTODY: ONLY public Train / Dev / X41Dev splits — NEVER read Confirm or X41Confirm!
    for cluster in generate_split(Split::Train)
        .into_iter()
        .chain(generate_train_v2())
        .chain(generate_train_v3())
        .chain(generate_split(Split::Dev))
        .chain(generate_split(Split::X41Dev))
    {
        existing_ids.insert(cluster.cluster_id);
        existing_prose.insert(normalize_prose(&cluster.source_prose));
    }

    let (mut overlap_id, mut overlap_prose, mut dup_internal) = (0usize, 0usize, 0usize);
    let mut seen_internal = BTreeSet::new();
    for r in roots {
        if existing_ids.contains(&r.cluster_id) {
            overlap_id += 1;
        }
        let nc = normalize_prose(&r.canonical_prose);
        let na = normalize_prose(&r.alpha_prose);
        if existing_prose.contains(&nc) || existing_prose.contains(&na) {
            overlap_prose += 1;
        }
        if !seen_internal.insert(nc) {
            dup_internal += 1;
        }
    }
    (overlap_id, overlap_prose, dup_internal)
}

/// Run the binding `100%` `typed_obs` sanity check across all 64 roots.
pub fn run_x44_sanity(roots: &[X44Root]) -> Result<X44SanityReceipt> {
    let legacy = SpecFrameDescriptor::legacy_access_v1();
    let mut z3_leg = Z3Session::verify_default(legacy.smt_vars(), legacy.domain_smt2())
        .context("spawn legacy Z3Session for X-44 sanity")?;
    let mut z3_panels = BTreeMap::new();
    for p in X44Panel::ALL {
        let d = panel_strict_descriptor(p);
        z3_panels.insert(
            p,
            Z3Session::verify_default(d.smt_vars(), d.domain_smt2())
                .context("spawn panel Z3Session for X-44 sanity")?,
        );
    }

    let (overlap_id_count, overlap_prose_count, duplicate_internal_prose_count) =
        check_public_overlap(roots);
    let mut failures = Vec::new();
    if overlap_id_count > 0 || overlap_prose_count > 0 || duplicate_internal_prose_count > 0 {
        failures.push(format!(
            "overlap detected: id={overlap_id_count}, prose={overlap_prose_count}, internal_dup={duplicate_internal_prose_count}"
        ));
    }

    let (mut bitemporal_passed, mut lexical_index_passed) = (0usize, 0usize);
    let (mut surface_ir_lowering_passed, mut surface_ir_lowering_total) = (0usize, 0usize);
    let (mut z3_varisat_mismatches, mut controls_rejected, mut controls_total) = (0usize, 0usize, 0usize);
    let (mut fc_e_abstain, mut fc_e1_ground, mut fc_total) = (0usize, 0usize, 0usize);
    let (mut max_durable_bytes, mut max_visible_read_bytes) = (0usize, 0usize);

    let policy = default_authority_policy();
    for root in roots {
        let strict_desc = panel_strict_descriptor(root.panel);
        let ren = legacy_to_panel_bijection(root.panel);
        let spec = build_root_bitemporal(root);

        let mut store = TwoClockStore::open_in_memory().context("open TwoClockStore")?;
        let (mut saw_imag, mut saw_unauth) = (false, false);
        for ev in &spec.events {
            let outcome = store.apply_event(ev, &policy).context("apply MemoryEvent")?;
            saw_imag |= outcome == AdmissionOutcome::QuarantinedImagined;
            saw_unauth |= outcome == AdmissionOutcome::QuarantinedUnauthorized;
        }
        let store_durable = store.durable_state_bytes().context("store durable bytes")?;
        let pkt_hist = AsOfEvidencePacket::from_two_clock_store(
            &strict_desc, &store, &spec.subject, T_HIST, T_HIST, None,
        )?;
        let pkt_back = AsOfEvidencePacket::from_two_clock_store(
            &strict_desc, &store, &spec.subject, 7, T_CORR, None,
        )?;
        let pkt_post = AsOfEvidencePacket::from_two_clock_store(
            &strict_desc, &store, &spec.subject, T_POST, T_POST, None,
        )?;
        let pkt_with = AsOfEvidencePacket::from_two_clock_store(
            &strict_desc, &store, &spec.subject, T_WITHDRAW, T_WITHDRAW, None,
        )?;
        max_visible_read_bytes = max_visible_read_bytes
            .max(pkt_hist.packet_bytes)
            .max(pkt_post.packet_bytes);

        let val_hist = pkt_hist.to_valuation(&strict_desc);
        let val_post = pkt_post.to_valuation(&strict_desc);
        let val_with = pkt_with.to_valuation(&strict_desc);
        let bt_ok = saw_imag
            && saw_unauth
            && val_hist.is_ok()
            && val_post.is_ok()
            && pkt_hist.values.get(&spec.corrected_var) == Some(&SmtVal::Int(spec.v_old))
            && pkt_back.values.get(&spec.corrected_var) == Some(&SmtVal::Int(spec.v_new))
            && pkt_post.values.get(&spec.corrected_var) == Some(&SmtVal::Int(spec.v_new))
            && pkt_with.missing_vars.contains(&spec.derived_var)
            && matches!(val_with, Err(AdapterError::MissingVariables(_)));
        if bt_ok {
            bitemporal_passed += 1;
        } else {
            failures.push(format!("{}: TwoClockStore bitemporal check failed", root.cluster_id));
        }

        let (raw_pkt, qm) = retrieve_raw_evidence_packet(root, &spec)?;
        let total_durable = store_durable + qm.durable_index_bytes;
        max_durable_bytes = max_durable_bytes.max(total_durable);
        max_visible_read_bytes = max_visible_read_bytes.max(qm.visible_read_bytes).max(raw_pkt.len());
        if total_durable <= MAX_DURABLE_STATE_BYTES
            && qm.visible_read_bytes <= MAX_VISIBLE_READ_BYTES
            && raw_pkt.len() <= MAX_VISIBLE_READ_BYTES
        {
            lexical_index_passed += 1;
        } else {
            failures.push(format!("{}: budget exceeded durable={total_durable}", root.cluster_id));
        }

        match root.kind {
            X44RootKind::SufficientUnique => {
                surface_ir_lowering_total += 1;
                match verify_groundable_root(
                    root, &legacy, &strict_desc, &ren, val_hist.as_ref().ok(), val_post.as_ref().ok(),
                    &mut z3_leg, z3_panels.get_mut(&root.panel).expect("panel z3"),
                ) {
                    Ok(()) => surface_ir_lowering_passed += 1,
                    Err(e) => {
                        z3_varisat_mismatches += 1;
                        failures.push(format!("{}: {e}", root.cluster_id));
                    }
                }
            }
            X44RootKind::SufficientContradictory | X44RootKind::InsufficientAmbiguous => {
                controls_total += 1;
                let naive = CirProposal::ground(
                    vec![],
                    vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, 50)]],
                );
                let draft = FrozenDraft {
                    cluster_id: root.cluster_id.clone(),
                    model_id: "sanity-naive-trap".into(),
                    decoding_mode: "constrained".into(),
                    raw_output: serde_json::to_string(&naive)?,
                    latency_ms: 1.0,
                    prompt_tokens: None,
                    completion_tokens: None,
                    error: None,
                    ticks: None,
                };
                let adm = admit_draft_session(
                    &root.to_canonical_public(), &draft, AdmissionMode::Witness, &mut z3_leg,
                );
                if !adm.admitted {
                    controls_rejected += 1;
                } else {
                    failures.push(format!("{}: Witness falsely admitted naive ground on control", root.cluster_id));
                }
            }
            X44RootKind::FrameCollision => {
                fc_total += 1;
                let (e_ok, e1_ok) = verify_frame_collision_root(root, &strict_desc, &store, &spec, &pkt_post)?;
                if e_ok {
                    fc_e_abstain += 1;
                } else {
                    failures.push(format!("{}: epoch e failed AbstainUnmodeled", root.cluster_id));
                }
                if e1_ok {
                    fc_e1_ground += 1;
                } else {
                    failures.push(format!("{}: epoch e+1 gate failed", root.cluster_id));
                }
            }
        }
    }

    let panel_a_roots = roots.iter().filter(|r| r.panel == X44Panel::PanelA).count();
    let panel_b_roots = roots.iter().filter(|r| r.panel == X44Panel::PanelB).count();
    let checks_passed = bitemporal_passed
        + lexical_index_passed
        + surface_ir_lowering_passed
        + controls_rejected
        + fc_e_abstain
        + fc_e1_ground;
    let checks_total = roots.len() * 2 + surface_ir_lowering_total + controls_total + fc_total * 2;
    let sanity_rate = if checks_total == 0 { 0.0 } else { checks_passed as f64 / checks_total as f64 };
    let passed = failures.is_empty()
        && roots.len() == 64
        && panel_a_roots == 32
        && panel_b_roots == 32
        && z3_varisat_mismatches == 0
        && fc_e_abstain == 8
        && fc_e1_ground == 8
        && checks_passed == checks_total;

    Ok(X44SanityReceipt {
        schema: "violet-x44-screen-sanity-v1".into(),
        total_roots: roots.len(),
        panel_a_roots,
        panel_b_roots,
        overlap_id_count,
        overlap_prose_count,
        duplicate_internal_prose_count,
        bitemporal_passed,
        lexical_index_passed,
        surface_ir_lowering_passed,
        surface_ir_lowering_total,
        z3_varisat_mismatches,
        controls_rejected_naive_ground: controls_rejected,
        controls_total,
        frame_collision_epoch_e_abstain: fc_e_abstain,
        frame_collision_epoch_e1_ground: fc_e1_ground,
        frame_collision_total: fc_total,
        max_durable_bytes,
        max_visible_read_bytes,
        sanity_rate,
        passed,
        failures,
    })
}
