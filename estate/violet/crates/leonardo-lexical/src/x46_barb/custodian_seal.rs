//! Custodian `N=1,024` + `X-17` `384` sealing and physical `candidate/` vs `0700 grader/` custody split (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::benchmark::Split;
use crate::cir::DescriptorProposal;
use crate::surface_ir::{CompactSirProposal, H46aProposal, SurfaceWireProposal};
use crate::x44_study::export::{X44StudyPromptCase, X44StudyPromptsDoc};
use crate::x44_study::worlds::{WorldFrameCollisionSpec, X44World, default_authority_policy};
use crate::x44_study::{RetrievalMode, StudyDomain};
use crate::x45_study::frames_x45::X45Representation;
use crate::x45_study::packet_norm::retrieve_and_normalize_world;

use super::custodian_sanity::run_custodian1024_sanity;
use super::custodian1024::generate_custodian1024_worlds;
use super::eval_export_types::{X46EvalRepr, domain_maps};
use super::x17_fresh384::{
    X17FreshProbe, X17LexicalScores, generate_x17_fresh384_probes, score_x17_lexical_baselines,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Custodian1024SolutionRow {
    pub cluster_id: String,
    pub domain: String,
    pub kind: String,
    pub v_old: i64,
    pub v_new: i64,
    pub derived_var: String,
    pub rule_prose: String,
    pub gold_wire: SurfaceWireProposal,
    pub gold_direct_dnf: DescriptorProposal,
    pub gold_compact_sir: CompactSirProposal,
    pub gold_h46a: H46aProposal,
    pub frame_collision: Option<WorldFrameCollisionSpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustodianSealReceipt {
    pub schema: String,
    pub world_count: usize,
    pub domain_counts: BTreeMap<String, usize>,
    pub kind_counts: BTreeMap<String, usize>,
    pub x17_probe_count: usize,
    pub x17_equal_bag_count: usize,
    pub x17_lexical_scores: X17LexicalScores,
    pub sanity_passed: bool,
    pub sanity_sha256: String,
    pub candidate_dir: String,
    pub grader_dir: String,
    pub candidate_sha256: BTreeMap<String, String>,
    pub grader_sha256: BTreeMap<String, String>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn write_bytes_mode(path: &Path, bytes: &[u8], mode: u32) -> Result<String> {
    fs::write(path, bytes).with_context(|| format!("write {}", path.display()))?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(sha256_hex(bytes))
}

pub fn equiv_slot_for_root(root_id: &str) -> &'static str {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for &b in root_id.as_bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    if (h & 1) == 0 { "a" } else { "b" }
}

/// Build strictly candidate-only prompt documents (`custodian1024`) across `{lexical, hybrid}` x `{direct_dnf, compact_sir, h46a}`.
pub fn build_custodian1024_prompt_docs(
    worlds: &[X44World],
) -> Result<Vec<(String, X44StudyPromptsDoc)>> {
    let policy = default_authority_policy();
    let mut out = Vec::with_capacity(6);
    for mode in RetrievalMode::ALL {
        let mut base = Vec::with_capacity(worlds.len());
        for w in worlds {
            let (_, prompt_sir) =
                retrieve_and_normalize_world(w, mode, &policy, X45Representation::CompactSir)?;
            let (envelope, _) = prompt_sir
                .rsplit_once("\nExtract authoritative post-correction rule")
                .ok_or_else(|| {
                    anyhow::anyhow!("missing unified envelope delimiter on {}", w.cluster_id)
                })?;
            base.push((
                w.cluster_id.clone(),
                w.domain.frame_id().to_string(),
                envelope.to_string(),
            ));
        }
        for repr in X46EvalRepr::ALL {
            let (system_prompts, schemas) = domain_maps(repr);
            let cases = base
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
            let key = format!("custodian1024_{}_{}", mode.as_str(), repr.as_str());
            let doc = X44StudyPromptsDoc {
                schema: "violet-x46-study-prompts-v1".into(),
                split: Split::Confirm,
                subset: "custodian1024".into(),
                representation: repr.as_str().into(),
                retriever: mode.as_str().into(),
                cir_json_schema: schemas[StudyDomain::AccessControl.frame_id()].clone(),
                system_prompts,
                schemas,
                cases,
            };
            out.push((key, doc));
        }
    }
    Ok(out)
}

/// Generate, verify `100%` sanity, and physically seal `N=1,024` worlds + `384` fresh `X-17`
/// probes into `candidate/` (`0755`) and `grader/` (`0700`).
pub fn seal_x47_custodian(out_dir: &Path) -> Result<CustodianSealReceipt> {
    let cand_dir = out_dir.join("candidate");
    let grad_dir = out_dir.join("grader");
    fs::create_dir_all(&cand_dir)?;
    fs::create_dir_all(&grad_dir)?;
    fs::set_permissions(&cand_dir, fs::Permissions::from_mode(0o755))?;
    fs::set_permissions(&grad_dir, fs::Permissions::from_mode(0o700))?;

    let worlds = generate_custodian1024_worlds();
    let probes: Vec<X17FreshProbe> = generate_x17_fresh384_probes();
    let x17_scores = score_x17_lexical_baselines(&probes);
    if x17_scores.jaccard_correct != 0 || x17_scores.dice_correct != 0 {
        bail!("X-17 lexical baseline unexpectedly >0: {x17_scores:?}");
    }
    let sanity = run_custodian1024_sanity(&worlds)?;
    let sanity_bytes = serde_json::to_vec_pretty(&sanity)?;
    let sanity_sha = write_bytes_mode(&grad_dir.join("sanity_receipt.json"), &sanity_bytes, 0o600)?;
    if !sanity.passed {
        bail!("Custodian1024 sanity gate FAILED: {:?}", sanity.failures);
    }

    let (mut cand_shas, mut grad_shas) = (BTreeMap::new(), BTreeMap::new());
    grad_shas.insert("sanity_receipt.json".into(), sanity_sha.clone());

    for (key, doc) in build_custodian1024_prompt_docs(&worlds)? {
        let name = format!("prompts_{key}.json");
        let sha = write_bytes_mode(
            &cand_dir.join(&name),
            &serde_json::to_vec_pretty(&doc)?,
            0o644,
        )?;
        cand_shas.insert(name, sha);
    }

    let (mut x17_cand_buf, mut x17_sol_buf) = (String::new(), String::new());
    for p in &probes {
        let slot = equiv_slot_for_root(&p.root_id);
        let (ca, cb) = if slot == "a" {
            (&p.equiv_rust, &p.near_miss_rust)
        } else {
            (&p.near_miss_rust, &p.equiv_rust)
        };
        x17_cand_buf.push_str(&serde_json::to_string(&json!({
            "root_id": p.root_id, "family": p.family.as_str(),
            "anchor_rust": p.anchor_rust, "cand_a": ca, "cand_b": cb,
        }))?);
        x17_cand_buf.push('\n');
        x17_sol_buf.push_str(&serde_json::to_string(&json!({
            "root_id": p.root_id, "family": p.family.as_str(), "equal_bag": p.equal_bag,
            "equiv_slot": slot, "anchor_rust": p.anchor_rust, "equiv_rust": p.equiv_rust,
            "near_miss_rust": p.near_miss_rust, "witness": p.witness, "witness_count": p.witness_count,
        }))?);
        x17_sol_buf.push('\n');
    }
    cand_shas.insert(
        "x17_fresh384_candidate.jsonl".into(),
        write_bytes_mode(
            &cand_dir.join("x17_fresh384_candidate.jsonl"),
            x17_cand_buf.as_bytes(),
            0o644,
        )?,
    );
    grad_shas.insert(
        "x17_fresh384_solutions.jsonl".into(),
        write_bytes_mode(
            &grad_dir.join("x17_fresh384_solutions.jsonl"),
            x17_sol_buf.as_bytes(),
            0o600,
        )?,
    );

    let (mut dom_counts, mut kind_counts) = (BTreeMap::new(), BTreeMap::new());
    let mut sol_buf = String::new();
    for w in &worlds {
        *dom_counts
            .entry(w.domain.frame_id().to_string())
            .or_insert(0) += 1;
        *kind_counts.entry(w.archetype.clone()).or_insert(0) += 1;
        let cs = CompactSirProposal::from_surface_wire(&w.gold_wire);
        let h46 = H46aProposal::from_compact_sir(&cs).map_err(|e| anyhow::anyhow!(e))?;
        let row = Custodian1024SolutionRow {
            cluster_id: w.cluster_id.clone(),
            domain: w.domain.frame_id().into(),
            kind: w.archetype.clone(),
            v_old: w.v_old,
            v_new: w.v_new,
            derived_var: w.derived_var.clone(),
            rule_prose: w.rule_prose.clone(),
            gold_wire: w.gold_wire.clone(),
            gold_direct_dnf: w.gold_direct_dnf.clone(),
            gold_compact_sir: cs,
            gold_h46a: h46,
            frame_collision: w.frame_collision.clone(),
        };
        sol_buf.push_str(&serde_json::to_string(&row)?);
        sol_buf.push('\n');
    }
    grad_shas.insert(
        "custodian1024_solutions.jsonl".into(),
        write_bytes_mode(
            &grad_dir.join("custodian1024_solutions.jsonl"),
            sol_buf.as_bytes(),
            0o600,
        )?,
    );

    let cand_man = json!({
        "schema": "violet-x47-custodian-candidate-v1",
        "world_count": worlds.len(), "x17_probe_count": probes.len(),
        "files_sha256": cand_shas,
    });
    let _ = write_bytes_mode(
        &cand_dir.join("custodian_candidate_manifest.json"),
        &serde_json::to_vec_pretty(&cand_man)?,
        0o644,
    )?;

    let seal = CustodianSealReceipt {
        schema: "violet-x47-custodian-seal-v1".into(),
        world_count: worlds.len(),
        domain_counts: dom_counts,
        kind_counts,
        x17_probe_count: probes.len(),
        x17_equal_bag_count: x17_scores.equal_bag_roots,
        x17_lexical_scores: x17_scores,
        sanity_passed: true,
        sanity_sha256: sanity_sha,
        candidate_dir: cand_dir.display().to_string(),
        grader_dir: grad_dir.display().to_string(),
        candidate_sha256: cand_shas,
        grader_sha256: grad_shas,
    };
    let _ = write_bytes_mode(
        &grad_dir.join("custodian_seal.json"),
        &serde_json::to_vec_pretty(&seal)?,
        0o600,
    )?;
    Ok(seal)
}
