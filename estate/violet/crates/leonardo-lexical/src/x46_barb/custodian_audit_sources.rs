//! Reference dataset loaders for overlap & canary attestation (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::benchmark::{Split, generate_split, generate_train_v2, generate_train_v3};
use crate::x44_screen::generate_x44_screen_roots;
use crate::x44_study::worlds::{X44World, generate_calib32_worlds, generate_confirm256_worlds};
use crate::x45_study::overlap_audit::norm_prose;
use crate::x45_study::sansio_swe::holdout_sansio_tasks;
use crate::x45_study::worlds_x45::{
    generate_train_fit128_worlds, generate_train_holdout128_worlds, generate_train_worlds896,
};

use super::sansio_bench48::sansio_bench48_tasks;

#[derive(Deserialize)]
struct HleReceipt {
    status: String,
    #[serde(default)]
    canaries_extracted_from_readme: Vec<String>,
}

pub(super) fn sha256_file(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

pub(super) fn strip_tag(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.starts_with('[')
        && let Some(end) = trimmed.find(']')
    {
        return norm_prose(&trimmed[end + 1..]);
    }
    norm_prose(trimmed)
}

pub(super) fn collect_excluded_x46_sets() -> (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>)
{
    let (mut ids, mut proses, mut tags) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for sp in [Split::Dev, Split::X41Dev, Split::Confirm, Split::X41Confirm] {
        for c in generate_split(sp) {
            ids.insert(c.cluster_id);
            proses.insert(norm_prose(&c.source_prose));
        }
    }
    for r in generate_x44_screen_roots() {
        ids.insert(r.cluster_id);
        proses.insert(norm_prose(&r.canonical_prose));
        proses.insert(norm_prose(&r.alpha_prose));
    }
    for w in generate_train_holdout128_worlds()
        .into_iter()
        .chain(generate_calib32_worlds())
        .chain(generate_confirm256_worlds())
    {
        ids.insert(w.cluster_id);
        proses.insert(norm_prose(&w.rule_prose));
        proses.insert(norm_prose(&w.pre_corr_prose));
    }
    for t in holdout_sansio_tasks() {
        ids.insert(t.task_id.to_string());
        tags.insert(format!("struct {}", t.struct_name));
    }
    for t in sansio_bench48_tasks() {
        ids.insert(t.task_id.to_string());
        tags.insert(format!("struct {}", t.struct_name));
    }
    (ids, proses, tags)
}

fn is_nontrivial_grid(g: &Value) -> bool {
    g.as_array().is_some_and(|rows| {
        rows.len() >= 2
            && rows
                .iter()
                .map(|r| r.as_array().map_or(0, Vec::len))
                .sum::<usize>()
                >= 4
    })
}

pub(super) fn load_arc_ids_and_grids(
    arc_dir: &Path,
) -> Result<(BTreeSet<String>, BTreeSet<String>)> {
    let mut task_ids = BTreeSet::new();
    let mut grids = BTreeSet::new();
    let files = [
        arc_dir.join("candidate/arc_agi_2/training_challenges.json"),
        arc_dir.join("candidate/arc_agi_2/evaluation_challenges.json"),
        arc_dir.join("candidate/arc_agi_1/evaluation_challenges.json"),
        arc_dir.join("grader/arc_agi_2/training_solutions.json"),
        arc_dir.join("grader/arc_agi_2/evaluation_solutions.json"),
        arc_dir.join("grader/arc_agi_1/evaluation_solutions.json"),
    ];
    for path in files {
        let raw =
            fs::read_to_string(&path).with_context(|| format!("read ARC {}", path.display()))?;
        let val: Value = serde_json::from_str(&raw)?;
        let obj = val
            .as_object()
            .with_context(|| format!("expected object in {}", path.display()))?;
        for (tid, item) in obj {
            task_ids.insert(tid.to_ascii_lowercase());
            if let Some(pairs) = item.as_array() {
                for g in pairs.iter().filter(|g| is_nontrivial_grid(g)) {
                    grids.insert(serde_json::to_string(g)?);
                }
            } else {
                for key in ["train", "test"] {
                    if let Some(arr) = item.get(key).and_then(Value::as_array) {
                        for pair in arr {
                            for field in ["input", "output"] {
                                if let Some(g) = pair.get(field)
                                    && is_nontrivial_grid(g)
                                {
                                    grids.insert(serde_json::to_string(g)?);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Ok((task_ids, grids))
}

pub(super) fn load_hle_state(
    hle_receipt_json: &Path,
) -> Result<(String, Vec<String>, BTreeSet<String>)> {
    let raw = fs::read_to_string(hle_receipt_json)
        .with_context(|| format!("read {}", hle_receipt_json.display()))?;
    let rec: HleReceipt = serde_json::from_str(&raw)?;
    let mut questions = BTreeSet::new();
    if let Some(cand_dir) = hle_receipt_json.parent().map(|p| p.join("hle/candidate"))
        && cand_dir.is_dir()
    {
        for ent in fs::read_dir(&cand_dir)? {
            let p = ent?.path();
            if p.extension().is_some_and(|e| e == "jsonl") {
                for line in BufReader::new(File::open(&p)?).lines() {
                    let v: Value = serde_json::from_str(&line?)?;
                    if let Some(q) = v.get("question").and_then(Value::as_str)
                        && q.trim().len() >= 16
                    {
                        questions.insert(norm_prose(q));
                    }
                }
            }
        }
    }
    Ok((rec.status, rec.canaries_extracted_from_readme, questions))
}

/// Pure disjointness verification between `Custodian1024` worlds and all prior train/eval worlds.
pub fn check_confirm_vs_custodian_disjointness(cust_worlds: &[X44World]) -> usize {
    let mut prior_ids = BTreeSet::new();
    let mut prior_proses = BTreeSet::new();
    for c in [
        Split::Train,
        Split::Dev,
        Split::Confirm,
        Split::X41Dev,
        Split::X41Confirm,
    ]
    .into_iter()
    .flat_map(generate_split)
    .chain(generate_train_v2())
    .chain(generate_train_v3())
    {
        prior_ids.insert(c.cluster_id);
        prior_proses.insert(norm_prose(&c.source_prose));
        prior_proses.insert(strip_tag(&c.source_prose));
    }
    for w in generate_train_fit128_worlds()
        .into_iter()
        .chain(generate_train_holdout128_worlds())
        .chain(generate_train_worlds896())
        .chain(generate_calib32_worlds())
        .chain(generate_confirm256_worlds())
    {
        prior_ids.insert(w.cluster_id);
        prior_proses.insert(norm_prose(&w.rule_prose));
        prior_proses.insert(strip_tag(&w.rule_prose));
        prior_proses.insert(norm_prose(&w.pre_corr_prose));
        prior_proses.insert(strip_tag(&w.pre_corr_prose));
    }
    cust_worlds
        .iter()
        .filter(|w| {
            prior_ids.contains(&w.cluster_id)
                || prior_proses.contains(&norm_prose(&w.rule_prose))
                || prior_proses.contains(&strip_tag(&w.rule_prose))
                || prior_proses.contains(&norm_prose(&w.pre_corr_prose))
                || prior_proses.contains(&strip_tag(&w.pre_corr_prose))
        })
        .count()
}
