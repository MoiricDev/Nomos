use super::super::runner::{PREDICTIONS_SCHEMA, TRANSLATOR_PREDICTIONS_SCHEMA};
use super::super::translator::{Registration, Stage, variants};
use super::super::types::Pin;
use super::translator_worker::{rendered_episodes, verify_traces, verify_worker, warm_p95};
use super::*;
use std::collections::BTreeSet;

const DECISION_SCHEMA: &str = "violet-x50-funding-decision-v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TranslatorInputs {
    schema: String,
    registration: Pin,
    rubric: Pin,
    arms: Vec<WorkerSheet>,
    pilot_decision: Option<Pin>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkerSheet {
    arm: Arm,
    predictions: Pin,
    grades: Pin,
    worker: Pin,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct SuiteRate {
    passed: usize,
    total: usize,
}

#[derive(Serialize, Deserialize)]
struct Rates {
    dev: SuiteRate,
    sans_io: SuiteRate,
}

#[derive(Serialize, Deserialize)]
struct PairReport {
    left: Arm,
    right: Arm,
    suite: Suite,
    stratum: Option<String>,
    left_rate: f64,
    right_rate: f64,
    n_paired: usize,
    paired_effect: f64,
    bootstrap_ci95: [f64; 2],
    wins: usize,
    losses: usize,
    ties: usize,
}

#[derive(Serialize, Deserialize)]
struct Decision {
    schema: String,
    arm: Arm,
    stage: Stage,
    eligible: bool,
    checkpoint_sha256: String,
    phase0_receipt_sha256: String,
    frozen_sha256: String,
    registration_sha256: String,
    inputs_sha256: String,
    cohort_sha256: String,
    rubric_sha256: String,
    pilot_decision_sha256: Option<String>,
    rates: Rates,
    criteria: BTreeMap<String, bool>,
    warm_p95_us: u64,
    comparisons: Vec<PairReport>,
}

pub fn translator_score(inputs: &Path, expected_sha: &str, out: &Path) -> Result<()> {
    verify_sha(inputs, expected_sha)?;
    let s: TranslatorInputs = read(inputs)?;
    ensure!(
        s.schema == "violet-x50-translator-grading-inputs-v1",
        "invalid translator grading-input schema"
    );
    let r = Registration::load(&s.registration.path, &s.registration.sha256)?;
    let (m, frozen) = r.base()?;
    let [real, wrong, zero] = variants(r.arm)?;
    let expected = [Arm::C0a, Arm::C0b, real, wrong, zero];
    ensure!(
        s.arms.len() == expected.len()
            && expected.iter().all(|a| s.arms.iter().any(|s| s.arm == *a)),
        "expected exactly two pinned baselines and three translator state variants"
    );
    let cohort: Cohort = m.candidates.read()?;
    cohort.validate(false)?;
    s.rubric.verify()?;
    ensure!(
        s.rubric.sha256 == r.rubric_sha256,
        "rubric differs from preregistration"
    );

    let mut units = BTreeMap::new();
    let mut p95 = 0;
    let mut rendered = BTreeSet::new();
    let mut blade = None;
    for sheet in &s.arms {
        let predictions: Predictions = sheet.predictions.read()?;
        let grades: GradeSheet = sheet.grades.read()?;
        let trained = [real, wrong, zero].contains(&sheet.arm);
        let (schema, registration_sha) = if trained {
            (TRANSLATOR_PREDICTIONS_SCHEMA, &s.registration.sha256)
        } else {
            (PREDICTIONS_SCHEMA, &r.base_manifest.sha256)
        };
        ensure!(
            predictions.schema == schema
                && predictions.arm == sheet.arm
                && predictions.manifest_sha256 == *registration_sha
                && predictions.frozen_sha256 == r.frozen.sha256
                && predictions.candidates_sha256 == m.candidates.sha256
                && grades.schema == "violet-x50-independent-grades-v1"
                && grades.predictions_sha256 == sheet.predictions.sha256
                && grades.rubric_sha256 == s.rubric.sha256,
            "trained or baseline grades differ from the frozen prediction envelope"
        );
        let arm_value = serde_json::to_value(sheet.arm)?;
        let identity = verify_worker(
            &sheet.worker,
            &sheet.predictions,
            arm_value.as_str().context("invalid arm name")?,
            &predictions,
            trained.then_some(&r),
        )?;
        ensure!(
            blade.as_ref().is_none_or(|old| old == &identity),
            "mismatched Blade GPU envelope"
        );
        blade = Some(identity);
        if trained {
            verify_traces(&predictions)?;
        }
        if sheet.arm == real {
            p95 = warm_p95(&predictions, frozen.wall_ms * 1000)?;
            rendered = rendered_episodes(&predictions);
        }
        let (arm_units, _) = collect(&cohort, predictions, grades.grades)?;
        ensure!(
            units.insert(sheet.arm, arm_units).is_none(),
            "duplicate funding-screen arm"
        );
    }

    let rates = Rates {
        dev: rate(&units[&real], Suite::Dev),
        sans_io: rate(&units[&real], Suite::SansIo),
    };
    let mut criteria = BTreeMap::new();
    let mut comparisons = Vec::new();
    for baseline in [Arm::C0a, Arm::C0b] {
        for suite in [Suite::Dev, Suite::SansIo] {
            let pair = paired(&units, real, baseline, suite, None, m.seed);
            criteria.insert(
                format!("beat_{baseline:?}_{suite:?}"),
                pair.wins > pair.losses,
            );
            comparisons.push(pair);
        }
        comparisons.extend(stratified(&units, real, baseline, m.seed));
    }
    ensure!(
        units[&wrong].values().any(|u| u.suite == Suite::Dev),
        "no Dev episodes have a registered wrong-episode donor"
    );
    let real_wrong = paired(&units, real, wrong, Suite::Dev, None, m.seed);
    let wrong_zero = paired(&units, wrong, zero, Suite::Dev, None, m.seed);
    if real == Arm::T1 {
        criteria.insert(
            "real_strictly_above_wrong".into(),
            real_wrong.wins > real_wrong.losses,
        );
        criteria.insert(
            "wrong_strictly_above_zero".into(),
            wrong_zero.wins > wrong_zero.losses,
        );
    } else {
        criteria.insert(
            "real_at_least_wrong".into(),
            real_wrong.wins >= real_wrong.losses,
        );
        for (kind, suite) in [
            ("coherent_english_episode", Suite::Dev),
            ("coherent_executable_rust", Suite::SansIo),
        ] {
            criteria.insert(
                kind.into(),
                units[&real].iter().any(|((episode, _), unit)| {
                    unit.pass && unit.suite == suite && rendered.contains(&(suite, episode.clone()))
                }),
            );
        }
        criteria.insert("warm_p95_at_most_2500_ms".into(), p95 <= 2_500_000);
    }
    comparisons.extend([real_wrong, wrong_zero]);
    comparisons.extend(stratified(&units, real, wrong, m.seed));
    comparisons.extend(stratified(&units, wrong, zero, m.seed));
    let pilot_pin = prior_pilot(&s, &r, &rates, &mut criteria)?;
    let eligible = criteria.values().copied().all(|p| p);
    let hash = publish(
        out,
        &Decision {
            schema: DECISION_SCHEMA.into(),
            arm: real,
            stage: r.stage,
            eligible,
            checkpoint_sha256: r.checkpoint_manifest.sha256,
            phase0_receipt_sha256: r.phase0_receipt.sha256,
            frozen_sha256: r.frozen.sha256,
            registration_sha256: s.registration.sha256,
            inputs_sha256: expected_sha.into(),
            cohort_sha256: m.candidates.sha256,
            rubric_sha256: s.rubric.sha256,
            pilot_decision_sha256: pilot_pin,
            rates,
            criteria,
            warm_p95_us: p95,
            comparisons,
        },
    )?;
    println!("decision_sha256={hash} eligible={eligible}");
    Ok(())
}

fn prior_pilot(
    s: &TranslatorInputs,
    r: &Registration,
    rates: &Rates,
    criteria: &mut BTreeMap<String, bool>,
) -> Result<Option<String>> {
    if r.stage == Stage::Pilot {
        ensure!(
            s.pilot_decision.is_none(),
            "pilot must be scored without a prior pilot"
        );
        return Ok(None);
    }
    let pin = s
        .pilot_decision
        .as_ref()
        .context("full or extension scoring requires the eligible pilot")?;
    let pilot: Decision = pin.read()?;
    ensure!(
        pilot.schema == DECISION_SCHEMA
            && pilot.arm == r.arm
            && pilot.stage == Stage::Pilot
            && pilot.eligible
            && pilot.criteria.values().all(|&p| p)
            && pilot.phase0_receipt_sha256 == r.phase0_receipt.sha256
            && pilot.frozen_sha256 == r.frozen.sha256
            && pilot.rubric_sha256 == s.rubric.sha256
            && pilot.rates.dev.total == rates.dev.total
            && pilot.rates.sans_io.total == rates.sans_io.total,
        "prior pilot does not bind to the same arm and frozen evaluation envelope"
    );
    criteria.insert(
        "dev_at_least_pilot".into(),
        rates.dev.passed >= pilot.rates.dev.passed,
    );
    criteria.insert(
        "sans_io_at_least_pilot".into(),
        rates.sans_io.passed >= pilot.rates.sans_io.passed,
    );
    Ok(Some(pin.sha256.clone()))
}

fn rate(units: &Units, suite: Suite) -> SuiteRate {
    let mut counts = SuiteRate {
        passed: 0,
        total: 0,
    };
    for unit in units.values().filter(|u| u.suite == suite) {
        counts.passed += usize::from(unit.pass);
        counts.total += 1;
    }
    counts
}

fn comparisons_by_key(
    units: &BTreeMap<Arm, Units>,
    left: Arm,
    right: Arm,
) -> impl Iterator<Item = (Suite, &str, bool, bool)> {
    units[&right].iter().filter_map(move |(key, r)| {
        units[&left]
            .get(key)
            .map(|l| (r.suite, key.1.as_str(), l.pass, r.pass))
    })
}

fn paired(
    units: &BTreeMap<Arm, Units>,
    left: Arm,
    right: Arm,
    suite: Suite,
    stratum: Option<String>,
    seed: u64,
) -> PairReport {
    let pairs: Vec<_> = comparisons_by_key(units, left, right)
        .filter(|(group, label, _, _)| {
            *group == suite && stratum.as_deref().is_none_or(|s| s == *label)
        })
        .map(|(_, _, l, r)| (l, r))
        .collect();
    let result = compare(suite, stratum, &pairs, seed);
    PairReport {
        left,
        right,
        suite,
        stratum: result.stratum,
        left_rate: result.k32_rate,
        right_rate: result.control_rate,
        n_paired: result.n_paired,
        paired_effect: result.paired_effect,
        bootstrap_ci95: result.bootstrap_ci95,
        wins: result.wins,
        losses: result.losses,
        ties: result.ties,
    }
}

fn stratified(units: &BTreeMap<Arm, Units>, left: Arm, right: Arm, seed: u64) -> Vec<PairReport> {
    use std::collections::BTreeSet;
    let mut strata = BTreeSet::new();
    for (suite, stratum, _, _) in comparisons_by_key(units, left, right) {
        strata.insert((suite, stratum.to_owned()));
    }
    strata
        .into_iter()
        .map(|(suite, stratum)| paired(units, left, right, suite, Some(stratum), seed))
        .collect()
}

#[cfg(test)]
mod tests;
