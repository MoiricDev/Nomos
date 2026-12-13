//! Custody-isolated grading logic for Study X-48B (`cais/hle`).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::hle_eval::{HlePredictionRow, normalize_exact};

#[derive(Deserialize)]
struct HleGraderRow {
    id: String,
    answer: String,
    #[serde(default)]
    answer_type: String,
    #[serde(default)]
    category: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SplitMetric {
    pub count: usize,
    pub correct: usize,
    pub accuracy: f64,
    pub wilson_95_low: f64,
    pub wilson_95_high: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HleGradeReport {
    pub schema: String,
    pub predictions_sha256: String,
    pub grader_sha256: String,
    pub total_grader_items: usize,
    pub matched_predictions: usize,
    pub abstained_count: usize,
    pub overall_text_only: SplitMetric,
    pub multiple_choice: SplitMetric,
    pub exact_match: SplitMetric,
    pub selective_answered_hle_b: SplitMetric,
    pub coverage_hle_b: f64,
    pub multimodal_out_of_scope_policy: String,
    pub by_category: BTreeMap<String, SplitMetric>,
}

fn sha256_file_hex(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

fn wilson_95(correct: usize, n: usize) -> SplitMetric {
    if n == 0 {
        return SplitMetric {
            count: 0,
            correct: 0,
            accuracy: 0.0,
            wilson_95_low: 0.0,
            wilson_95_high: 0.0,
        };
    }
    let nf = n as f64;
    let p = (correct as f64) / nf;
    let z = 1.959_963_984_540_054_f64;
    let z2 = z * z;
    let denom = 1.0 + z2 / nf;
    let center = (p + z2 / (2.0 * nf)) / denom;
    let half = (z * ((p * (1.0 - p) + z2 / (4.0 * nf)) / nf).sqrt()) / denom;
    SplitMetric {
        count: n,
        correct,
        accuracy: p,
        wilson_95_low: (center - half).clamp(0.0, 1.0),
        wilson_95_high: (center + half).clamp(0.0, 1.0),
    }
}

pub fn run_hle_grade(
    predictions_path: &Path,
    solutions_path: &Path,
    out_path: &Path,
) -> Result<HleGradeReport> {
    let mut pred_map: BTreeMap<String, HlePredictionRow> = BTreeMap::new();
    for line in fs::read_to_string(predictions_path)?.lines() {
        if !line.trim().is_empty() {
            let p: HlePredictionRow = serde_json::from_str(line)?;
            pred_map.insert(p.id.clone(), p);
        }
    }
    let mut grad_rows = Vec::new();
    for line in fs::read_to_string(solutions_path)?.lines() {
        if !line.trim().is_empty() {
            grad_rows.push(serde_json::from_str::<HleGraderRow>(line)?);
        }
    }

    let (mut ok_all, mut n_all, mut abstained_n, mut matched_n) = (0usize, 0usize, 0usize, 0usize);
    let (mut ok_mc, mut n_mc, mut ok_em, mut n_em) = (0usize, 0usize, 0usize, 0usize);
    let (mut ok_sel, mut n_sel) = (0usize, 0usize);
    let mut cat_counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();

    for g in &grad_rows {
        n_all += 1;
        let pred = pred_map.get(&g.id);
        let is_abstained = pred.is_some_and(|p| p.abstained);
        if pred.is_some() {
            matched_n += 1;
        }
        if is_abstained {
            abstained_n += 1;
        }
        let atype = if !g.answer_type.is_empty() {
            g.answer_type.as_str()
        } else {
            pred.map(|p| p.answer_type.as_str()).unwrap_or("exactMatch")
        };
        let ok = if let Some(p) = pred {
            if atype == "multipleChoice" {
                !p.prediction.is_empty() && p.prediction.eq_ignore_ascii_case(g.answer.trim())
            } else {
                normalize_exact(&p.prediction) == normalize_exact(&g.answer)
            }
        } else {
            false
        };
        if ok {
            ok_all += 1;
        }
        if atype == "multipleChoice" {
            n_mc += 1;
            ok_mc += usize::from(ok);
        } else {
            n_em += 1;
            ok_em += usize::from(ok);
        }
        if pred.is_some() && !is_abstained {
            n_sel += 1;
            ok_sel += usize::from(ok);
        }
        let cat = if !g.category.is_empty() {
            g.category.clone()
        } else {
            pred.map(|p| p.category.clone())
                .unwrap_or_else(|| "Unknown".into())
        };
        let entry = cat_counts.entry(cat).or_insert((0, 0));
        entry.0 += usize::from(ok);
        entry.1 += 1;
    }

    let report = HleGradeReport {
        schema: "violet-x48-hle-grade-v1".into(),
        predictions_sha256: sha256_file_hex(predictions_path)?,
        grader_sha256: sha256_file_hex(solutions_path)?,
        total_grader_items: grad_rows.len(),
        matched_predictions: matched_n,
        abstained_count: abstained_n,
        overall_text_only: wilson_95(ok_all, n_all),
        multiple_choice: wilson_95(ok_mc, n_mc),
        exact_match: wilson_95(ok_em, n_em),
        selective_answered_hle_b: wilson_95(ok_sel, n_sel),
        coverage_hle_b: if n_all > 0 { n_sel as f64 / n_all as f64 } else { 0.0 },
        multimodal_out_of_scope_policy: "N/A (342 multimodal items excluded out-of-scope)".into(),
        by_category: cat_counts
            .into_iter()
            .map(|(k, (c, n))| (k, wilson_95(c, n)))
            .collect(),
    };
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(out_path, serde_json::to_string_pretty(&report)?)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hle_eval::{extract_prediction, reject_grader_path_in_hle_solve};

    #[test]
    fn hle_extraction_normalization_and_grade_work() {
        assert_eq!(extract_prediction("multipleChoice", "Reasoning... Answer: b."), "B");
        assert_eq!(extract_prediction("exactMatch", "Result $\\boxed{42}$."), "42");
        assert_eq!(extract_prediction("exactMatch", "Answer: $\\boxed{\\frac{1}{2}}$."), "\\frac{1}{2}");
        assert_eq!(normalize_exact(" $42$. "), "42");
        assert!(reject_grader_path_in_hle_solve(Path::new("/tmp/grader/hle.jsonl")).is_err());
        let dir = std::env::temp_dir().join(format!("violet-hle-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let pred_p = dir.join("pred.jsonl");
        let grad_p = dir.join("sol.jsonl");
        let rep_p = dir.join("rep.json");
        fs::write(&pred_p, "{\"id\":\"1\",\"answer_type\":\"multipleChoice\",\"category\":\"Math\",\"prediction\":\"C\",\"raw_output\":\"Answer: C\",\"abstained\":false,\"energy_total\":0.5,\"wall_ms\":1.0}\n{\"id\":\"2\",\"answer_type\":\"exactMatch\",\"category\":\"Other\",\"prediction\":\"FOO bar\",\"raw_output\":\"foo  bar.\",\"abstained\":true,\"energy_total\":1.2,\"wall_ms\":1.0}\n").unwrap();
        fs::write(&grad_p, "{\"id\":\"1\",\"answer\":\"C\",\"answer_type\":\"multipleChoice\",\"category\":\"Math\"}\n{\"id\":\"2\",\"answer\":\"foo bar\",\"answer_type\":\"exactMatch\",\"category\":\"Other\"}\n").unwrap();
        let rep = run_hle_grade(&pred_p, &grad_p, &rep_p).unwrap();
        assert_eq!(rep.overall_text_only.correct, 2);
        assert_eq!(rep.abstained_count, 1);
        assert_eq!(rep.selective_answered_hle_b.count, 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
