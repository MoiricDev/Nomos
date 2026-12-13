//! Study X-46/X-47 SansIO-Bench-48 (`N = 48` freshly authored pure-Rust Sans-I/O tasks)
//! aggregator, structural/5-gram overlap audit, and offline `rustc` gold verifier.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::x45_study::overlap_audit::norm_prose;
use crate::x45_study::sansio_swe::{
    SansIoSplit, SansIoTask, all_sansio_tasks, grade_sansio_rust_code,
    parameterized_train_examples,
};

use super::bench48_01::BENCH48_01;
use super::bench48_02::BENCH48_02;
use super::bench48_03::BENCH48_03;
use super::bench48_04::BENCH48_04;
use super::bench48_05::BENCH48_05;
use super::bench48_06::BENCH48_06;
use super::bench48_07::BENCH48_07;
use super::bench48_08::BENCH48_08;
use super::bench48_09::BENCH48_09;
use super::bench48_10::BENCH48_10;
use super::bench48_11::BENCH48_11;
use super::bench48_12::BENCH48_12;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bench48OverlapReport {
    pub total_tasks: usize,
    pub unique_task_ids: usize,
    pub unique_struct_names: usize,
    pub unique_mechanisms: usize,
    pub unique_prompts: usize,
    pub overlap_x45_sansio_id: usize,
    pub overlap_x45_sansio_struct: usize,
    pub overlap_x45_sansio_mech: usize,
    pub overlap_x45_sansio_prose: usize,
    pub overlap_x45_tr_c_id: usize,
    pub overlap_x45_tr_c_mech: usize,
    pub overlap_x45_tr_c_prose: usize,
    pub overlap_x45_sansio_5gram: usize,
    pub overlap_x45_tr_c_5gram: usize,
    pub bench48_manifest_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bench48GoldReport {
    pub total_tasks: usize,
    pub compiled: usize,
    pub pure_sansio: usize,
    pub passed: usize,
    pub failed_tasks: Vec<String>,
}

pub fn sansio_bench48_tasks() -> Vec<&'static SansIoTask> {
    BENCH48_01
        .iter()
        .chain(BENCH48_02.iter())
        .chain(BENCH48_03.iter())
        .chain(BENCH48_04.iter())
        .chain(BENCH48_05.iter())
        .chain(BENCH48_06.iter())
        .chain(BENCH48_07.iter())
        .chain(BENCH48_08.iter())
        .chain(BENCH48_09.iter())
        .chain(BENCH48_10.iter())
        .chain(BENCH48_11.iter())
        .chain(BENCH48_12.iter())
        .collect()
}

pub fn strip_sansio_boilerplate(raw: &str) -> String {
    let mut lines = Vec::new();
    let mut in_rust_fence = false;
    for line in raw.lines() {
        let low = line.trim().to_ascii_lowercase();
        if low.starts_with("```rust") {
            in_rust_fence = true;
            continue;
        }
        if low.starts_with("```") {
            in_rust_fence = false;
            continue;
        }
        if in_rust_fence
            || low.starts_with("#[derive(")
            || low.starts_with("output only ")
            || low.starts_with("implement `pub fn")
            || low.starts_with("pure-rust sans-i/o systems engineer")
            || low.starts_with("// variant x45-sio-")
        {
            continue;
        }
        let cleaned = low.replace("pure-rust sans-i/o task", "");
        if !cleaned.trim().is_empty() {
            lines.push(cleaned);
        }
    }
    lines.join(" ")
}

pub fn word_5grams(raw: &str) -> BTreeSet<String> {
    let stripped = strip_sansio_boilerplate(raw);
    let toks: Vec<String> = stripped
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    let mut out = BTreeSet::new();
    for w in toks.windows(5) {
        out.insert(w.join(" "));
    }
    out
}

pub fn audit_bench48_zero_overlap() -> Result<Bench48OverlapReport> {
    let tasks = sansio_bench48_tasks();
    if tasks.len() != 48 {
        bail!("expected 48 SansIO-Bench-48 tasks, found {}", tasks.len());
    }

    let mut uniq_ids = BTreeSet::new();
    let mut uniq_structs = BTreeSet::new();
    let mut uniq_mechs = BTreeSet::new();
    let mut uniq_prompts = BTreeSet::new();
    let mut hasher = Sha256::new();
    for t in &tasks {
        if t.split != SansIoSplit::Holdout {
            bail!("Bench-48 task {} must be SansIoSplit::Holdout", t.task_id);
        }
        uniq_ids.insert(t.task_id);
        uniq_structs.insert(t.struct_name);
        uniq_mechs.insert(t.mechanism);
        uniq_prompts.insert(norm_prose(t.user_prompt));
        hasher.update(t.task_id.as_bytes());
        hasher.update(b"\n");
        hasher.update(t.user_prompt.as_bytes());
        hasher.update(b"\n");
    }
    if uniq_ids.len() != 48 || uniq_structs.len() != 48 || uniq_mechs.len() != 48 {
        bail!(
            "duplicate metadata inside Bench-48: ids={} structs={} mechs={}",
            uniq_ids.len(),
            uniq_structs.len(),
            uniq_mechs.len()
        );
    }

    let x45_all = all_sansio_tasks();
    let x45_ids: BTreeSet<&str> = x45_all.iter().map(|t| t.task_id).collect();
    let x45_structs: BTreeSet<&str> = x45_all.iter().map(|t| t.struct_name).collect();
    let x45_mechs: BTreeSet<&str> = x45_all.iter().map(|t| t.mechanism).collect();
    let x45_proses: BTreeSet<String> = x45_all.iter().map(|t| norm_prose(t.user_prompt)).collect();
    let mut x45_5grams = BTreeSet::new();
    for t in &x45_all {
        x45_5grams.extend(word_5grams(t.user_prompt));
    }

    let tr_c = parameterized_train_examples(256);
    let tr_c_ids: BTreeSet<&str> = tr_c.iter().map(|(id, _, _, _)| id.as_str()).collect();
    let tr_c_mechs: BTreeSet<&str> = tr_c.iter().map(|(_, m, _, _)| m.as_str()).collect();
    let tr_c_proses: BTreeSet<String> = tr_c.iter().map(|(_, _, p, _)| norm_prose(p)).collect();
    let mut tr_c_5grams = BTreeSet::new();
    for (_, _, p, _) in &tr_c {
        tr_c_5grams.extend(word_5grams(p));
    }

    let (mut ov_id, mut ov_st, mut ov_me, mut ov_pr, mut ov_5g) = (0, 0, 0, 0, 0);
    let (mut ov_cid, mut ov_cme, mut ov_cpr, mut ov_c5g) = (0, 0, 0, 0);
    for t in &tasks {
        ov_id += usize::from(x45_ids.contains(t.task_id));
        ov_st += usize::from(x45_structs.contains(t.struct_name));
        ov_me += usize::from(x45_mechs.contains(t.mechanism));
        let np = norm_prose(t.user_prompt);
        ov_pr += usize::from(x45_proses.contains(&np));
        let grams = word_5grams(t.user_prompt);
        if grams.iter().any(|g| x45_5grams.contains(g)) {
            ov_5g += 1;
        }
        ov_cid += usize::from(tr_c_ids.contains(t.task_id));
        ov_cme += usize::from(tr_c_mechs.contains(t.mechanism));
        ov_cpr += usize::from(tr_c_proses.contains(&np));
        if grams.iter().any(|g| tr_c_5grams.contains(g)) {
            ov_c5g += 1;
        }
    }

    let rep = Bench48OverlapReport {
        total_tasks: tasks.len(),
        unique_task_ids: uniq_ids.len(),
        unique_struct_names: uniq_structs.len(),
        unique_mechanisms: uniq_mechs.len(),
        unique_prompts: uniq_prompts.len(),
        overlap_x45_sansio_id: ov_id,
        overlap_x45_sansio_struct: ov_st,
        overlap_x45_sansio_mech: ov_me,
        overlap_x45_sansio_prose: ov_pr,
        overlap_x45_tr_c_id: ov_cid,
        overlap_x45_tr_c_mech: ov_cme,
        overlap_x45_tr_c_prose: ov_cpr,
        overlap_x45_sansio_5gram: ov_5g,
        overlap_x45_tr_c_5gram: ov_c5g,
        bench48_manifest_sha256: format!("{:x}", hasher.finalize()),
    };
    if ov_id + ov_st + ov_me + ov_pr + ov_cid + ov_cme + ov_cpr + ov_5g + ov_c5g > 0 {
        bail!("SansIO-Bench-48 non-zero overlap with X-45 Sans-I/O: {rep:?}");
    }
    Ok(rep)
}

pub fn verify_bench48_gold_offline(timeout_ms: u64) -> Result<Bench48GoldReport> {
    let tasks = sansio_bench48_tasks();
    let mut compiled = 0;
    let mut pure_sansio = 0;
    let mut passed = 0;
    let mut failed_tasks = Vec::new();
    for t in &tasks {
        let g = grade_sansio_rust_code(t, t.gold_fn, timeout_ms);
        compiled += usize::from(g.compiled);
        pure_sansio += usize::from(g.pure_sansio);
        if g.compiled && g.pure_sansio && g.tests_passed {
            passed += 1;
        } else {
            failed_tasks.push(format!("{}: {}", t.task_id, g.detail));
        }
    }
    let rep = Bench48GoldReport {
        total_tasks: tasks.len(),
        compiled,
        pure_sansio,
        passed,
        failed_tasks,
    };
    if rep.passed != rep.total_tasks {
        bail!("Bench-48 gold verification failed: {rep:?}");
    }
    Ok(rep)
}
