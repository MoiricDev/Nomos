//! Matched `Direct-DNF` vs `SurfaceIR` `N = 1,536` training exporter (`export-x44-train`)
//! in `leonardo-colab-train` `FlywheelDataset` JSON format with live Z3 equivalence
//! verification and 7-split zero-overlap auditing.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use leonardo_core::{DiffClass, FrameVersion};
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::benchmark::{Split, Stratum, generate_split};
use crate::cir::{DescriptorProposal, ProposalStatus};
use crate::surface_ir::{LowerOutcome, SurfaceWireProposal, lower_to_core_cir, parse_surface_wire_proposal};
use crate::x44_screen::generate_x44_screen_roots;

use super::archetypes::{
    ARCHETYPE_COUNT, ArchetypeParams, build_ambiguity_control, build_archetype,
    build_contradiction_control,
};
use super::frames::{
    StudyDomain, StudyRepresentation, format_rule_user_prompt, parse_direct_dnf_for_descriptor,
    serialize_direct_dnf_wire, shared_training_system_prompt, system_prompt_for_domain,
};
use super::worlds::{generate_calib32_worlds, generate_confirm256_worlds};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44OverlapAudit {
    pub train_count: usize,
    pub unique_train_prose: usize,
    pub id_overlap_dev: usize,
    pub id_overlap_confirm: usize,
    pub prose_overlap_dev: usize,
    pub prose_overlap_confirm: usize,
    pub id_overlap_x44_screen: usize,
    pub prose_overlap_x44_screen: usize,
    pub id_overlap_calib32: usize,
    pub prose_overlap_calib32: usize,
    pub id_overlap_confirm256: usize,
    pub prose_overlap_confirm256: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44TrainExample {
    pub cluster_id: String,
    pub domain: String,
    pub archetype: String,
    pub system_prompt: String,
    pub user_prompt: String,
    pub target_json: String,
    pub gate_verified: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44TrainContrastiveStub {
    pub cluster_id: String,
    pub negative_kind: String,
    pub user_prompt: String,
    pub rejected_json: String,
    pub target_json: String,
    pub is_gate_repair: bool,
    pub repair_user_prompt: Option<String>,
}

/// `FlywheelDataset`-compatible training payload consumed directly by `leonardo-colab-train-sm80`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44TrainDataset {
    pub schema: String,
    pub split: Split,
    pub representation: String,
    pub system_prompt: String,
    pub overlap_audit: X44OverlapAudit,
    pub archetype_counts: BTreeMap<String, usize>,
    pub domain_counts: BTreeMap<String, usize>,
    pub accept_examples: Vec<X44TrainExample>,
    pub contrastive_pairs: Vec<X44TrainContrastiveStub>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44TrainManifest {
    pub schema: String,
    pub total_roots: usize,
    pub groundable_z3_verified: usize,
    pub direct_dnf_path: String,
    pub direct_dnf_sha256: String,
    pub surface_ir_path: String,
    pub surface_ir_sha256: String,
    pub overlap_audit: X44OverlapAudit,
    pub archetype_counts: BTreeMap<String, usize>,
    pub domain_counts: BTreeMap<String, usize>,
}

struct MatchedRoot {
    cluster_id: String,
    domain: StudyDomain,
    context: String,
    archetype: String,
    prose: String,
    wire: SurfaceWireProposal,
    direct_dnf: DescriptorProposal,
}

fn norm_prose(s: &str) -> String {
    s.split_whitespace().map(str::to_ascii_lowercase).collect::<Vec<_>>().join(" ")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn build_matched_train_roots() -> Vec<MatchedRoot> {
    let mut roots = Vec::with_capacity(1536);

    // 1) 1,024 balanced algebraic roots across 4 domains x 12 archetypes (256/domain; ZERO stride!).
    let mut serial = 0usize;
    for (d_idx, domain) in StudyDomain::ALL.into_iter().enumerate() {
        for arch_idx in 0..ARCHETYPE_COUNT {
            let count = if arch_idx < 4 { 22 } else { 21 };
            for rep in 0..count {
                let tag = format!("X44T-{serial:04}");
                let inst = build_archetype(ArchetypeParams {
                    domain, arch_idx, variant: rep % 3,
                    t0: 1 + ((rep + d_idx) % 4) as i64,
                    t1: 15 + (rep as i64) * 3,
                    t2: 16 + (((rep * 5 + d_idx * 3) % 23) as i64) * 3,
                    t3: 14 + (((rep * 7 + arch_idx * 2) % 24) as i64) * 3,
                    use_synonyms: rep % 3 == 2,
                    tag: &tag,
                });
                roots.push(MatchedRoot {
                    cluster_id: format!("x44-tr-{serial:04}"), domain,
                    context: format!("{} Train #{serial:04}", domain.frame_id()),
                    archetype: inst.archetype.into(), prose: inst.prose,
                    wire: inst.wire, direct_dnf: inst.direct_dnf,
                });
                serial += 1;
            }
        }
    }

    // 2) 384 legacy Split::Train replay roots (explicit quotas: 96+96+72+60+60 = 384).
    let access_desc = StudyDomain::AccessControl.descriptor();
    let legacy = generate_split(Split::Train);
    for (stratum, take_n) in [
        (Stratum::BoundaryStrictInclusive, 96usize), (Stratum::ConditionalPrecondition, 96),
        (Stratum::EquivalentRewrite, 72), (Stratum::ContradictionNegative, 60),
        (Stratum::AmbiguousUnderspecified, 60),
    ] {
        for c in legacy.iter().filter(|x| x.stratum == stratum).take(take_n) {
            roots.push(MatchedRoot {
                cluster_id: format!("x44-rep-{}", c.cluster_id), domain: StudyDomain::AccessControl,
                context: c.domain_context.clone(), archetype: format!("legacy_replay_{}", stratum.as_str()),
                prose: c.source_prose.clone(), wire: SurfaceWireProposal::from_core_cir(&c.gold),
                direct_dnf: DescriptorProposal::from_legacy(&c.gold, &access_desc),
            });
        }
    }

    // 3) 64 contradiction + 64 ambiguity controls (16 each per domain).
    for (d_idx, domain) in StudyDomain::ALL.into_iter().enumerate() {
        for rep in 0..16usize {
            let (cp, cw, cd) = build_contradiction_control(domain, 61 + (rep as i64) * 2, 13 + (rep as i64) * 2, rep, &format!("X44T-C{d_idx}-{rep:02}"));
            roots.push(MatchedRoot {
                cluster_id: format!("x44-tr-con-{d_idx}-{rep:02}"), domain,
                context: format!("{} Contra {rep:02}", domain.frame_id()), archetype: "train_contradiction".into(),
                prose: cp, wire: cw, direct_dnf: cd,
            });
            let (ap, aw, ad) = build_ambiguity_control(domain, 16 + (rep as i64) * 4, rep, &format!("X44T-A{d_idx}-{rep:02}"));
            roots.push(MatchedRoot {
                cluster_id: format!("x44-tr-amb-{d_idx}-{rep:02}"), domain,
                context: format!("{} Ambig {rep:02}", domain.frame_id()), archetype: "train_ambiguity".into(),
                prose: ap, wire: aw, direct_dnf: ad,
            });
        }
    }
    assert_eq!(roots.len(), 1536);
    roots
}

fn audit_overlaps(roots: &[MatchedRoot]) -> X44OverlapAudit {
    let collect_split = |splits: &[Split]| -> (BTreeSet<String>, BTreeSet<String>) {
        let (mut ids, mut prs) = (BTreeSet::new(), BTreeSet::new());
        for &s in splits {
            for c in generate_split(s) { ids.insert(c.cluster_id); prs.insert(norm_prose(&c.source_prose)); }
        }
        (ids, prs)
    };
    let (dev_ids, dev_pr) = collect_split(&[Split::Dev, Split::X41Dev]);
    let (conf_ids, conf_pr) = collect_split(&[Split::Confirm, Split::X41Confirm]);
    let (mut scr_ids, mut scr_pr) = (BTreeSet::new(), BTreeSet::new());
    for r in generate_x44_screen_roots() {
        scr_ids.insert(r.cluster_id); scr_pr.insert(norm_prose(&r.canonical_prose)); scr_pr.insert(norm_prose(&r.alpha_prose));
    }
    let collect_worlds = |ws: Vec<super::worlds::X44World>| -> (BTreeSet<String>, BTreeSet<String>) {
        let (mut ids, mut prs) = (BTreeSet::new(), BTreeSet::new());
        for w in ws { ids.insert(w.cluster_id); prs.insert(norm_prose(&w.rule_prose)); prs.insert(norm_prose(&w.pre_corr_prose)); }
        (ids, prs)
    };
    let (cal_ids, cal_pr) = collect_worlds(generate_calib32_worlds());
    let (c256_ids, c256_pr) = collect_worlds(generate_confirm256_worlds());

    let mut uniq = BTreeSet::new();
    let (mut id_d, mut id_c, mut pr_d, mut pr_c) = (0, 0, 0, 0);
    let (mut id_s, mut pr_s, mut id_k, mut pr_k, mut id_w, mut pr_w) = (0, 0, 0, 0, 0, 0);
    for r in roots {
        let np = norm_prose(&r.prose);
        uniq.insert(np.clone());
        id_d += usize::from(dev_ids.contains(&r.cluster_id));
        id_c += usize::from(conf_ids.contains(&r.cluster_id));
        pr_d += usize::from(dev_pr.contains(&np));
        pr_c += usize::from(conf_pr.contains(&np));
        id_s += usize::from(scr_ids.contains(&r.cluster_id));
        pr_s += usize::from(scr_pr.contains(&np));
        id_k += usize::from(cal_ids.contains(&r.cluster_id));
        pr_k += usize::from(cal_pr.contains(&np));
        id_w += usize::from(c256_ids.contains(&r.cluster_id));
        pr_w += usize::from(c256_pr.contains(&np));
    }
    X44OverlapAudit {
        train_count: roots.len(), unique_train_prose: uniq.len(),
        id_overlap_dev: id_d + id_s + id_k, id_overlap_confirm: id_c + id_w,
        prose_overlap_dev: pr_d + pr_s + pr_k, prose_overlap_confirm: pr_c + pr_w,
        id_overlap_x44_screen: id_s, prose_overlap_x44_screen: pr_s,
        id_overlap_calib32: id_k, prose_overlap_calib32: pr_k,
        id_overlap_confirm256: id_w, prose_overlap_confirm256: pr_w,
    }
}

/// Build, Z3-verify (`100%`), overlap-audit (`0` across all 7 eval splits), and write
/// `train_x44_direct_dnf.json`, `train_x44_surface_ir.json`, and `train_manifest.json`.
pub fn export_x44_train(out_dir: &Path) -> Result<X44TrainManifest> {
    fs::create_dir_all(out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let roots = build_matched_train_roots();
    let audit = audit_overlaps(&roots);
    if audit.id_overlap_dev > 0 || audit.id_overlap_confirm > 0 || audit.prose_overlap_dev > 0 || audit.prose_overlap_confirm > 0 {
        bail!("X-44 train overlap audit failed: {audit:?}");
    }

    let mut z3_by_dom = BTreeMap::new();
    for d in StudyDomain::ALL {
        let desc = d.descriptor();
        z3_by_dom.insert(d, Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2())?);
    }

    let (mut arch_counts, mut dom_counts) = (BTreeMap::new(), BTreeMap::new());
    let (mut dnf_ex, mut sir_ex) = (Vec::with_capacity(roots.len()), Vec::with_capacity(roots.len()));
    let mut groundable_z3_verified = 0usize;

    for r in &roots {
        *arch_counts.entry(r.archetype.clone()).or_insert(0) += 1;
        *dom_counts.entry(r.domain.frame_id().to_string()).or_insert(0) += 1;
        let desc = r.domain.descriptor();
        let dnf_json = serialize_direct_dnf_wire(&r.direct_dnf).map_err(|e| anyhow::anyhow!(e))?;
        let sir_json = serde_json::to_string(&r.wire)?;

        if r.direct_dnf.status == ProposalStatus::Ground {
            let pw = parse_surface_wire_proposal(&sir_json).map_err(|e| anyhow::anyhow!(e))?;
            let sir = pw.to_surface_ir(&desc).map_err(|e| anyhow::anyhow!(e))?;
            let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, &desc) else {
                bail!("train root {} failed SurfaceIR lowering", r.cluster_id);
            };
            let pd = parse_direct_dnf_for_descriptor(&dnf_json, &desc, false).map_err(|e| anyhow::anyhow!(e))?;
            let spec = DescriptorProposal::build_diff_smt_spec(&lowered.descriptor_proposal, &pd, &desc)
                .map_err(|e| anyhow::anyhow!(e))?;
            let z3 = z3_by_dom.get_mut(&r.domain).expect("z3");
            let (rep, _, _) = z3.verify_diff_with_models(
                FrameVersion::v1(1), (sir.content_digest(), sir.content_digest()), &spec,
                |u| desc.eval_domain(u),
                |u| lowered.descriptor_proposal.eval_spec(&desc, u).unwrap_or(false),
                |u| pd.eval_spec(&desc, u).unwrap_or(false),
            )?;
            if rep.diff_class != DiffClass::Equivalent {
                bail!("Z3 mismatch on {}: {:?}", r.cluster_id, rep.diff_class);
            }
            groundable_z3_verified += 1;
        }

        dnf_ex.push(X44TrainExample {
            cluster_id: r.cluster_id.clone(), domain: r.domain.frame_id().into(), archetype: r.archetype.clone(),
            system_prompt: system_prompt_for_domain(r.domain, StudyRepresentation::DirectDnf),
            user_prompt: format_rule_user_prompt(r.domain, &r.context, &r.prose, StudyRepresentation::DirectDnf),
            target_json: dnf_json, gate_verified: true,
        });
        sir_ex.push(X44TrainExample {
            cluster_id: r.cluster_id.clone(), domain: r.domain.frame_id().into(), archetype: r.archetype.clone(),
            system_prompt: system_prompt_for_domain(r.domain, StudyRepresentation::SurfaceIr),
            user_prompt: format_rule_user_prompt(r.domain, &r.context, &r.prose, StudyRepresentation::SurfaceIr),
            target_json: sir_json, gate_verified: true,
        });
    }

    let mk_ds = |schema: &str, repr: StudyRepresentation, accept_examples| X44TrainDataset {
        schema: schema.into(), split: Split::Train, representation: repr.as_str().into(),
        system_prompt: shared_training_system_prompt(repr), overlap_audit: audit.clone(),
        archetype_counts: arch_counts.clone(), domain_counts: dom_counts.clone(),
        accept_examples, contrastive_pairs: Vec::new(),
    };
    let dnf_path = out_dir.join("train_x44_direct_dnf.json");
    let sir_path = out_dir.join("train_x44_surface_ir.json");
    let dnf_raw = (serde_json::to_string_pretty(&mk_ds("violet-x44-train-direct-dnf-v1", StudyRepresentation::DirectDnf, dnf_ex))? + "\n").into_bytes();
    let sir_raw = (serde_json::to_string_pretty(&mk_ds("violet-x44-train-surface-ir-v1", StudyRepresentation::SurfaceIr, sir_ex))? + "\n").into_bytes();
    fs::write(&dnf_path, &dnf_raw)?;
    fs::write(&sir_path, &sir_raw)?;

    let manifest = X44TrainManifest {
        schema: "violet-x44-train-manifest-v1".into(), total_roots: roots.len(), groundable_z3_verified,
        direct_dnf_path: dnf_path.display().to_string(), direct_dnf_sha256: sha256_hex(&dnf_raw),
        surface_ir_path: sir_path.display().to_string(), surface_ir_sha256: sha256_hex(&sir_raw),
        overlap_audit: audit, archetype_counts: arch_counts, domain_counts: dom_counts,
    };
    fs::write(out_dir.join("train_manifest.json"), serde_json::to_string_pretty(&manifest)? + "\n")?;
    Ok(manifest)
}
