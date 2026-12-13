use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use super::cohort::{Cohort, Suite};
use super::runner::Predictions;
use super::types::{Arm, publish, read, verify_sha};
pub use translator_score::translator_score;

mod translator_score;
mod translator_worker;

use crate::sys_metrics::{Rng64, sha256_bytes, sha256_file};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grade {
    episode: String,
    turn: usize,
    pass: bool,
    candidate_covered: Option<bool>,
    selected_correct: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GradeSheet {
    schema: String,
    predictions_sha256: String,
    rubric_sha256: String,
    grades: Vec<Grade>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheet {
    arm: Arm,
    predictions: super::types::Pin,
    grades: super::types::Pin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inputs {
    schema: String,
    cohort: super::types::Pin,
    rubric: super::types::Pin,
    arms: Vec<Sheet>,
    bootstrap_seed: u64,
}

#[derive(Clone, Copy)]
struct Unit {
    pass: bool,
    suite: Suite,
}

#[derive(Default, Serialize)]
struct Counts {
    eligible: usize,
    covered: usize,
    selected_correct: usize,
    selected_correct_when_covered: usize,
}

#[derive(Serialize)]
struct Comparison {
    suite: Suite,
    stratum: Option<String>,
    n_paired: usize,
    k32_rate: f64,
    control_rate: f64,
    paired_effect: f64,
    bootstrap_ci95: [f64; 2],
    wins: usize,
    losses: usize,
    ties: usize,
}

#[derive(Serialize)]
struct ArmReport {
    arm: Arm,
    coverage_by_stratum: BTreeMap<String, Counts>,
    comparisons: Vec<Comparison>,
}

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    inputs_sha256: String,
    frozen_sha256: String,
    bootstrap_seed: u64,
    grading_unit: &'static str,
    arms: Vec<ArmReport>,
}

type Units = BTreeMap<(String, String), Unit>;

pub fn score(inputs: &Path, expected_sha: &str, out: &Path) -> Result<()> {
    verify_sha(inputs, expected_sha)?;
    let s: Inputs = read(inputs)?;
    ensure!(
        s.schema == "violet-x50-grading-inputs-v1",
        "invalid scoring inputs"
    );
    let cohort: Cohort = s.cohort.read()?;
    cohort.validate(false)?;
    s.rubric.verify()?;
    let mut units = BTreeMap::new();
    let mut counts = BTreeMap::new();
    let mut common_freeze: Option<String> = None;
    let mut common_manifest: Option<String> = None;
    for sheet in &s.arms {
        let predictions: Predictions = sheet.predictions.read()?;
        let grades: GradeSheet = sheet.grades.read()?;
        ensure!(
            grades.schema == "violet-x50-independent-grades-v1"
                && grades.predictions_sha256 == sheet.predictions.sha256
                && grades.rubric_sha256 == s.rubric.sha256
                && predictions.schema == "violet-x50-predictions-v1"
                && predictions.arm == sheet.arm
                && predictions.candidates_sha256 == s.cohort.sha256,
            "grade sheet or predictions do not bind to registered inputs"
        );
        bind_common(&mut common_freeze, predictions.frozen_sha256.clone())?;
        bind_common(&mut common_manifest, predictions.manifest_sha256.clone())?;
        let (arm_units, coverage) = collect(&cohort, predictions, grades.grades)?;
        ensure!(
            units.insert(sheet.arm, arm_units).is_none(),
            "duplicate score arm"
        );
        counts.insert(sheet.arm, coverage);
    }
    ensure!(
        units.keys().copied().eq(Arm::ALL),
        "missing scored arm or attribution control"
    );

    let mut reports = Vec::new();
    for arm in Arm::ALL {
        let mut groups = BTreeMap::<(Suite, Option<String>), Vec<(bool, bool)>>::new();
        for ((id, stratum), unit) in &units[&arm] {
            let real = &units[&Arm::K32][&(id.clone(), stratum.clone())];
            groups
                .entry((unit.suite, None))
                .or_default()
                .push((real.pass, unit.pass));
            groups
                .entry((unit.suite, Some(stratum.clone())))
                .or_default()
                .push((real.pass, unit.pass));
        }
        reports.push(ArmReport {
            arm,
            coverage_by_stratum: counts.remove(&arm).context("missing coverage")?,
            comparisons: groups
                .into_iter()
                .map(|((suite, stratum), pairs)| compare(suite, stratum, &pairs, s.bootstrap_seed))
                .collect(),
        });
    }
    let hash = publish(
        out,
        &Report {
            schema: "violet-x50-paired-report-v1",
            inputs_sha256: sha256_file(inputs)?,
            frozen_sha256: common_freeze.context("missing preregistration digest")?,
            bootstrap_seed: s.bootstrap_seed,
            grading_unit: "Dev episodes, SansIO tasks, diagnostic turns",
            arms: reports,
        },
    )?;
    println!("report_sha256={hash}");
    Ok(())
}

fn bind_common(current: &mut Option<String>, digest: String) -> Result<()> {
    ensure!(super::types::hex_digest(&digest, 64), "invalid digest");
    if let Some(old) = current {
        ensure!(old == &digest, "scores across different frozen inputs");
    } else {
        *current = Some(digest);
    }
    Ok(())
}

fn collect(
    cohort: &Cohort,
    predictions: Predictions,
    grades: Vec<Grade>,
) -> Result<(Units, BTreeMap<String, Counts>)> {
    let arm = predictions.arm;
    let mut rows = BTreeMap::new();
    for row in predictions.rows {
        let key = (row.episode.clone(), row.turn);
        ensure!(rows.insert(key, row).is_none(), "duplicate prediction");
    }
    let mut grades_by_key = BTreeMap::new();
    for grade in grades {
        let key = (grade.episode.clone(), grade.turn);
        ensure!(
            grades_by_key.insert(key, grade).is_none(),
            "duplicate grade"
        );
    }

    let mut units = BTreeMap::new();
    let mut counts: BTreeMap<String, Counts> = BTreeMap::new();
    for ep in &cohort.episodes {
        if arm.wrong_episode() && ep.wrong_episode.is_none() {
            continue;
        }
        let mut episode_pass = true;
        for (i, turn) in ep.turns.iter().enumerate() {
            let key = (ep.id.clone(), i);
            let grade = grades_by_key.remove(&key);
            let row = rows.remove(&key);
            if let Some(row) = &row {
                let input_sha256 = sha256_bytes(&serde_json::to_vec(&(
                    ep.id.as_str(),
                    ep.system.as_str(),
                    ep.domain.as_str(),
                    i,
                    turn,
                ))?);
                ensure!(
                    row.suite == ep.suite
                        && row.stratum == ep.stratum
                        && row.input_sha256 == input_sha256,
                    "row does not bind to prompt"
                );
            }
            let pass = grade_turn(row, grade, &mut counts, ep.suite, &ep.stratum)?;
            episode_pass &= pass;
            if ep.suite == Suite::Diagnostics {
                units.insert(
                    (format!("{}-turn-{i}", ep.id), ep.stratum.clone()),
                    Unit {
                        pass,
                        suite: ep.suite,
                    },
                );
            }
        }
        if ep.suite != Suite::Diagnostics {
            units.insert(
                (ep.id.clone(), ep.stratum.clone()),
                Unit {
                    pass: episode_pass,
                    suite: ep.suite,
                },
            );
        }
    }
    ensure!(
        rows.is_empty() && grades_by_key.is_empty(),
        "unknown prediction or grade key"
    );
    Ok((units, counts))
}

fn grade_turn(
    row: Option<super::runner::Row>,
    grade: Option<Grade>,
    counts: &mut BTreeMap<String, Counts>,
    suite: Suite,
    stratum: &str,
) -> Result<bool> {
    let response = match row {
        Some(row) if row.error.is_none() => row.response,
        Some(row) => {
            ensure!(row.response.is_none(), "failed row has a response");
            None
        }
        None => None,
    };
    let Some(response) = response else {
        ensure!(
            grade.as_ref().is_none_or(|g| !g.pass),
            "missing result graded as pass"
        );
        return Ok(false);
    };
    let grade = grade.context("missing independent grade")?;
    let has_menu = ["proposals", "candidates"].iter().any(|key| {
        response["trace"][key]
            .as_array()
            .is_some_and(|menu| !menu.is_empty())
    });
    match (grade.candidate_covered, grade.selected_correct) {
        (Some(covered), Some(correct)) => {
            ensure!(
                (!covered || has_menu) && (!correct || covered),
                "invalid menu grade"
            );
            let c = counts.entry(format!("{suite:?}/{stratum}")).or_default();
            c.eligible += 1;
            c.covered += usize::from(covered);
            c.selected_correct += usize::from(correct);
            c.selected_correct_when_covered += usize::from(correct && covered);
        }
        (None, None) if !has_menu => {}
        _ => anyhow::bail!("missing or partial menu grade"),
    }
    Ok(grade.pass)
}

fn compare(suite: Suite, stratum: Option<String>, pairs: &[(bool, bool)], seed: u64) -> Comparison {
    let n = pairs.len();
    let k32 = pairs.iter().filter(|&&(x, _)| x).count();
    let control = pairs.iter().filter(|&&(_, y)| y).count();
    let wins = pairs.iter().filter(|&&(x, y)| x && !y).count();
    let losses = pairs.iter().filter(|&&(x, y)| !x && y).count();
    let diffs: Vec<_> = pairs
        .iter()
        .map(|&(x, y)| i32::from(x) - i32::from(y))
        .collect();
    let mut rng = Rng64::new(seed);
    let mut bootstrap: Vec<i32> = (0..10_000)
        .map(|_| {
            (0..n)
                .map(|_| diffs[(rng.next_u64() % n as u64) as usize])
                .sum()
        })
        .collect();
    bootstrap.sort_unstable();
    let count = n as f64;
    Comparison {
        suite,
        stratum,
        n_paired: n,
        k32_rate: k32 as f64 / count,
        control_rate: control as f64 / count,
        paired_effect: (k32 as f64 - control as f64) / count,
        bootstrap_ci95: [
            f64::from(bootstrap[249]) / count,
            f64::from(bootstrap[9749]) / count,
        ],
        wins,
        losses,
        ties: n - wins - losses,
    }
}

#[cfg(test)]
mod score_tests;
