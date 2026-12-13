pub mod catalog;
pub mod methods;
use catalog::catalog;
use methods::{Accumulator, Summary, fraction, holm, summarize};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// Duplicate keys in signed evidence inputs must not silently select the last record.
fn unique_map<'de, D, V>(deserializer: D) -> Result<BTreeMap<String, V>, D::Error>
where
    D: Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Visitor<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Visitor<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("map with distinct IDs")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((key, value)) = map.next_entry::<String, V>()? {
                if out.insert(key.clone(), value).is_some() {
                    return Err(serde::de::Error::custom(format!("duplicate ID {key}")));
                }
            }
            Ok(out)
        }
    }
    deserializer.deserialize_map(Visitor(std::marker::PhantomData))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(deserialize_with = "unique_map")]
    pub cohorts: BTreeMap<String, Vec<Root>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Root {
    pub id: String,
    pub cluster: String,
    pub max: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    #[serde(deserialize_with = "unique_map")]
    pub comparisons: BTreeMap<String, Submission>,
    #[serde(deserialize_with = "unique_map")]
    pub gates: BTreeMap<String, Gate>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    pub admitted: bool,
    pub evidence: String,
    pub rows: Vec<Pair>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub id: String,
    pub candidate: Outcome,
    pub control: Outcome,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Score(u64),
    ScienceworldTerminalFailure(i16),
    CandidateFailure,
    InfrastructureFailure,
}
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pass,
    Fail,
    Missing,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    pub status: Status,
    pub evidence: String,
}

#[derive(Default, Serialize)]
pub struct ArmCounts {
    pub graded: usize,
    pub candidate_failures: usize,
    pub scienceworld_terminal_failures: usize,
    pub infrastructure_failures: usize,
}
fn normalized(
    outcome: &Outcome,
    cohort: &str,
    max: u64,
    counts: &mut ArmCounts,
) -> Result<Option<methods::Rational>, String> {
    match outcome {
        Outcome::Score(value) if *value <= max => {
            counts.graded += 1;
            Ok(Some(fraction(*value, max)))
        }
        Outcome::Score(value) => Err(format!(
            "score {value} outside 0..={max}; inspect native scoring contract"
        )),
        Outcome::ScienceworldTerminalFailure(-100) if cohort == "h3.scienceworld" && max == 100 => {
            counts.graded += 1;
            counts.scienceworld_terminal_failures += 1;
            Ok(Some(fraction(0, 1)))
        }
        Outcome::ScienceworldTerminalFailure(raw) => Err(format!(
            "invalid certified terminal-failure sentinel {raw} for {cohort}"
        )),
        Outcome::CandidateFailure => {
            counts.graded += 1;
            counts.candidate_failures += 1;
            Ok(Some(fraction(0, 1)))
        }
        Outcome::InfrastructureFailure => {
            counts.infrastructure_failures += 1;
            Ok(None)
        }
    }
}

#[derive(Serialize)]
pub struct Comparison {
    pub available: bool,
    pub evidence: Option<String>,
    pub admitted: bool,
    pub planned_roots: Option<usize>,
    pub submitted_pairs: usize,
    pub paired_graded_roots: usize,
    pub missing_root_ids: Vec<String>,
    pub candidate_counts: ArmCounts,
    pub control_counts: ArmCounts,
    pub registered_p: f64,
    pub paired_descriptives: Option<Summary>,
}

fn compare(
    cohort: &str,
    plan: Option<&Vec<Root>>,
    submission: Option<&Submission>,
) -> Result<Comparison, String> {
    let roots: BTreeMap<&str, &Root> = plan
        .into_iter()
        .flatten()
        .map(|r| (r.id.as_str(), r))
        .collect();
    let (mut candidate, mut control) = (ArmCounts::default(), ArmCounts::default());
    let mut groups: BTreeMap<String, Accumulator> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut paired = 0;
    for pair in submission.into_iter().flat_map(|s| &s.rows) {
        let root = roots
            .get(pair.id.as_str())
            .ok_or_else(|| format!("unplanned root {}", pair.id))?;
        if !seen.insert(pair.id.as_str()) {
            return Err(format!("duplicate score for {}", pair.id));
        }
        let a = normalized(&pair.candidate, cohort, root.max, &mut candidate)?;
        let b = normalized(&pair.control, cohort, root.max, &mut control)?;
        if let (Some(a), Some(b)) = (a, b) {
            let cluster = groups.entry(root.cluster.clone()).or_default();
            cluster.n += 1;
            cluster.candidate += a;
            cluster.control += b;
            paired += 1;
        }
    }
    let admitted = submission.is_some_and(|s| s.admitted);
    let available = !roots.is_empty() && admitted && roots.len() == paired;
    let stats = summarize(groups, available);
    let p = stats
        .as_ref()
        .and_then(|s| s.descriptive_sign_p)
        .unwrap_or(1.0);
    Ok(Comparison {
        available,
        evidence: submission.map(|s| s.evidence.clone()),
        admitted,
        planned_roots: plan.map(Vec::len),
        submitted_pairs: seen.len(),
        paired_graded_roots: paired,
        missing_root_ids: roots
            .keys()
            .filter(|id| !seen.contains(**id))
            .map(|id| (*id).to_string())
            .collect(),
        candidate_counts: candidate,
        control_counts: control,
        registered_p: p,
        paired_descriptives: stats,
    })
}

#[derive(Serialize)]
pub struct Lane {
    pub verdict: &'static str,
    pub max_comparison_p: f64,
    pub family_p: f64,
    pub holm_p: f64,
    pub unavailable_comparisons: Vec<String>,
    pub missing_gates: Vec<String>,
    pub failed_gates: Vec<String>,
    pub below_threshold: Vec<String>,
}
#[derive(Serialize)]
pub struct Report<'a> {
    pub comparisons: BTreeMap<String, Comparison>,
    pub gates: &'a BTreeMap<String, Gate>,
    pub decisions: BTreeMap<String, Lane>,
}

pub fn adjudicate<'a>(manifest: &Manifest, evidence: &'a Evidence) -> Result<Report<'a>, String> {
    let catalog = catalog();
    for (cohort, roots) in &manifest.cohorts {
        if !catalog.comparisons.values().any(|c| c == cohort) {
            return Err(format!("unknown cohort {cohort}"));
        }
        let mut ids = BTreeSet::new();
        for root in roots {
            if root.id.trim().is_empty()
                || root.cluster.trim().is_empty()
                || root.max == 0
                || !ids.insert(&root.id)
            {
                return Err(format!("{cohort}: invalid or duplicate root {}", root.id));
            }
            if cohort == "h3.scienceworld" && root.max != 100 {
                return Err(format!(
                    "{cohort}: pinned ScienceWorld info.score maximum is 100"
                ));
            }
            if root.max != 1
                && !cohort.contains("scienceworld")
                && !cohort.contains("fresh_")
                && !cohort.ends_with("_correction")
            {
                return Err(format!("{cohort}: binary native score requires maximum 1"));
            }
        }
    }
    for (id, submission) in &evidence.comparisons {
        if !catalog.comparisons.contains_key(id) || submission.evidence.trim().is_empty() {
            return Err(format!("unregistered comparison or empty evidence: {id}"));
        }
    }
    for (id, gate) in &evidence.gates {
        if !catalog.gates.contains(id) || gate.evidence.trim().is_empty() {
            return Err(format!("unregistered gate or empty evidence: {id}"));
        }
    }
    let mut comparisons = BTreeMap::new();
    for (id, cohort) in &catalog.comparisons {
        comparisons.insert(
            id.clone(),
            compare(
                cohort,
                manifest.cohorts.get(cohort),
                evidence.comparisons.get(id),
            )
            .map_err(|e| format!("{id}: {e}"))?,
        );
    }
    let mut decisions = BTreeMap::new();
    let lanes = ["h1", "h2", "h3"];
    let mut raw_ps = [1.0; 3];
    for (index, lane) in lanes.iter().enumerate() {
        let prefix = format!("{lane}.");
        let mut result = Lane {
            verdict: "unavailable",
            max_comparison_p: 0.0,
            family_p: 1.0,
            holm_p: 1.0,
            unavailable_comparisons: vec![],
            missing_gates: vec![],
            failed_gates: vec![],
            below_threshold: vec![],
        };
        for (id, comparison) in comparisons.iter().filter(|(id, _)| id.starts_with(&prefix)) {
            result.max_comparison_p = result.max_comparison_p.max(comparison.registered_p);
            if !comparison.available {
                result.unavailable_comparisons.push(id.clone());
            } else if !comparison
                .paired_descriptives
                .as_ref()
                .unwrap()
                .practical_threshold_met
            {
                result.below_threshold.push(id.clone());
            }
        }
        for id in catalog.gates.iter().filter(|id| id.starts_with(&prefix)) {
            match evidence
                .gates
                .get(id)
                .map(|g| g.status)
                .unwrap_or(Status::Missing)
            {
                Status::Missing => result.missing_gates.push(id.clone()),
                Status::Fail => result.failed_gates.push(id.clone()),
                Status::Pass => (),
            }
        }
        if result.unavailable_comparisons.is_empty()
            && result.missing_gates.is_empty()
            && result.failed_gates.is_empty()
        {
            result.family_p = result.max_comparison_p;
        }
        raw_ps[index] = result.family_p;
        decisions.insert(lane.to_string(), result);
    }
    for (i, adjusted) in holm(&raw_ps).into_iter().enumerate() {
        let d = decisions.get_mut(lanes[i]).unwrap();
        d.holm_p = adjusted;
        d.verdict = if !d.failed_gates.is_empty() {
            "failed_control"
        } else if !d.unavailable_comparisons.is_empty() || !d.missing_gates.is_empty() {
            "unavailable"
        } else if d.below_threshold.is_empty() && adjusted <= 0.05 {
            "supported"
        } else {
            "inconclusive"
        };
    }
    Ok(Report {
        comparisons,
        gates: &evidence.gates,
        decisions,
    })
}
