//! Study X-47 `P3` trend/margin helpers and `P4` (`X-17` `192 + 384` vs Jaccard/Dice) evaluator (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use leonardo_lexical::x46_barb::x17_fresh384::{
    X17Family, X17FreshProbe, X17Witness, score_x17_lexical_baselines,
};
use serde::Deserialize;

use crate::x47_eval_gates::X47CascadeConfig;
use crate::x47_eval_types::{
    P4GateReport, X17SplitBreakdown, apply_holm_bonferroni, paired_contrast,
};

#[derive(Deserialize)]
struct X17SolRow {
    root_id: String,
    #[serde(default)]
    family: String,
    #[serde(default)]
    equal_bag: bool,
    equiv_slot: String,
    #[serde(default)]
    anchor_rust: String,
    #[serde(default)]
    equiv_rust: String,
    #[serde(default)]
    near_miss_rust: String,
}

#[derive(Deserialize)]
struct X17PredRow {
    root_id: String,
    selected_slot: String,
}

pub(crate) fn ols_slope_and_spearman(ys: &[f64]) -> (f64, f64) {
    let n = ys.len();
    if n < 2 {
        return (0.0, 0.0);
    }
    let nf = n as f64;
    let mx = (nf - 1.0) / 2.0;
    let my = ys.iter().sum::<f64>() / nf;
    let (mut num, mut den) = (0.0, 0.0);
    for (i, &y) in ys.iter().enumerate() {
        let dx = i as f64 - mx;
        num += dx * (y - my);
        den += dx * dx;
    }
    let slope = if den > 0.0 { num / den } else { 0.0 };

    let mut ranked: Vec<(usize, f64)> = ys.iter().copied().enumerate().collect();
    ranked.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut yr = vec![0.0_f64; n];
    let mut i = 0usize;
    while i < n {
        let mut j = i + 1;
        while j < n && (ranked[j].1 - ranked[i].1).abs() <= 1e-12 {
            j += 1;
        }
        let avg_rank = 0.5 * ((i + 1 + j) as f64);
        for k in i..j {
            yr[ranked[k].0] = avg_rank;
        }
        i = j;
    }
    let (mut snum, mut sx, mut sy) = (0.0, 0.0, 0.0);
    let mr = 0.5 * (nf + 1.0);
    for (idx, &y_rank) in yr.iter().enumerate() {
        let dx = (idx + 1) as f64 - mr;
        let dy = y_rank - mr;
        snum += dx * dy;
        sx += dx * dx;
        sy += dy * dy;
    }
    let rho = if sx > 0.0 && sy > 0.0 {
        snum / (sx * sy).sqrt()
    } else {
        0.0
    };
    (slope, rho)
}

pub(crate) fn load_margins(margin_dir: Option<&str>, rung_key: &str, outs: &[bool]) -> f64 {
    if let Some(dir) = margin_dir {
        let p = Path::new(dir).join(format!("margins_{rung_key}.json"));
        if p.is_file()
            && let Ok(raw) = fs::read_to_string(&p)
            && let Ok(vals) = serde_json::from_str::<Vec<f64>>(&raw)
            && !vals.is_empty()
        {
            return vals.iter().sum::<f64>() / vals.len() as f64;
        }
    }
    outs.iter().filter(|&&b| b).count() as f64 / outs.len().max(1) as f64
}

pub(crate) fn eval_p4_x17(cfg: &X47CascadeConfig) -> Result<P4GateReport> {
    let mut pred_map = BTreeMap::new();
    for line in fs::read_to_string(&cfg.x17_predictions_jsonl)?.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let r: X17PredRow = serde_json::from_str(line)?;
        pred_map.insert(r.root_id, r.selected_slot);
    }

    let (mut cand_all, mut jacc_all, mut dice_all) = (Vec::new(), Vec::new(), Vec::new());
    let mut breakdowns = Vec::new();
    let (mut eq_bag_ok, mut eq_bag_tot) = (0usize, 0usize);

    let mut eval_file = |label: &str, path: &Path| -> Result<()> {
        let raw = fs::read_to_string(path).with_context(|| format!("read {path:?}"))?;
        let mut rows = Vec::new();
        for line in raw.lines() {
            if !line.trim().is_empty() {
                rows.push(serde_json::from_str::<X17SolRow>(line)?);
            }
        }
        let (mut c_n, mut j_n, mut d_n) = (0usize, 0usize, 0usize);
        for row in &rows {
            let c_ok = pred_map
                .get(&row.root_id)
                .is_some_and(|s| s == &row.equiv_slot);
            if row.equal_bag {
                eq_bag_tot += 1;
                eq_bag_ok += usize::from(c_ok);
            }
            let (j_ok, d_ok) = if !row.anchor_rust.is_empty() {
                let probe = X17FreshProbe {
                    root_id: row.root_id.clone(),
                    family: X17Family::ComparatorBoundary,
                    equal_bag: row.equal_bag,
                    anchor_rust: row.anchor_rust.clone(),
                    equiv_rust: row.equiv_rust.clone(),
                    near_miss_rust: row.near_miss_rust.clone(),
                    witness: X17Witness {
                        a: 0,
                        b: 0,
                        flag: false,
                    },
                    witness_count: 1,
                };
                let sc = score_x17_lexical_baselines(&[probe]);
                (sc.jaccard_correct == 1, sc.dice_correct == 1)
            } else {
                (false, false)
            };
            c_n += usize::from(c_ok);
            j_n += usize::from(j_ok);
            d_n += usize::from(d_ok);
            cand_all.push(c_ok);
            jacc_all.push(j_ok);
            dice_all.push(d_ok);
            let _ = &row.family;
        }
        breakdowns.push(X17SplitBreakdown {
            label: label.into(),
            n_total: rows.len(),
            candidate_correct: c_n,
            jaccard_correct: j_n,
            dice_correct: d_n,
        });
        Ok(())
    };

    if let Some(p192) = &cfg.x17_192_solutions_jsonl {
        eval_file("x17_192_historical", Path::new(p192))?;
    }
    eval_file("x17_384_fresh", Path::new(&cfg.x17_384_solutions_jsonl))?;

    let mut contrasts = vec![
        paired_contrast("jaccard", &cand_all, &jacc_all),
        paired_contrast("dice", &cand_all, &dice_all),
    ];
    let holm_ok = apply_holm_bonferroni(&mut contrasts, 0.05);
    let passed = holm_ok && eq_bag_ok * 2 > eq_bag_tot.max(1);
    Ok(P4GateReport {
        passed,
        total_roots: cand_all.len(),
        candidate_correct: cand_all.iter().filter(|&&b| b).count(),
        jaccard_correct: jacc_all.iter().filter(|&&b| b).count(),
        dice_correct: dice_all.iter().filter(|&&b| b).count(),
        equal_bag_correct: eq_bag_ok,
        equal_bag_total: eq_bag_tot,
        contrasts,
        breakdowns,
    })
}
