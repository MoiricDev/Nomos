use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use leonardo_flywheel::sys_metrics::sha256_file;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::decision::{Decision, project};
use super::protocol::validate_frozen;
use super::schema::{
    Candidates, DEPTHS, Episode, FailureStage, Frozen, KINDS, Kind, RunIdentity, WorkKey,
    publish_json, read_json,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expectations {
    schema: String,
    cases: Vec<KeyCase>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyCase {
    id: String,
    variants: Vec<KeyVariant>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyVariant {
    kind: Kind,
    expected_decision: Decision,
}

#[derive(Serialize)]
struct Receipt<'a> {
    schema: &'static str,
    scorer_sha256: String,
    candidates_sha256: &'a str,
    frozen_sha256: &'a str,
    expectations_sha256: &'a str,
    run: &'a RunIdentity,
    by_family_and_depth: BTreeMap<String, BTreeMap<u64, Counts>>,
    rows: Vec<Row<'a>>,
}

#[derive(Default, Serialize)]
struct Counts {
    assigned_cases: usize,
    observed_plans: usize,
    correct_plans: usize,
    completed_variants: usize,
    scorable_rendered_variants: usize,
    correct_rendered_variants: usize,
    plan_pairs: Pairs,
    rendered_pairs: Pairs,
    outcomes: BTreeMap<Attribution, usize>,
}

#[derive(Default, Serialize)]
struct Pairs {
    comparable_paraphrase_pairs: usize,
    invariant_pairs: usize,
    correct_paraphrase_pairs: usize,
    comparable_changed_pairs: usize,
    sensitive_pairs: usize,
    correct_changed_pairs: usize,
    correct_triplets: usize,
}

#[derive(Serialize)]
struct Row<'a> {
    key: &'a WorkKey,
    expected: &'a Decision,
    plan: Option<Decision>,
    rendered: Option<Decision>,
    attribution: Attribution,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Attribution {
    Correct,
    SessionFailure,
    RenderingFailure,
    FidelityFailure,
    RendererFallback,
    MalformedDecision,
    ProposalUnavailable,
    ProposalInvalid,
    VerifierErrorReported,
    CheckedOutcomeMismatch,
    RouteMismatch,
    DirectValueMismatch,
}

pub fn score(
    candidates_path: &Path,
    frozen_path: &Path,
    key_path: &Path,
    output: &Path,
) -> Result<()> {
    let (candidates, candidates_sha256) = read_json::<Candidates>(candidates_path)?;
    candidates.validate()?;
    let (frozen, frozen_sha256) = read_json::<Frozen>(frozen_path)?;
    ensure!(
        frozen.run.candidates_sha256 == candidates_sha256,
        "candidate file differs from frozen inputs"
    );
    validate_frozen(&frozen, &candidates)?;
    let (key, expectations_sha256) = read_json::<Expectations>(key_path)?;
    ensure!(
        frozen.run.config.fixture.expectations_sha256 == expectations_sha256,
        "scoring key differs from the pre-frozen key digest"
    );
    let keys = validate_key(&key, &candidates)?;
    let mut receipt = Receipt {
        schema: "x50-semantic-score-v1",
        scorer_sha256: sha256_file(&std::env::current_exe()?)?,
        candidates_sha256: &candidates_sha256,
        frozen_sha256: &frozen_sha256,
        expectations_sha256: &expectations_sha256,
        run: &frozen.run,
        by_family_and_depth: BTreeMap::new(),
        rows: Vec::new(),
    };
    let work: Vec<_> = candidates.work().zip(&frozen.episodes).collect();
    let (groups, remainder) = work.as_chunks::<3>();
    ensure!(remainder.is_empty(), "incomplete frozen variant group");
    for group in groups {
        let (work_key, case, _) = &group[0].0;
        let counts = receipt
            .by_family_and_depth
            .entry(case.family.clone())
            .or_default()
            .entry(work_key.depth)
            .or_default();
        counts.assigned_cases += 1;
        let expected = keys[case.id.as_str()];
        let requires_value = expected.iter().any(|decision| decision.requires_value());
        let rows = std::array::from_fn::<_, 3, _>(|idx| {
            let ((_, _, variant), episode) = &group[idx];
            evaluate(episode, expected[idx], variant.turns.len(), requires_value)
        });
        for row in &rows {
            counts.completed_variants += usize::from(!matches!(
                row.attribution,
                Attribution::SessionFailure
                    | Attribution::RenderingFailure
                    | Attribution::FidelityFailure
            ));
            counts.scorable_rendered_variants += usize::from(row.rendered.is_some());
            counts.correct_rendered_variants +=
                usize::from(row.rendered.as_ref() == Some(row.expected));
            counts.observed_plans += usize::from(row.plan.is_some());
            counts.correct_plans += usize::from(row.plan.as_ref() == Some(row.expected));
            *counts.outcomes.entry(row.attribution).or_default() += 1;
        }
        counts
            .plan_pairs
            .add(rows.each_ref().map(|row| row.plan.as_ref()), expected);
        counts
            .rendered_pairs
            .add(rows.each_ref().map(|row| row.rendered.as_ref()), expected);
        receipt.rows.extend(rows);
    }
    for depths in receipt.by_family_and_depth.values() {
        ensure!(
            depths.keys().copied().eq(DEPTHS),
            "family lacks planned depths"
        );
    }
    publish_json(output, &receipt)?;
    eprintln!(
        "Scored {} frozen trajectories at {}",
        receipt.rows.len(),
        output.display()
    );
    Ok(())
}

fn validate_key<'a>(
    key: &'a Expectations,
    candidates: &Candidates,
) -> Result<BTreeMap<&'a str, [&'a Decision; 3]>> {
    ensure!(
        key.schema == "x50-semantic-key-v1" && key.cases.len() == candidates.cases.len(),
        "unexpected key schema or count"
    );
    let mut keys = BTreeMap::new();
    for case in &key.cases {
        let lookup = |kind| {
            case.variants
                .iter()
                .find(|v| v.kind == kind)
                .map(|v| &v.expected_decision)
                .with_context(|| format!("missing {kind:?} expectation for {}", case.id))
        };
        ensure!(
            case.variants.len() == KINDS.len(),
            "wrong expectation variant count"
        );
        let expected = [
            lookup(Kind::Original)?,
            lookup(Kind::Paraphrase)?,
            lookup(Kind::Changed)?,
        ];
        let requires_value = expected.iter().any(|decision| decision.requires_value());
        for decision in expected {
            decision.validate()?;
            ensure!(
                !requires_value || !matches!(decision, Decision::Direct { value: None }),
                "case {} mixes route-only and value-scored direct expectations",
                case.id
            );
        }
        ensure!(
            expected[0] == expected[1] && expected[0] != expected[2],
            "invalid paired expectations for {}",
            case.id
        );
        ensure!(
            keys.insert(case.id.as_str(), expected).is_none(),
            "duplicate key case {}",
            case.id
        );
    }
    ensure!(
        candidates
            .cases
            .iter()
            .all(|case| keys.contains_key(case.id.as_str())),
        "key IDs differ from candidate IDs"
    );
    Ok(keys)
}

fn evaluate<'a>(
    episode: &'a Episode,
    expected: &'a Decision,
    turns: usize,
    requires_value: bool,
) -> Row<'a> {
    let response = episode.turns.last().map(|turn| &turn.response);
    let trace = response
        .map(|value| &value["trace"])
        .unwrap_or(&Value::Null);
    let is_final = episode.failure.as_ref().is_none_or(|failure| {
        matches!(
            failure.stage,
            FailureStage::RenderingFailure | FailureStage::FidelityFailure
        ) && failure.revision == turns as u64
    });
    let plan = is_final
        .then(|| project(trace, requires_value, None))
        .flatten();
    let rendered = (episode.failure.is_none() && trace["fidelity"] != "direct_fallback")
        .then(|| {
            project(
                trace,
                requires_value,
                response.and_then(|r| r["reply"].as_str()),
            )
        })
        .flatten();
    let attribution = attribute(episode, expected, rendered.as_ref(), trace);
    Row {
        key: &episode.key,
        expected,
        plan,
        rendered,
        attribution,
    }
}

fn attribute(
    episode: &Episode,
    expected: &Decision,
    rendered: Option<&Decision>,
    trace: &Value,
) -> Attribution {
    if let Some(failure) = &episode.failure {
        return match failure.stage {
            FailureStage::RenderingFailure => Attribution::RenderingFailure,
            FailureStage::FidelityFailure => Attribution::FidelityFailure,
            _ => Attribution::SessionFailure,
        };
    }
    if trace["fidelity"] == "direct_fallback" {
        return Attribution::RendererFallback;
    }
    let Some(rendered) = rendered else {
        return Attribution::MalformedDecision;
    };
    if rendered == expected {
        return Attribution::Correct;
    }
    match (expected, rendered) {
        (Decision::Verify { .. }, _) if trace["proposal_coverage"] == "none" => {
            Attribution::ProposalUnavailable
        }
        (Decision::Verify { .. }, _) if trace["proposal_coverage"] == "invalid" => {
            Attribution::ProposalInvalid
        }
        (Decision::Verify { .. }, Decision::Verify { .. }) => Attribution::CheckedOutcomeMismatch,
        (Decision::Verify { .. }, _) if trace["verification_error"].is_string() => {
            Attribution::VerifierErrorReported
        }
        (Decision::Direct { .. }, Decision::Direct { .. }) => Attribution::DirectValueMismatch,
        _ => Attribution::RouteMismatch,
    }
}

impl Pairs {
    fn add(&mut self, actual: [Option<&Decision>; 3], expected: [&Decision; 3]) {
        let [original, paraphrase, changed] = actual;
        if let (Some(a), Some(b)) = (original, paraphrase) {
            self.comparable_paraphrase_pairs += 1;
            self.invariant_pairs += usize::from(a == b);
            self.correct_paraphrase_pairs += usize::from(a == expected[0] && b == expected[1]);
        }
        if let (Some(a), Some(c)) = (original, changed) {
            self.comparable_changed_pairs += 1;
            self.sensitive_pairs += usize::from(a != c);
            self.correct_changed_pairs += usize::from(a == expected[0] && c == expected[2]);
        }
        self.correct_triplets += usize::from(actual == expected.map(Some));
    }
}

#[cfg(test)]
#[path = "score_tests.rs"]
mod tests;
