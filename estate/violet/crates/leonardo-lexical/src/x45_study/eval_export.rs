//! Study X-45 evaluation prompt & `100%` sanity exporter (`export-x45-eval`):
//! - `544` worlds (`128` TrainFit + `128` TrainHoldout + `32` Calib32 + `256` Confirm256) `typed_obs` sanity
//! - `24/24` live `rustc` Sans-I/O gold sanity
//! - `20` strictly public `"violet-x45-study-prompts-v1"` JSONs + `sanity_receipt.json` + `eval_manifest.json`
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

use crate::benchmark::{Split, generate_split};
use crate::cir::{DescriptorBoolProjection, DescriptorProposal, SpecFrameDescriptor};
use crate::surface_ir::{CompactSirProposal, LowerOutcome, eval_surface_ir, lower_to_core_cir};
use crate::x44_bridge::{AdapterError, AsOfEvidencePacket, FrameAmendment, FrameCollisionDecision, FrameCollisionPolicy};
use crate::x44_study::export::{RetrieverSubsetMetrics, X44StudyPromptCase, X44StudyPromptsDoc};
use crate::x44_study::worlds::{
    T_CORR, T_HIST, T_POST, T_WITHDRAW, X44World, X44WorldKind,
    default_authority_policy, generate_calib32_worlds, generate_confirm256_worlds,
};
use crate::x44_study::{RetrievalMode, StudyDomain};

use super::frames_x45::{
    X45Representation, format_x45_single_rule_prompt, json_schema_for_x45_domain,
    sansio_system_prompt, system_prompt_for_x45_domain,
};
use super::packet_norm::retrieve_and_normalize_world;
use super::sansio_swe::{SansIoTask, all_sansio_tasks, grade_sansio_rust_code, holdout_sansio_tasks, train_sansio_tasks};
use super::worlds_x45::{generate_train_fit128_worlds, generate_train_holdout128_worlds};

pub type X45StudyPromptCase = X44StudyPromptCase;
pub type X45StudyPromptsDoc = X44StudyPromptsDoc;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X45StudySanityReceipt {
    pub schema: String,
    pub trainfit_worlds: usize,
    pub trainholdout_worlds: usize,
    pub calib_worlds: usize,
    pub confirm256_worlds: usize,
    pub total_worlds: usize,
    pub bitemporal_passed: usize,
    pub retrieval_budget_passed: usize,
    pub compact_sir_z3_varisat_passed: usize,
    pub compact_sir_z3_varisat_total: usize,
    pub frame_collision_passed: usize,
    pub frame_collision_total: usize,
    pub sansio_gold_passed: usize,
    pub sansio_gold_total: usize,
    pub max_durable_bytes: usize,
    pub max_visible_read_bytes: usize,
    pub max_normalized_packet_bytes: usize,
    pub sanity_rate: f64,
    pub passed: bool,
    pub failures: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X45EvalManifest {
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

pub fn run_x45_study_sanity(
    tf: &[X44World], th: &[X44World], cal: &[X44World], c256: &[X44World],
) -> Result<X45StudySanityReceipt> {
    let mut z3_by_dom = BTreeMap::new();
    for d in StudyDomain::ALL {
        let desc = d.descriptor();
        z3_by_dom.insert(d, Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2())?);
    }
    let policy = default_authority_policy();
    let (mut bt_ok_n, mut ret_ok_n, mut sir_ok_n, mut sir_tot, mut fc_ok_n, mut fc_tot) = (0, 0, 0, 0, 0, 0);
    let (mut max_dur, mut max_vis, mut max_norm) = (0usize, 0usize, 0usize);
    let mut failures = Vec::new();

    for w in tf.iter().chain(th).chain(cal).chain(c256) {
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

        let mut ret_ok = true;
        for mode in RetrievalMode::ALL {
            let (r, norm_p) = retrieve_and_normalize_world(w, mode, &policy, X45Representation::CompactSir)?;
            let tot_dur = store_dur + r.metrics.durable_index_bytes;
            max_dur = max_dur.max(tot_dur);
            max_vis = max_vis.max(r.metrics.visible_read_bytes).max(r.packet.len());
            max_norm = max_norm.max(norm_p.len());
            if tot_dur > MAX_DURABLE_STATE_BYTES || r.metrics.visible_read_bytes > MAX_VISIBLE_READ_BYTES || norm_p.len() > MAX_VISIBLE_READ_BYTES {
                ret_ok = false;
                failures.push(format!("{}: budget exceeded ({mode:?})", w.cluster_id));
            }
            if r.summary.target_session_hit && !norm_p.contains(&w.rule_prose) {
                ret_ok = false;
                failures.push(format!("{}: normalized packet missing rule_prose ({mode:?})", w.cluster_id));
            }
        }
        if ret_ok { ret_ok_n += 1; }

        if w.kind.expects_ground() {
            sir_tot += 1;
            match verify_compact_world(w, &desc, val_hist.as_ref().ok(), val_post.as_ref().ok(), z3_by_dom.get_mut(&w.domain).expect("z3")) {
                Ok(()) => sir_ok_n += 1,
                Err(e) => failures.push(format!("{}: {e}", w.cluster_id)),
            }
        } else if w.kind == X44WorldKind::IntegrityFrameCollision {
            fc_tot += 1;
            if verify_collision(w, &desc, &store, &pkt_post)? { fc_ok_n += 1; }
            else { failures.push(format!("{}: frame collision failed", w.cluster_id)); }
        }
    }

    let sio_tasks = all_sansio_tasks();
    let mut sio_ok = 0usize;
    for t in &sio_tasks {
        let g = grade_sansio_rust_code(t, t.gold_fn, 5_000);
        if g.compiled && g.pure_sansio && g.tests_passed { sio_ok += 1; }
        else { failures.push(format!("sansio {}: {}", t.task_id, g.detail)); }
    }

    let total_worlds = tf.len() + th.len() + cal.len() + c256.len();
    let passed_n = bt_ok_n + ret_ok_n + sir_ok_n + fc_ok_n + sio_ok;
    let total_n = total_worlds * 2 + sir_tot + fc_tot + sio_tasks.len();
    let sanity_rate = if total_n == 0 { 0.0 } else { passed_n as f64 / total_n as f64 };
    let passed = failures.is_empty() && passed_n == total_n && max_dur <= MAX_DURABLE_STATE_BYTES && max_vis <= MAX_VISIBLE_READ_BYTES && max_norm <= MAX_VISIBLE_READ_BYTES;

    Ok(X45StudySanityReceipt {
        schema: "violet-x45-study-sanity-v1".into(), trainfit_worlds: tf.len(), trainholdout_worlds: th.len(),
        calib_worlds: cal.len(), confirm256_worlds: c256.len(), total_worlds, bitemporal_passed: bt_ok_n,
        retrieval_budget_passed: ret_ok_n, compact_sir_z3_varisat_passed: sir_ok_n, compact_sir_z3_varisat_total: sir_tot,
        frame_collision_passed: fc_ok_n, frame_collision_total: fc_tot, sansio_gold_passed: sio_ok,
        sansio_gold_total: sio_tasks.len(), max_durable_bytes: max_dur, max_visible_read_bytes: max_vis,
        max_normalized_packet_bytes: max_norm, sanity_rate, passed, failures,
    })
}

fn verify_compact_world(
    w: &X44World, desc: &SpecFrameDescriptor, val_hist: Option<&BTreeMap<String, SmtVal>>,
    val_post: Option<&BTreeMap<String, SmtVal>>, z3: &mut Z3Session,
) -> Result<()> {
    let compact = CompactSirProposal::from_surface_wire(&w.gold_wire);
    let sir = compact.to_surface_ir(desc).map_err(|e| anyhow::anyhow!(e))?;
    let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, desc) else { bail!("CompactSir lowering failed"); };
    for v in [val_hist, val_post].into_iter().flatten() {
        let a = eval_surface_ir(&sir, desc, v).map_err(|e| anyhow::anyhow!(e))?;
        let b = lowered.descriptor_proposal.eval_spec(desc, v).map_err(|e| anyhow::anyhow!(e))?;
        let c = w.gold_direct_dnf.eval_spec(desc, v).map_err(|e| anyhow::anyhow!(e))?;
        if a != b || a != c { bail!("valuation mismatch: sir={a}, lowered={b}, direct={c}"); }
    }
    let spec = DescriptorProposal::build_diff_smt_spec(&lowered.descriptor_proposal, &w.gold_direct_dnf, desc).map_err(|e| anyhow::anyhow!(e))?;
    let (rep, _, _) = z3.verify_diff_with_models(
        FrameVersion::v1(1), (sir.content_digest(), sir.content_digest()), &spec,
        |u| desc.eval_domain(u), |u| lowered.descriptor_proposal.eval_spec(desc, u).unwrap_or(false),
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

fn verify_collision(w: &X44World, desc: &SpecFrameDescriptor, store: &TwoClockStore, pkt_post: &AsOfEvidencePacket) -> Result<bool> {
    let fc = w.frame_collision.as_ref().context("missing frame_collision")?;
    let coll = FrameCollisionPolicy::new(&fc.distinguishing_var.name, [&fc.authority_key]);
    let e0 = matches!(coll.evaluate(desc, pkt_post, None), FrameCollisionDecision::AbstainUnmodeled { epoch: 1, .. });
    let f1 = desc.amend_with_var(fc.distinguishing_var.clone(), &fc.authority_key).map_err(|e| anyhow::anyhow!(e))?;
    let auth_am = FrameAmendment::build(desc, &f1, fc.distinguishing_var.clone(), &fc.authority_key);
    let pkt_e1 = AsOfEvidencePacket::from_two_clock_store(&f1, store, &w.subject, T_POST, T_POST, None)?;
    let e1 = matches!(coll.evaluate(&f1, &pkt_e1, Some(&auth_am)), FrameCollisionDecision::Grounded { epoch: 2, .. });
    Ok(e0 && e1)
}

fn domain_maps(repr: X45Representation) -> (BTreeMap<String, String>, BTreeMap<String, Value>) {
    let (mut sys, mut sch) = (BTreeMap::new(), BTreeMap::new());
    for d in StudyDomain::ALL {
        sys.insert(d.frame_id().into(), system_prompt_for_x45_domain(d, repr));
        sch.insert(d.frame_id().into(), json_schema_for_x45_domain(d, repr));
    }
    (sys, sch)
}

fn build_sansio_doc(split: Split, subset: &str, tasks: &[&SansIoTask]) -> X45StudyPromptsDoc {
    let dummy_schema = json_schema_for_x45_domain(StudyDomain::AccessControl, X45Representation::DirectDnf);
    let system_prompts = BTreeMap::from([("rust_sansio_v1".into(), sansio_system_prompt().into())]);
    let schemas = BTreeMap::from([("rust_sansio_v1".into(), dummy_schema.clone())]);
    let cases = tasks.iter().map(|t| X45StudyPromptCase { cluster_id: t.task_id.into(), domain: "rust_sansio_v1".into(), user_prompt: t.user_prompt.into() }).collect();
    X45StudyPromptsDoc {
        schema: "violet-x45-study-prompts-v1".into(), split, subset: subset.into(),
        representation: "shared".into(), retriever: "none".into(), cir_json_schema: dummy_schema,
        system_prompts, schemas, cases,
    }
}

fn save_prompt_doc(
    out_dir: &Path, key: &str, doc: &X45StudyPromptsDoc,
    paths: &mut BTreeMap<String, String>, shas: &mut BTreeMap<String, String>, counts: &mut BTreeMap<String, usize>,
) -> Result<()> {
    let p = out_dir.join(format!("prompts_{key}.json"));
    shas.insert(key.into(), write_json_sha(&p, doc)?);
    paths.insert(key.into(), p.display().to_string());
    counts.insert(key.into(), doc.cases.len());
    Ok(())
}

pub fn export_x45_eval(out_dir: &Path) -> Result<X45EvalManifest> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let (tf, th, cal, c256) = (
        generate_train_fit128_worlds(), generate_train_holdout128_worlds(),
        generate_calib32_worlds(), generate_confirm256_worlds(),
    );
    let sanity = run_x45_study_sanity(&tf, &th, &cal, &c256)?;
    let sanity_sha = write_json_sha(&out_dir.join("sanity_receipt.json"), &sanity)?;
    if !sanity.passed || (sanity.sanity_rate - 1.0).abs() > 1e-12 {
        bail!("X-45 sanity FAILED ({:.2}%): {:?}", sanity.sanity_rate * 100.0, sanity.failures);
    }

    let policy = default_authority_policy();
    let (mut paths, mut shas, mut counts, mut ret_metrics) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), Vec::new());
    for (subset, split, worlds) in [
        ("trainfit", Split::Train, &tf), ("trainholdout", Split::Train, &th),
        ("calib", Split::Train, &cal), ("confirm256", Split::Confirm, &c256),
    ] {
        for mode in RetrievalMode::ALL {
            for repr in X45Representation::ALL {
                let (mut cases, mut per_w) = (Vec::with_capacity(worlds.len()), Vec::with_capacity(worlds.len()));
                let (mut hits, mut syn_t, mut syn_h, mut m_dur, mut m_vis, mut m_pkt) = (0, 0, 0, 0, 0, 0);
                for w in worlds {
                    let (r, prompt) = retrieve_and_normalize_world(w, mode, &policy, repr)?;
                    hits += usize::from(r.summary.target_session_hit);
                    if w.is_synonym_world { syn_t += 1; syn_h += usize::from(r.summary.target_session_hit); }
                    m_dur = m_dur.max(r.summary.durable_index_bytes);
                    m_vis = m_vis.max(r.summary.visible_read_bytes);
                    m_pkt = m_pkt.max(prompt.len());
                    cases.push(X45StudyPromptCase { cluster_id: w.cluster_id.clone(), domain: w.domain.frame_id().into(), user_prompt: prompt });
                    per_w.push(r.summary);
                }
                if repr == X45Representation::CompactSir {
                    ret_metrics.push(RetrieverSubsetMetrics {
                        subset: subset.into(), mode, total_worlds: worlds.len(), target_hits: hits,
                        synonym_worlds: syn_t, synonym_target_hits: syn_h,
                        max_durable_index_bytes: m_dur, max_visible_read_bytes: m_vis, max_packet_bytes: m_pkt, per_world: per_w,
                    });
                }
                let (system_prompts, schemas) = domain_maps(repr);
                let doc = X45StudyPromptsDoc {
                    schema: "violet-x45-study-prompts-v1".into(), split, subset: subset.into(),
                    representation: repr.as_str().into(), retriever: mode.as_str().into(),
                    cir_json_schema: schemas[StudyDomain::AccessControl.frame_id()].clone(), system_prompts, schemas, cases,
                };
                save_prompt_doc(out_dir, &format!("{subset}_{}_{}", mode.as_str(), repr.as_str()), &doc, &mut paths, &mut shas, &mut counts)?;
            }
        }
    }

    for repr in X45Representation::ALL {
        let (system_prompts, schemas) = domain_maps(repr);
        let cases = generate_split(Split::Confirm).into_iter().map(|c| {
            let up = format_x45_single_rule_prompt(
                StudyDomain::AccessControl, &c.domain_context, &c.source_prose, repr,
            );
            X45StudyPromptCase { cluster_id: c.cluster_id, domain: StudyDomain::AccessControl.frame_id().into(), user_prompt: up }
        }).collect();
        let doc = X45StudyPromptsDoc {
            schema: "violet-x45-study-prompts-v1".into(), split: Split::Confirm, subset: "legacy_confirm".into(),
            representation: repr.as_str().into(), retriever: "none".into(),
            cir_json_schema: schemas[StudyDomain::AccessControl.frame_id()].clone(), system_prompts, schemas, cases,
        };
        save_prompt_doc(out_dir, &format!("legacy_confirm_{}", repr.as_str()), &doc, &mut paths, &mut shas, &mut counts)?;
    }

    for (key, split, subset, tasks) in [
        ("sansio_train", Split::Train, "sansio_train", train_sansio_tasks()),
        ("sansio_holdout", Split::Confirm, "sansio_holdout", holdout_sansio_tasks()),
    ] {
        save_prompt_doc(out_dir, key, &build_sansio_doc(split, subset, &tasks), &mut paths, &mut shas, &mut counts)?;
    }

    let ret_sha = write_json_sha(&out_dir.join("world_retrieval_metrics.json"), &ret_metrics)?;
    let frame_digests = StudyDomain::ALL.into_iter().map(|d| (d.frame_id().into(), d.descriptor().digest_hex())).collect();
    let manifest = X45EvalManifest {
        schema: "violet-x45-study-eval-manifest-v1".into(), sanity_receipt_sha256: sanity_sha,
        retrieval_metrics_sha256: ret_sha, frame_digests, prompts_paths: paths, prompts_sha256: shas, prompts_counts: counts,
    };
    let _ = write_json_sha(&out_dir.join("eval_manifest.json"), &manifest)?;
    Ok(manifest)
}
