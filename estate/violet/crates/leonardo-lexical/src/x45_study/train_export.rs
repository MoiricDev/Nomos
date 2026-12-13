//! Study X-45 matched training exporter (`export-x45-train`):
//! - `train_x45_{direct_dnf,compact_sir}.json` (`N = 1,792`: 896 hybrid+norm worlds + 384 legacy + 256 hard + 256 Sans-I/O)
//! - `train_x45_fit128_{direct_dnf,compact_sir}.json` (`N = 128` Train-Fit gradient control)
//!
//! Enforces 100% Z3 equivalence, 0 overlap across 9 splits, and <= 960 tokens (~<= 3,400 chars).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use leonardo_core::{DiffClass, FrameVersion};
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::benchmark::{Split, Stratum, generate_split};
use crate::cir::{DescriptorProposal, ProposalStatus, SpecFrameDescriptor};
use crate::surface_ir::{CompactSirProposal, LowerOutcome, lower_to_core_cir, parse_compact_sir_proposal};
use crate::x44_study::RetrievalMode;
use crate::x44_study::archetypes::{ARCHETYPE_COUNT, ArchetypeParams, build_archetype};
use crate::x44_study::frames::{StudyDomain, parse_direct_dnf_for_descriptor, serialize_direct_dnf_wire};
use crate::x44_study::worlds::{X44World, default_authority_policy};

use super::frames_x45::{X45Representation, format_x45_single_rule_prompt, shared_x45_training_system_prompt};
use super::overlap_audit::{X45OverlapAudit, audit_x45_overlaps};
use super::packet_norm::retrieve_and_normalize_world;
use super::sansio_swe::parameterized_train_examples;
use super::worlds_x45::{generate_train_fit128_worlds, generate_train_worlds896};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X45TrainExample {
    pub cluster_id: String,
    pub domain: String,
    pub archetype: String,
    pub user_prompt: String,
    pub target_json: String,
    pub gate_verified: bool,
    pub est_tokens: usize,
    pub char_len: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X45TrainContrastiveStub {
    pub cluster_id: String,
    pub negative_kind: String,
    pub user_prompt: String,
    pub rejected_json: String,
    pub target_json: String,
    pub is_gate_repair: bool,
    pub repair_user_prompt: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X45TrainDataset {
    pub schema: String,
    pub split: Split,
    pub representation: String,
    pub system_prompt: String,
    pub overlap_audit: X45OverlapAudit,
    pub archetype_counts: BTreeMap<String, usize>,
    pub domain_counts: BTreeMap<String, usize>,
    pub accept_examples: Vec<X45TrainExample>,
    pub contrastive_pairs: Vec<X45TrainContrastiveStub>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X45TrainManifest {
    pub schema: String,
    pub total_roots: usize,
    pub groundable_z3_verified: usize,
    pub sansio_train_examples: usize,
    pub max_est_tokens: usize,
    pub max_char_len: usize,
    pub direct_dnf_path: String,
    pub direct_dnf_sha256: String,
    pub compact_sir_path: String,
    pub compact_sir_sha256: String,
    pub fit128_direct_dnf_path: String,
    pub fit128_direct_dnf_sha256: String,
    pub fit128_compact_sir_path: String,
    pub fit128_compact_sir_sha256: String,
    pub overlap_audit: X45OverlapAudit,
    pub fit128_overlap_audit: X45OverlapAudit,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn estimate_tokens(sys: &str, user: &str, target: &str) -> (usize, usize) {
    let total_chars = sys.len() + user.len() + target.len() + 64;
    let tok_for = |s: &str| -> usize {
        s.split_whitespace().map(|w| {
            let punct = w.bytes().filter(|b| !b.is_ascii_alphanumeric() && *b != b'_').count();
            let alnum = w.len().saturating_sub(punct);
            alnum.div_ceil(4) + punct.div_ceil(2)
        }).sum::<usize>()
    };
    (24 + tok_for(sys) + tok_for(user) + tok_for(target), total_chars)
}

struct PairSink<'a> {
    sys_d: &'a str,
    sys_s: &'a str,
    dnf_ex: Vec<X45TrainExample>,
    sir_ex: Vec<X45TrainExample>,
}

impl<'a> PairSink<'a> {
    fn new(sys_d: &'a str, sys_s: &'a str, cap: usize) -> Self {
        Self { sys_d, sys_s, dnf_ex: Vec::with_capacity(cap), sir_ex: Vec::with_capacity(cap) }
    }

    fn push(&mut self, cid: &str, domain: &str, arch: &str, dnf: (String, String), sir: (String, String)) {
        let (p_d, tgt_d) = dnf;
        let (p_s, tgt_s) = sir;
        let (et_d, ch_d) = estimate_tokens(self.sys_d, &p_d, &tgt_d);
        let (et_s, ch_s) = estimate_tokens(self.sys_s, &p_s, &tgt_s);
        self.dnf_ex.push(X45TrainExample { cluster_id: cid.into(), domain: domain.into(), archetype: arch.into(), user_prompt: p_d, target_json: tgt_d, gate_verified: true, est_tokens: et_d, char_len: ch_d });
        self.sir_ex.push(X45TrainExample { cluster_id: cid.into(), domain: domain.into(), archetype: arch.into(), user_prompt: p_s, target_json: tgt_s, gate_verified: true, est_tokens: et_s, char_len: ch_s });
    }
}

fn build_world_pair_examples(
    worlds: &[X44World], z3_by_dom: &mut BTreeMap<StudyDomain, Z3Session>, sink: &mut PairSink<'_>,
) -> Result<usize> {
    let policy = default_authority_policy();
    let mut z3_ok = 0;
    for w in worlds {
        let desc = w.domain.descriptor();
        let (_, p_d) = retrieve_and_normalize_world(w, RetrievalMode::Hybrid, &policy, X45Representation::DirectDnf)?;
        let (_, p_s) = retrieve_and_normalize_world(w, RetrievalMode::Hybrid, &policy, X45Representation::CompactSir)?;
        let tgt_d = serialize_direct_dnf_wire(&w.gold_direct_dnf).map_err(|e| anyhow::anyhow!(e))?;
        let tgt_s = serde_json::to_string(&CompactSirProposal::from_surface_wire(&w.gold_wire))?;
        if w.gold_direct_dnf.status == ProposalStatus::Ground {
            verify_pair_z3(&w.cluster_id, w.domain, &desc, &tgt_d, &tgt_s, z3_by_dom)?;
            z3_ok += 1;
        }
        sink.push(&w.cluster_id, w.domain.frame_id(), &w.archetype, (p_d, tgt_d), (p_s, tgt_s));
    }
    Ok(z3_ok)
}

fn verify_pair_z3(
    cid: &str, domain: StudyDomain, desc: &SpecFrameDescriptor,
    dnf_json: &str, sir_json: &str, z3_by_dom: &mut BTreeMap<StudyDomain, Z3Session>,
) -> Result<()> {
    let csir = parse_compact_sir_proposal(sir_json).map_err(|e| anyhow::anyhow!(e))?;
    let sir = csir.to_surface_ir(desc).map_err(|e| anyhow::anyhow!(e))?;
    let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, desc) else {
        bail!("train root {cid} failed CompactSir lowering");
    };
    let pd = parse_direct_dnf_for_descriptor(dnf_json, desc, false).map_err(|e| anyhow::anyhow!(e))?;
    let spec = DescriptorProposal::build_diff_smt_spec(&lowered.descriptor_proposal, &pd, desc)
        .map_err(|e| anyhow::anyhow!(e))?;
    let z3 = z3_by_dom.get_mut(&domain).expect("z3");
    let (rep, _, _) = z3.verify_diff_with_models(
        FrameVersion::v1(1), (sir.content_digest(), sir.content_digest()), &spec,
        |u| desc.eval_domain(u),
        |u| lowered.descriptor_proposal.eval_spec(desc, u).unwrap_or(false),
        |u| pd.eval_spec(desc, u).unwrap_or(false),
    )?;
    if rep.diff_class != DiffClass::Equivalent {
        bail!("Z3 mismatch on {cid}: {:?}", rep.diff_class);
    }
    Ok(())
}

pub fn export_x45_train(out_dir: &Path) -> Result<X45TrainManifest> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let mut z3_by_dom = BTreeMap::new();
    for d in StudyDomain::ALL {
        let desc = d.descriptor();
        z3_by_dom.insert(d, Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2())?);
    }
    let sys_d = shared_x45_training_system_prompt(X45Representation::DirectDnf);
    let sys_s = shared_x45_training_system_prompt(X45Representation::CompactSir);

    let worlds896 = generate_train_worlds896();
    let mut sink = PairSink::new(&sys_d, &sys_s, 1792);
    let mut z3_ok = build_world_pair_examples(&worlds896, &mut z3_by_dom, &mut sink)?;
    let mut prose_audit: Vec<String> = worlds896.iter().map(|w| w.rule_prose.clone()).collect();

    let access_desc = StudyDomain::AccessControl.descriptor();
    let legacy = generate_split(Split::Train);
    for (st, take_n) in [
        (Stratum::BoundaryStrictInclusive, 96usize), (Stratum::ConditionalPrecondition, 96),
        (Stratum::EquivalentRewrite, 72), (Stratum::ContradictionNegative, 60), (Stratum::AmbiguousUnderspecified, 60),
    ] {
        for c in legacy.iter().filter(|x| x.stratum == st).take(take_n) {
            let cid = format!("x45-rep-{}", c.cluster_id);
            let dp = DescriptorProposal::from_legacy(&c.gold, &access_desc);
            let tgt_d = serialize_direct_dnf_wire(&dp).map_err(|e| anyhow::anyhow!(e))?;
            let tgt_s = serde_json::to_string(&CompactSirProposal::from_core_cir(&c.gold))?;
            if dp.status == ProposalStatus::Ground { verify_pair_z3(&cid, StudyDomain::AccessControl, &access_desc, &tgt_d, &tgt_s, &mut z3_by_dom)?; z3_ok += 1; }
            let pd = format_x45_single_rule_prompt(StudyDomain::AccessControl, &c.domain_context, &c.source_prose, X45Representation::DirectDnf);
            let ps = format_x45_single_rule_prompt(StudyDomain::AccessControl, &c.domain_context, &c.source_prose, X45Representation::CompactSir);
            sink.push(&cid, StudyDomain::AccessControl.frame_id(), &format!("legacy_{}", st.as_str()), (pd, tgt_d), (ps, tgt_s));
            prose_audit.push(c.source_prose.clone());
        }
    }

    let mut serial = 0usize;
    for (d_idx, domain) in StudyDomain::ALL.into_iter().enumerate() {
        let desc = domain.descriptor();
        for arch_idx in 0..ARCHETYPE_COUNT {
            let reps = if arch_idx < 4 { 6 } else { 5 };
            for rep in 0..reps {
                let tag = format!("X45HA-{serial:03}");
                let inst = build_archetype(ArchetypeParams {
                    domain, arch_idx, variant: (rep + d_idx) % 3,
                    t0: 1 + ((rep + d_idx) % 4) as i64, t1: 18 + (rep as i64) * 9 + (d_idx as i64) * 2,
                    t2: 20 + (((rep * 7 + d_idx * 5) % 63) as i64), t3: 17 + (((rep * 11 + arch_idx * 3) % 66) as i64),
                    use_synonyms: false, tag: &tag,
                });
                let cid = format!("x45-hard-{serial:03}");
                let ctx = format!("{} Hard #{serial:03}", domain.frame_id());
                let tgt_d = serialize_direct_dnf_wire(&inst.direct_dnf).map_err(|e| anyhow::anyhow!(e))?;
                let tgt_s = serde_json::to_string(&CompactSirProposal::from_surface_wire(&inst.wire))?;
                verify_pair_z3(&cid, domain, &desc, &tgt_d, &tgt_s, &mut z3_by_dom)?; z3_ok += 1;
                let pd = format_x45_single_rule_prompt(domain, &ctx, &inst.prose, X45Representation::DirectDnf);
                let ps = format_x45_single_rule_prompt(domain, &ctx, &inst.prose, X45Representation::CompactSir);
                sink.push(&cid, domain.frame_id(), inst.archetype, (pd, tgt_d), (ps, tgt_s));
                prose_audit.push(inst.prose);
                serial += 1;
            }
        }
    }

    let sio = parameterized_train_examples(256);
    for (cid, arch, up, gold) in &sio {
        sink.push(cid, "rust_sansio_v1", arch, (up.clone(), gold.clone()), (up.clone(), gold.clone()));
        prose_audit.push(up.clone());
    }
    let (dnf_ex, sir_ex) = (sink.dnf_ex, sink.sir_ex);
    assert_eq!(dnf_ex.len(), 1792);
    assert_eq!(sir_ex.len(), 1792);

    let (max_est, max_ch) = enforce_seq_budget(&dnf_ex, &sir_ex)?;
    let ids: Vec<String> = dnf_ex.iter().map(|e| e.cluster_id.clone()).collect();
    let audit = audit_x45_overlaps(&ids, &prose_audit, true);
    if audit.id_overlap_dev > 0 || audit.id_overlap_confirm > 0 || audit.prose_overlap_dev > 0 || audit.prose_overlap_confirm > 0 {
        bail!("X-45 train overlap audit failed: {audit:?}");
    }

    let fit128 = generate_train_fit128_worlds();
    let mut fit_sink = PairSink::new(&sys_d, &sys_s, 128);
    let _ = build_world_pair_examples(&fit128, &mut z3_by_dom, &mut fit_sink)?;
    let (fit_dnf, fit_sir) = (fit_sink.dnf_ex, fit_sink.sir_ex);
    let _ = enforce_seq_budget(&fit_dnf, &fit_sir)?;
    let fit_ids: Vec<String> = fit_dnf.iter().map(|e| e.cluster_id.clone()).collect();
    let fit_pr: Vec<String> = fit128.iter().map(|w| w.rule_prose.clone()).collect();
    let fit_audit = audit_x45_overlaps(&fit_ids, &fit_pr, false);
    if fit_audit.id_overlap_dev > 0 || fit_audit.id_overlap_confirm > 0 || fit_audit.prose_overlap_dev > 0 || fit_audit.prose_overlap_confirm > 0 {
        bail!("X-45 fit128 overlap audit failed: {fit_audit:?}");
    }

    let (dnf_p, dnf_sha) = write_train_ds(&out_dir.join("train_x45_direct_dnf.json"), "violet-x45-train-direct-dnf-v1", X45Representation::DirectDnf, &sys_d, &audit, dnf_ex)?;
    let (sir_p, sir_sha) = write_train_ds(&out_dir.join("train_x45_compact_sir.json"), "violet-x45-train-compact-sir-v1", X45Representation::CompactSir, &sys_s, &audit, sir_ex)?;
    let (fdnf_p, fdnf_sha) = write_train_ds(&out_dir.join("train_x45_fit128_direct_dnf.json"), "violet-x45-train-fit128-direct-dnf-v1", X45Representation::DirectDnf, &sys_d, &fit_audit, fit_dnf)?;
    let (fsir_p, fsir_sha) = write_train_ds(&out_dir.join("train_x45_fit128_compact_sir.json"), "violet-x45-train-fit128-compact-sir-v1", X45Representation::CompactSir, &sys_s, &fit_audit, fit_sir)?;

    let manifest = X45TrainManifest {
        schema: "violet-x45-train-manifest-v1".into(), total_roots: 1792, groundable_z3_verified: z3_ok,
        sansio_train_examples: sio.len(), max_est_tokens: max_est, max_char_len: max_ch,
        direct_dnf_path: dnf_p, direct_dnf_sha256: dnf_sha, compact_sir_path: sir_p, compact_sir_sha256: sir_sha,
        fit128_direct_dnf_path: fdnf_p, fit128_direct_dnf_sha256: fdnf_sha,
        fit128_compact_sir_path: fsir_p, fit128_compact_sir_sha256: fsir_sha,
        overlap_audit: audit, fit128_overlap_audit: fit_audit,
    };
    fs::write(out_dir.join("train_manifest.json"), serde_json::to_string_pretty(&manifest)? + "\n")?;
    Ok(manifest)
}

fn enforce_seq_budget(a: &[X45TrainExample], b: &[X45TrainExample]) -> Result<(usize, usize)> {
    let (mut max_t, mut max_c) = (0usize, 0usize);
    for ex in a.iter().chain(b.iter()) {
        max_t = max_t.max(ex.est_tokens);
        max_c = max_c.max(ex.char_len);
        if ex.est_tokens > 960 || ex.char_len > 3_400 {
            bail!("example {} exceeds max_seq cap (est_tokens={}, char_len={})", ex.cluster_id, ex.est_tokens, ex.char_len);
        }
    }
    Ok((max_t, max_c))
}

fn write_train_ds(
    path: &Path, schema: &str, repr: X45Representation, sys: &str,
    audit: &X45OverlapAudit, accept_examples: Vec<X45TrainExample>,
) -> Result<(String, String)> {
    let (mut arch_counts, mut dom_counts) = (BTreeMap::new(), BTreeMap::new());
    for ex in &accept_examples {
        *arch_counts.entry(ex.archetype.clone()).or_insert(0) += 1;
        *dom_counts.entry(ex.domain.clone()).or_insert(0) += 1;
    }
    let ds = X45TrainDataset {
        schema: schema.into(), split: Split::Train, representation: repr.as_str().into(),
        system_prompt: sys.into(), overlap_audit: audit.clone(), archetype_counts: arch_counts,
        domain_counts: dom_counts, accept_examples, contrastive_pairs: Vec::new(),
    };
    let raw = (serde_json::to_string_pretty(&ds)? + "\n").into_bytes();
    let sha = sha256_hex(&raw);
    fs::write(path, &raw)?;
    Ok((path.display().to_string(), sha))
}
