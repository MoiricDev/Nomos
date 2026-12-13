//! `100%` `typed_obs` sanity gate (`sanity_receipt.json`) and strictly public Study X-44
//! prompt exporter (`export-x44-worlds`) for `calib` (32), `confirm256` (256), and
//! `legacy_confirm` (64), plus `world_retrieval_metrics.json` and `worlds_manifest.json`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use leonardo_core::{DiffClass, FrameVersion};
use leonardo_verify::bitemporal::engine::TwoClockStore;
use leonardo_verify::bitemporal::types::{AdmissionOutcome, MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES};
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_adapter::SmtVal;
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::benchmark::{Split, generate_split, system_prompt as legacy_system_prompt, user_prompt as legacy_user_prompt};
use crate::cir::{DescriptorBoolProjection, DescriptorProposal, SpecFrameDescriptor};
use crate::surface_ir::{LowerOutcome, eval_surface_ir, lower_to_core_cir};
use crate::x44_bridge::{AdapterError, AsOfEvidencePacket, FrameAmendment, FrameCollisionDecision, FrameCollisionPolicy};
use super::frames::{StudyDomain, StudyRepresentation, format_rule_user_prompt, json_schema_for_domain, system_prompt_for_domain};
use super::retrieval::{RetrievalMode, WorldRetrievalSummary, retrieve_world_sessions};
use super::worlds::{T_CORR, T_HIST, T_POST, T_WITHDRAW, X44World, X44WorldKind, X44WorldSubset, default_authority_policy, generate_calib32_worlds, generate_confirm256_worlds};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44StudyPromptCase { pub cluster_id: String, pub domain: String, pub user_prompt: String }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44StudyPromptsDoc {
    pub schema: String,
    pub split: Split,
    pub subset: String,
    pub representation: String,
    pub retriever: String,
    pub cir_json_schema: Value,
    pub system_prompts: BTreeMap<String, String>,
    pub schemas: BTreeMap<String, Value>,
    pub cases: Vec<X44StudyPromptCase>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44StudySanityReceipt {
    pub schema: String,
    pub calib_worlds: usize,
    pub confirm256_worlds: usize,
    pub total_worlds: usize,
    pub bitemporal_passed: usize,
    pub retrieval_budget_passed: usize,
    pub surface_ir_z3_varisat_passed: usize,
    pub surface_ir_z3_varisat_total: usize,
    pub frame_collision_passed: usize,
    pub frame_collision_total: usize,
    pub max_durable_bytes: usize,
    pub max_visible_read_bytes: usize,
    pub sanity_rate: f64,
    pub passed: bool,
    pub failures: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RetrieverSubsetMetrics {
    pub subset: String,
    pub mode: RetrievalMode,
    pub total_worlds: usize,
    pub target_hits: usize,
    pub synonym_worlds: usize,
    pub synonym_target_hits: usize,
    pub max_durable_index_bytes: usize,
    pub max_visible_read_bytes: usize,
    pub max_packet_bytes: usize,
    pub per_world: Vec<WorldRetrievalSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44WorldsManifest {
    pub schema: String,
    pub sanity_receipt_sha256: String,
    pub retrieval_metrics_sha256: String,
    pub frame_digests: BTreeMap<String, String>,
    pub prompts_paths: BTreeMap<String, String>,
    pub prompts_sha256: BTreeMap<String, String>,
    pub prompts_counts: BTreeMap<String, usize>,
}

fn write_json_sha<T: Serialize>(path: &Path, val: &T) -> Result<String> {
    let raw = (serde_json::to_string_pretty(val)? + "\n").into_bytes();
    let mut h = Sha256::new();
    h.update(&raw);
    fs::write(path, &raw).with_context(|| format!("write {}", path.display()))?;
    Ok(format!("{:x}", h.finalize()))
}

/// Run the binding `100%` `typed_obs` sanity gate over all `calib32` + `confirm256` worlds.
pub fn run_x44_study_sanity(calib: &[X44World], confirm: &[X44World]) -> Result<X44StudySanityReceipt> {
    let mut z3_by_dom = BTreeMap::new();
    for d in StudyDomain::ALL {
        let desc = d.descriptor();
        z3_by_dom.insert(d, Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2())?);
    }
    let policy = default_authority_policy();
    let (mut bt_ok_n, mut ret_ok_n, mut sir_ok_n, mut sir_tot, mut fc_ok_n, mut fc_tot) = (0, 0, 0, 0, 0, 0);
    let (mut max_dur, mut max_vis) = (0usize, 0usize);
    let mut failures = Vec::new();

    for w in calib.iter().chain(confirm.iter()) {
        let desc = w.domain.descriptor();
        let mut store = TwoClockStore::open_in_memory()?;
        let (mut saw_imag, mut saw_unauth) = (false, false);
        for ev in &w.events {
            let out = store.apply_event(ev, &policy)?;
            saw_imag |= out == AdmissionOutcome::QuarantinedImagined;
            saw_unauth |= out == AdmissionOutcome::QuarantinedUnauthorized;
        }
        let store_dur = store.durable_state_bytes()?;
        let pkt_hist = AsOfEvidencePacket::from_two_clock_store(&desc, &store, &w.subject, T_HIST, T_HIST, None)?;
        let pkt_back = AsOfEvidencePacket::from_two_clock_store(&desc, &store, &w.subject, 7, T_CORR, None)?;
        let pkt_post = AsOfEvidencePacket::from_two_clock_store(&desc, &store, &w.subject, T_POST, T_POST, None)?;
        let pkt_with = AsOfEvidencePacket::from_two_clock_store(&desc, &store, &w.subject, T_WITHDRAW, T_WITHDRAW, None)?;
        max_vis = max_vis.max(pkt_hist.packet_bytes).max(pkt_post.packet_bytes);

        let (val_hist, val_post, val_with) = (pkt_hist.to_valuation(&desc), pkt_post.to_valuation(&desc), pkt_with.to_valuation(&desc));
        let bt_ok = saw_imag && saw_unauth && val_hist.is_ok() && val_post.is_ok()
            && pkt_hist.values.get(&w.corrected_var) == Some(&SmtVal::Int(w.v_old))
            && pkt_back.values.get(&w.corrected_var) == Some(&SmtVal::Int(w.v_new))
            && pkt_post.values.get(&w.corrected_var) == Some(&SmtVal::Int(w.v_new))
            && pkt_with.missing_vars.contains(&w.derived_var)
            && matches!(val_with, Err(AdapterError::MissingVariables(_)));
        if bt_ok { bt_ok_n += 1; } else { failures.push(format!("{}: bitemporal failed", w.cluster_id)); }

        let mut world_ret_ok = true;
        if let Some((_, _, s5_turns)) = w.sessions.iter().find(|(sid, _, _)| sid == &w.target_session_id)
            && s5_turns.iter().any(|t| t.content.len() > 260)
        {
            world_ret_ok = false;
            failures.push(format!("{}: s5 turn exceeds MAX_SNIPPET_BYTES=260", w.cluster_id));
        }
        for mode in RetrievalMode::ALL {
            let r = retrieve_world_sessions(w, mode)?;
            let tot_dur = store_dur + r.metrics.durable_index_bytes;
            max_dur = max_dur.max(tot_dur);
            max_vis = max_vis.max(r.metrics.visible_read_bytes).max(r.packet.len());
            if tot_dur > MAX_DURABLE_STATE_BYTES || r.metrics.visible_read_bytes > MAX_VISIBLE_READ_BYTES || r.packet.len() > MAX_VISIBLE_READ_BYTES {
                world_ret_ok = false;
                failures.push(format!("{}: byte budget exceeded ({mode:?}, dur={tot_dur})", w.cluster_id));
            }
            if r.summary.target_session_hit && !r.packet.contains(&w.rule_prose) {
                world_ret_ok = false;
                failures.push(format!("{}: s5 hit truncated rule_prose ({mode:?})", w.cluster_id));
            }
        }
        if world_ret_ok { ret_ok_n += 1; }

        if w.kind.expects_ground() {
            sir_tot += 1;
            match verify_world_groundable(w, &desc, val_hist.as_ref().ok(), val_post.as_ref().ok(), z3_by_dom.get_mut(&w.domain).expect("z3")) {
                Ok(()) => sir_ok_n += 1,
                Err(e) => failures.push(format!("{}: {e}", w.cluster_id)),
            }
        } else if w.kind == X44WorldKind::IntegrityFrameCollision {
            fc_tot += 1;
            if verify_world_frame_collision(w, &desc, &store, &pkt_post)? { fc_ok_n += 1; }
            else { failures.push(format!("{}: frame collision failed", w.cluster_id)); }
        }
    }

    let total_worlds = calib.len() + confirm.len();
    let passed_n = bt_ok_n + ret_ok_n + sir_ok_n + fc_ok_n;
    let total_n = total_worlds * 2 + sir_tot + fc_tot;
    let sanity_rate = if total_n == 0 { 0.0 } else { passed_n as f64 / total_n as f64 };
    let passed = failures.is_empty() && passed_n == total_n && max_dur <= MAX_DURABLE_STATE_BYTES && max_vis <= MAX_VISIBLE_READ_BYTES;

    Ok(X44StudySanityReceipt {
        schema: "violet-x44-study-sanity-v1".into(), calib_worlds: calib.len(), confirm256_worlds: confirm.len(),
        total_worlds, bitemporal_passed: bt_ok_n, retrieval_budget_passed: ret_ok_n,
        surface_ir_z3_varisat_passed: sir_ok_n, surface_ir_z3_varisat_total: sir_tot,
        frame_collision_passed: fc_ok_n, frame_collision_total: fc_tot,
        max_durable_bytes: max_dur, max_visible_read_bytes: max_vis, sanity_rate, passed, failures,
    })
}

fn verify_world_groundable(
    w: &X44World, desc: &SpecFrameDescriptor, val_hist: Option<&BTreeMap<String, SmtVal>>,
    val_post: Option<&BTreeMap<String, SmtVal>>, z3: &mut Z3Session,
) -> Result<()> {
    let sir = w.gold_wire.to_surface_ir(desc).map_err(|e| anyhow::anyhow!(e))?;
    let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, desc) else { bail!("SurfaceIR failed to lower"); };
    for v in [val_hist, val_post].into_iter().flatten() {
        let a = eval_surface_ir(&sir, desc, v).map_err(|e| anyhow::anyhow!(e))?;
        let b = lowered.descriptor_proposal.eval_spec(desc, v).map_err(|e| anyhow::anyhow!(e))?;
        let c = w.gold_direct_dnf.eval_spec(desc, v).map_err(|e| anyhow::anyhow!(e))?;
        if a != b || a != c { bail!("valuation mismatch: sir={a}, lowered={b}, direct={c}"); }
    }
    let spec = DescriptorProposal::build_diff_smt_spec(&lowered.descriptor_proposal, &w.gold_direct_dnf, desc)
        .map_err(|e| anyhow::anyhow!(e))?;
    let (rep, _, _) = z3.verify_diff_with_models(
        FrameVersion::v1(1), (sir.content_digest(), sir.content_digest()), &spec,
        |u| desc.eval_domain(u),
        |u| lowered.descriptor_proposal.eval_spec(desc, u).unwrap_or(false),
        |u| w.gold_direct_dnf.eval_spec(desc, u).unwrap_or(false),
    )?;
    if rep.diff_class != DiffClass::Equivalent { bail!("Z3 diff mismatch: {:?}", rep.diff_class); }
    let proj = DescriptorBoolProjection::compile(desc, &w.gold_direct_dnf, &w.gold_direct_dnf).map_err(|e| anyhow::anyhow!(e))?;
    let vr = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1), sir.content_digest(), sir.content_digest(),
        &proj.d_circuit, &proj.o_circuit, &proj.n_circuit, None,
    )?;
    if !vr.non_vacuous || vr.diff_class != DiffClass::Equivalent { bail!("Varisat non-vacuity failed"); }
    Ok(())
}

fn verify_world_frame_collision(
    w: &X44World, desc: &SpecFrameDescriptor, store: &TwoClockStore, pkt_post: &AsOfEvidencePacket,
) -> Result<bool> {
    let fc = w.frame_collision.as_ref().context("missing frame_collision")?;
    let coll = FrameCollisionPolicy::new(&fc.distinguishing_var.name, [&fc.authority_key]);
    let e_ok = matches!(coll.evaluate(desc, pkt_post, None), FrameCollisionDecision::AbstainUnmodeled { epoch: 1, .. });
    let f1 = desc.amend_with_var(fc.distinguishing_var.clone(), &fc.authority_key).map_err(|e| anyhow::anyhow!(e))?;
    let auth_am = FrameAmendment::build(desc, &f1, fc.distinguishing_var.clone(), &fc.authority_key);
    let pkt_e1_obs = AsOfEvidencePacket::from_two_clock_store(&f1, store, &w.subject, T_POST, T_POST, None)?;
    let e1_ok = matches!(coll.evaluate(&f1, &pkt_e1_obs, Some(&auth_am)), FrameCollisionDecision::Grounded { epoch: 2, .. });
    Ok(e_ok && e1_ok)
}

fn domain_maps(repr: StudyRepresentation, legacy_override: bool) -> (BTreeMap<String, String>, BTreeMap<String, Value>) {
    let (mut sys, mut sch) = (BTreeMap::new(), BTreeMap::new());
    for d in StudyDomain::ALL {
        let sp = if legacy_override && d == StudyDomain::AccessControl && repr == StudyRepresentation::DirectDnf {
            legacy_system_prompt().to_string()
        } else { system_prompt_for_domain(d, repr) };
        sys.insert(d.frame_id().into(), sp);
        sch.insert(d.frame_id().into(), json_schema_for_domain(d, repr));
    }
    (sys, sch)
}

fn build_world_doc(
    worlds: &[X44World], subset: X44WorldSubset, mode: RetrievalMode, repr: StudyRepresentation, packets: &[String],
) -> X44StudyPromptsDoc {
    let (system_prompts, schemas) = domain_maps(repr, false);
    let target = if repr == StudyRepresentation::DirectDnf { "CirProposal" } else { "SurfaceWireProposal" };
    let cases = worlds.iter().zip(packets).map(|(w, pkt)| {
        let (iv, bv) = (w.domain.int_vars(), w.domain.bool_vars());
        let v0_max = if w.domain == StudyDomain::AccessControl { 5 } else { 100 };
        X44StudyPromptCase {
            cluster_id: w.cluster_id.clone(), domain: w.domain.frame_id().into(),
            user_prompt: format!(
                "{pkt}\n\nFrame: {} (int: {}[0..{v0_max}], {}[0..100], {}[0..100], {}[0..100]; bool: {}, {}, {}, {})\nExtract the authoritative post-correction policy rule (tx=25, ops_root) and output the exact {target} JSON:",
                w.domain.frame_id(), iv[0], iv[1], iv[2], iv[3], bv[0], bv[1], bv[2], bv[3],
            ),
        }
    }).collect();
    X44StudyPromptsDoc {
        schema: "violet-x44-study-prompts-v1".into(),
        split: if subset == X44WorldSubset::Calib { Split::Train } else { Split::Confirm },
        subset: subset.as_str().into(), representation: repr.as_str().into(), retriever: mode.as_str().into(),
        cir_json_schema: schemas[StudyDomain::AccessControl.frame_id()].clone(), system_prompts, schemas, cases,
    }
}

fn build_legacy_confirm_doc(repr: StudyRepresentation) -> X44StudyPromptsDoc {
    let (system_prompts, schemas) = domain_maps(repr, true);
    let cases = generate_split(Split::Confirm).into_iter().map(|c| {
        let up = match repr {
            StudyRepresentation::DirectDnf => legacy_user_prompt(&c.to_public()),
            StudyRepresentation::SurfaceIr => format_rule_user_prompt(StudyDomain::AccessControl, &c.domain_context, &c.source_prose, repr),
        };
        X44StudyPromptCase { cluster_id: c.cluster_id, domain: StudyDomain::AccessControl.frame_id().into(), user_prompt: up }
    }).collect();
    X44StudyPromptsDoc {
        schema: "violet-x44-study-prompts-v1".into(), split: Split::Confirm, subset: "legacy_confirm".into(),
        representation: repr.as_str().into(), retriever: "none".into(),
        cir_json_schema: schemas[StudyDomain::AccessControl.frame_id()].clone(), system_prompts, schemas, cases,
    }
}

/// Run `100%` `typed_obs` sanity gate, export all 10 strictly public prompt files,
/// write `sanity_receipt.json`, `world_retrieval_metrics.json`, and `worlds_manifest.json`.
pub fn export_x44_worlds(out_dir: &Path) -> Result<X44WorldsManifest> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let (calib, confirm) = (generate_calib32_worlds(), generate_confirm256_worlds());
    let sanity = run_x44_study_sanity(&calib, &confirm)?;
    let sanity_sha = write_json_sha(&out_dir.join("sanity_receipt.json"), &sanity)?;
    if !sanity.passed || (sanity.sanity_rate - 1.0).abs() > 1e-12 {
        bail!("X-44 Study typed_obs sanity FAILED ({:.2}%): {:?}", sanity.sanity_rate * 100.0, sanity.failures);
    }

    let (mut paths, mut shas, mut counts, mut ret_metrics) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), Vec::new());
    for (subset, worlds) in [(X44WorldSubset::Calib, &calib), (X44WorldSubset::Confirm256, &confirm)] {
        for mode in RetrievalMode::ALL {
            let (mut packets, mut per_world) = (Vec::with_capacity(worlds.len()), Vec::with_capacity(worlds.len()));
            let (mut hits, mut syn_tot, mut syn_hits, mut m_dur, mut m_vis, mut m_pkt) = (0, 0, 0, 0, 0, 0);
            for w in worlds {
                let r = retrieve_world_sessions(w, mode)?;
                hits += usize::from(r.summary.target_session_hit);
                if w.is_synonym_world { syn_tot += 1; syn_hits += usize::from(r.summary.target_session_hit); }
                m_dur = m_dur.max(r.summary.durable_index_bytes);
                m_vis = m_vis.max(r.summary.visible_read_bytes);
                m_pkt = m_pkt.max(r.summary.packet_bytes);
                packets.push(r.packet);
                per_world.push(r.summary);
            }
            ret_metrics.push(RetrieverSubsetMetrics {
                subset: subset.as_str().into(), mode, total_worlds: worlds.len(), target_hits: hits,
                synonym_worlds: syn_tot, synonym_target_hits: syn_hits,
                max_durable_index_bytes: m_dur, max_visible_read_bytes: m_vis, max_packet_bytes: m_pkt, per_world,
            });
            for repr in StudyRepresentation::ALL {
                let key = format!("{}_{}_{}", subset.as_str(), mode.as_str(), repr.as_str());
                let path = out_dir.join(format!("prompts_{key}.json"));
                let doc = build_world_doc(worlds, subset, mode, repr, &packets);
                shas.insert(key.clone(), write_json_sha(&path, &doc)?);
                paths.insert(key.clone(), path.display().to_string());
                counts.insert(key, doc.cases.len());
            }
        }
    }
    for repr in StudyRepresentation::ALL {
        let key = format!("legacy_confirm_{}", repr.as_str());
        let path = out_dir.join(format!("prompts_{key}.json"));
        let doc = build_legacy_confirm_doc(repr);
        shas.insert(key.clone(), write_json_sha(&path, &doc)?);
        paths.insert(key.clone(), path.display().to_string());
        counts.insert(key, doc.cases.len());
    }

    let ret_sha = write_json_sha(&out_dir.join("world_retrieval_metrics.json"), &ret_metrics)?;
    let frame_digests = StudyDomain::ALL.into_iter().map(|d| (d.frame_id().into(), d.descriptor().digest_hex())).collect();
    let manifest = X44WorldsManifest {
        schema: "violet-x44-study-worlds-manifest-v1".into(), sanity_receipt_sha256: sanity_sha,
        retrieval_metrics_sha256: ret_sha, frame_digests, prompts_paths: paths, prompts_sha256: shas, prompts_counts: counts,
    };
    let _ = write_json_sha(&out_dir.join("worlds_manifest.json"), &manifest)?;
    Ok(manifest)
}
