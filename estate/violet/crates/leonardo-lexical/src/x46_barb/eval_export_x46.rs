//! Study X-46 unified-envelope evaluation exporter (`export-x46-eval`):
//! exports `Direct-DNF`, `CompactSir`, and `H46a` prompts over identical `[TRUSTED ...]` / `Frame:`
//! envelopes across `544` worlds + `64` `Legacy-Confirm` + `SansIO-Train`/`Holdout`/`Bench-48`.
#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::benchmark::{Split, generate_split};
use crate::x44_study::export::{RetrieverSubsetMetrics, X44StudyPromptCase, X44StudyPromptsDoc};
use crate::x44_study::worlds::{
    X44World, default_authority_policy, generate_calib32_worlds, generate_confirm256_worlds,
};
use crate::x44_study::{RetrievalMode, StudyDomain};
use crate::x45_study::eval_export::run_x45_study_sanity;
use crate::x45_study::frames_x45::{X45Representation, format_unified_rule_envelope};
use crate::x45_study::packet_norm::retrieve_and_normalize_world;
use crate::x45_study::sansio_swe::{holdout_sansio_tasks, train_sansio_tasks};
use crate::x45_study::worlds_x45::{
    generate_train_fit128_worlds, generate_train_holdout128_worlds,
};

use super::eval_export_types::{
    ExportSink, build_sansio_doc, domain_maps, verify_h46a_world_parity, write_json_sha,
};
pub use super::eval_export_types::{
    X46EvalExportConfig, X46EvalManifest, X46EvalRepr, X46EvalSanityReceipt,
};
use super::sansio_bench48::{
    audit_bench48_zero_overlap, sansio_bench48_tasks, verify_bench48_gold_offline,
};

pub fn export_x46_eval(out_dir: &Path, cfg: &X46EvalExportConfig) -> Result<X46EvalManifest> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let (tf, th, cal, c256) = (
        generate_train_fit128_worlds(),
        generate_train_holdout128_worlds(),
        generate_calib32_worlds(),
        generate_confirm256_worlds(),
    );
    let x45_sanity = run_x45_study_sanity(&tf, &th, &cal, &c256)?;
    let all_w: Vec<&X44World> = tf.iter().chain(&th).chain(&cal).chain(&c256).collect();
    let (h46a_checked, h46a_passed) = verify_h46a_world_parity(&all_w)?;
    let bench48_overlap = audit_bench48_zero_overlap()?;
    let bench48_gold_passed = if cfg.verify_bench48_gold {
        Some(verify_bench48_gold_offline(cfg.bench48_timeout_ms)?.passed)
    } else {
        None
    };
    let sanity = X46EvalSanityReceipt {
        schema: "violet-x46-eval-sanity-v1".into(),
        passed: x45_sanity.passed && h46a_checked == h46a_passed,
        x45_sanity,
        h46a_worlds_checked: h46a_checked,
        h46a_worlds_passed: h46a_passed,
        bench48_overlap,
        bench48_gold_passed,
        bench48_gold_total: 48,
    };
    let sanity_sha = write_json_sha(&out_dir.join("sanity_receipt_x46.json"), &sanity)?;
    if !sanity.passed {
        bail!("X-46 eval sanity FAILED");
    }

    let policy = default_authority_policy();
    let (mut sink, mut ret_metrics) = (ExportSink::default(), Vec::new());
    for (subset, split, worlds) in [
        ("trainfit", Split::Train, &tf),
        ("trainholdout", Split::Train, &th),
        ("calib", Split::Train, &cal),
        ("confirm256", Split::Confirm, &c256),
    ] {
        for mode in RetrievalMode::ALL {
            let mut base_packets: Vec<(String, String, String)> = Vec::with_capacity(worlds.len());
            let mut per_w = Vec::with_capacity(worlds.len());
            let (mut hits, mut syn_t, mut syn_h, mut m_dur, mut m_vis, mut m_pkt) =
                (0, 0, 0, 0, 0, 0);
            for w in worlds {
                let (r, prompt_sir) =
                    retrieve_and_normalize_world(w, mode, &policy, X45Representation::CompactSir)?;
                let envelope = prompt_sir
                    .rsplit_once("\nExtract authoritative post-correction rule")
                    .map(|(head, _)| head.to_string())
                    .context("unified envelope delimiter missing")?;
                hits += usize::from(r.summary.target_session_hit);
                if w.is_synonym_world {
                    syn_t += 1;
                    syn_h += usize::from(r.summary.target_session_hit);
                }
                m_dur = m_dur.max(r.summary.durable_index_bytes);
                m_vis = m_vis.max(r.summary.visible_read_bytes);
                m_pkt = m_pkt.max(prompt_sir.len());
                base_packets.push((
                    w.cluster_id.clone(),
                    w.domain.frame_id().to_string(),
                    envelope,
                ));
                per_w.push(r.summary);
            }
            ret_metrics.push(RetrieverSubsetMetrics {
                subset: subset.into(),
                mode,
                total_worlds: worlds.len(),
                target_hits: hits,
                synonym_worlds: syn_t,
                synonym_target_hits: syn_h,
                max_durable_index_bytes: m_dur,
                max_visible_read_bytes: m_vis,
                max_packet_bytes: m_pkt,
                per_world: per_w,
            });
            for repr in X46EvalRepr::ALL {
                let (system_prompts, schemas) = domain_maps(repr);
                let cases = base_packets
                    .iter()
                    .map(|(cid, dom, env)| X44StudyPromptCase {
                        cluster_id: cid.clone(),
                        domain: dom.clone(),
                        user_prompt: format!(
                            "{env}\nExtract authoritative post-correction rule and output {} JSON:",
                            repr.target_name()
                        ),
                    })
                    .collect();
                let doc = X44StudyPromptsDoc {
                    schema: "violet-x46-study-prompts-v1".into(),
                    split,
                    subset: subset.into(),
                    representation: repr.as_str().into(),
                    retriever: mode.as_str().into(),
                    cir_json_schema: schemas[StudyDomain::AccessControl.frame_id()].clone(),
                    system_prompts,
                    schemas,
                    cases,
                };
                sink.save(
                    out_dir,
                    &format!("{subset}_{}_{}", mode.as_str(), repr.as_str()),
                    &doc,
                )?;
            }
        }
    }

    let (acc_desc, legacy) = (
        StudyDomain::AccessControl.descriptor(),
        generate_split(Split::Confirm),
    );
    for repr in X46EvalRepr::ALL {
        let (system_prompts, schemas) = domain_maps(repr);
        let cases = legacy
            .iter()
            .map(|c| {
                let pkt = format!(
                    "[TRUSTED spec_root] Domain: {}. {}",
                    c.domain_context, c.source_prose
                );
                X44StudyPromptCase {
                    cluster_id: c.cluster_id.clone(),
                    domain: StudyDomain::AccessControl.frame_id().into(),
                    user_prompt: format_unified_rule_envelope(&pkt, &acc_desc, repr.target_name()),
                }
            })
            .collect();
        let doc = X44StudyPromptsDoc {
            schema: "violet-x46-study-prompts-v1".into(),
            split: Split::Confirm,
            subset: "legacy_confirm".into(),
            representation: repr.as_str().into(),
            retriever: "none".into(),
            cir_json_schema: schemas[StudyDomain::AccessControl.frame_id()].clone(),
            system_prompts,
            schemas,
            cases,
        };
        sink.save(out_dir, &format!("legacy_confirm_{}", repr.as_str()), &doc)?;
    }

    for (key, split, subset, tasks) in [
        (
            "sansio_train",
            Split::Train,
            "sansio_train",
            train_sansio_tasks(),
        ),
        (
            "sansio_holdout",
            Split::Confirm,
            "sansio_holdout",
            holdout_sansio_tasks(),
        ),
        (
            "sansio_bench48",
            Split::Confirm,
            "sansio_bench48",
            sansio_bench48_tasks(),
        ),
    ] {
        sink.save(out_dir, key, &build_sansio_doc(split, subset, &tasks))?;
    }

    let ret_sha = write_json_sha(
        &out_dir.join("world_retrieval_metrics_x46.json"),
        &ret_metrics,
    )?;
    let frame_digests = StudyDomain::ALL
        .into_iter()
        .map(|d| (d.frame_id().into(), d.descriptor().digest_hex()))
        .collect();
    let manifest = X46EvalManifest {
        schema: "violet-x46-eval-manifest-v1".into(),
        sanity_receipt_sha256: sanity_sha,
        retrieval_metrics_sha256: ret_sha,
        frame_digests,
        prompts_paths: sink.paths,
        prompts_sha256: sink.shas,
        prompts_counts: sink.counts,
        prompts_representations: sink.reprs,
    };
    let _ = write_json_sha(&out_dir.join("eval_manifest_x46.json"), &manifest)?;
    Ok(manifest)
}
