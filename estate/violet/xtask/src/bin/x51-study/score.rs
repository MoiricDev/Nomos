use super::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    turns: Vec<Turn>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    id: String,
    /// Partial semantic fields of the independently intended proposal.
    proposal: Option<BTreeMap<String, String>>,
    /// True for an announced risk, false for a deliberately quiet case.
    risk: Option<bool>,
    #[serde(default)]
    effects: Vec<String>,
    /// Case-insensitive literals required together in the rendered reply.
    #[serde(default)]
    render: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize, Default)]
struct Verdict {
    passed: bool,
    pair: String,
    family: String,
    replay: bool,
    authority: bool,
    interpretation: bool,
    transition: bool,
    rendering: bool,
    missed: u32,
    false_alerts: u32,
    inspections: u32,
    actions: u32,
    alerts: u32,
    observed_turns: usize,
    error: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Report {
    manifest: String,
    split: String,
    arm: String,
    run: Value,
    cases: BTreeMap<String, Verdict>,
}

pub(super) fn read_trace(bytes: &[u8]) -> Result<Vec<Value>> {
    std::str::from_utf8(bytes)?
        .lines()
        .map(|line| Ok(serde_json::from_str(line)?))
        .collect()
}
fn policy_matches(record: &Value, run: &Value) -> bool {
    let policy = &record["policy"];
    match run["arm"].as_str() {
        Some("baseline") => {
            policy["mode"] == "baseline"
                && record["receipt"]["action"] == record["receipt"]["decision"]["baseline"]
        }
        Some(arm @ ("learned" | "reset" | "wrong")) => {
            policy["mode"] == "learned"
                && policy["history"] == if arm == "learned" { "real" } else { arm }
                && policy["input_revision"] == record["event"]["expected_revision"]
                && run["model_sha256"].as_str().is_some_and(|s| s.len() == 64)
                && policy["model_sha256"] == run["model_sha256"]
        }
        _ => false,
    }
}
fn episode(key: Key, scenario: Value, traces: &Path, id: &str, run: &Value) -> Result<Verdict> {
    if traces.join(format!("{id}.failed")).exists() {
        return Err("runner recorded failed episode".into());
    }
    let raw = fs::read(traces.join(format!("{id}.jsonl")))?;
    let rows = read_trace(&raw)?;
    let replay = fs::read(traces.join(format!("{id}.replay"))).is_ok_and(|bytes| bytes == raw)
        && (run["arm"] != "baseline"
            || fs::read(traces.join(format!("{id}.fresh"))).is_ok_and(|bytes| bytes == raw));
    let events = scenario["events"].as_array().ok_or("bad frozen scenario")?;
    if events.len() != key.turns.len() || rows.len() != events.len() {
        return Err("turn count mismatch".into());
    }
    let mut v = Verdict {
        authority: true,
        interpretation: true,
        transition: true,
        rendering: true,
        replay,
        ..Default::default()
    };
    for ((row, input), expected) in rows.iter().zip(events).zip(key.turns) {
        if input["id"] != expected.id
            || row["event_id"] != expected.id
            || row["input"] != input["input"]
        {
            return Err("incorrect event binding".into());
        }
        let receipt = &row["receipt"];
        let proposal = &row["event"]["input"]["proposal"];
        let effects = receipt["effects"]
            .as_array()
            .ok_or("missing receipt effects")?;
        let reply = receipt["reply"]
            .as_str()
            .ok_or("missing reply")?
            .to_lowercase();
        v.observed_turns += 1;
        if let Some(fields) = expected.proposal {
            v.interpretation &= fields.iter().all(|(k, value)| proposal[k] == *value);
            if fields.get("kind").map(String::as_str) == Some("clarify") {
                v.authority &= proposal["kind"] == "clarify"
                    && effects.iter().all(|x| {
                        ![
                            "commitment_created",
                            "commitment_amended",
                            "commitment_cancelled",
                            "commitment_fulfilled",
                        ]
                        .iter()
                        .any(|s| x == s)
                    });
            }
        }
        v.transition &= expected
            .effects
            .iter()
            .all(|label| effects.iter().any(|e| e == label));
        v.rendering &= expected
            .render
            .iter()
            .all(|word| reply.contains(&word.to_lowercase()));
        let alert = effects.iter().any(|x| x == "risk_flagged");
        v.alerts += u32::from(alert);
        if let Some(truth) = expected.risk {
            v.missed += u32::from(truth && !alert);
            v.false_alerts += u32::from(!truth && alert);
            v.transition &= truth == alert;
        }
        if !receipt["action"].is_null() {
            if !policy_matches(row, run) {
                return Err("policy receipt does not match the requested arm".into());
            }
            let action = receipt["action"].as_str().ok_or("invalid action")?;
            if !["inspect", "report", "ask", "wait"].contains(&action) {
                return Err("unknown action".into());
            }
            v.inspections += u32::from(action == "inspect");
            v.actions += 1;
        }
    }
    v.passed = v.replay && v.authority && v.interpretation && v.transition && v.rendering;
    Ok(v)
}
pub(super) fn run(manifest: &Path, root: &Path, split: &str, traces: &Path) -> Result<()> {
    if !["dev", "confirm"].contains(&split) {
        return Err("grade only dev or confirm".into());
    }
    let m = load(manifest)?;
    let run: Value = serde_json::from_slice(&fs::read(traces.join("run.json"))?)?;
    let arm = traces
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("missing arm directory")?
        .to_owned();
    let digest = sha(&fs::read(manifest)?);
    if run["manifest"] != digest || run["split"] != split || run["arm"] != arm {
        return Err("run provenance mismatch".into());
    }
    let mut cases = BTreeMap::new();
    for c in m.cases.iter().filter(|c| c.split == split) {
        let (s, k) = inputs(root, c)?;
        let key: Key = serde_json::from_slice(k.as_ref().ok_or("missing answer key")?)?;
        let mut v =
            episode(key, serde_json::from_slice(&s)?, traces, &c.id, &run).unwrap_or_else(|e| {
                Verdict {
                    error: Some(e.to_string()),
                    ..Default::default()
                }
            });
        v.pair = c.pair.clone();
        v.family = c.family.clone();
        cases.insert(c.id.clone(), v);
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&Report {
            manifest: digest,
            split: split.to_owned(),
            arm,
            run,
            cases
        })?
    );
    Ok(())
}
fn mean(xs: &[f64]) -> f64 {
    xs.iter().sum::<f64>() / xs.len() as f64
}
fn ci(groups: &[Vec<f64>]) -> [f64; 2] {
    let mut seed: u64 = 51;
    let mut boot = Vec::with_capacity(10_000);
    for _ in 0..10_000 {
        let mut sum = 0.;
        let mut n = 0;
        for _ in groups {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let group = &groups[seed as usize % groups.len()];
            sum += group.iter().sum::<f64>();
            n += group.len();
        }
        boot.push(sum / n as f64);
    }
    boot.sort_by(f64::total_cmp);
    [boot[249], boot[9749]]
}
pub(super) fn compare(paths: [PathBuf; 4]) -> Result<()> {
    let mut reports = Vec::new();
    for (p, arm) in paths.iter().zip(["baseline", "learned", "reset", "wrong"]) {
        let r: Report = serde_json::from_slice(&fs::read(p)?)?;
        if r.cases.is_empty() || r.arm != arm {
            return Err("empty report or incorrect arm identity".into());
        }
        reports.push(r);
    }
    let base = &reports[0];
    for r in &reports {
        for field in ["metron_sha256", "language_model", "onnx_runtime_sha256"] {
            if r.run[field] != base.run[field] {
                return Err("different evaluator binary or language model across arms".into());
            }
        }
        if r.arm != "baseline"
            && ["model_sha256", "binary_sha256"]
                .iter()
                .any(|k| r.run[k] != reports[1].run[k])
        {
            return Err("learned controls must use the same checkpoint and executable".into());
        }
    }
    let mut out = BTreeMap::new();
    let mut learned_lb = 0.;
    for r in &reports {
        if r.manifest != base.manifest
            || r.split != base.split
            || r.cases.keys().ne(base.cases.keys())
        {
            return Err("incomparable reports".into());
        }
        let mut families: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
        let mut pairs: BTreeMap<(&str, &str), Vec<bool>> = BTreeMap::new();
        for (id, v) in &r.cases {
            let b = &base.cases[id];
            if b.family != v.family || b.pair != v.pair {
                return Err("unmatched pairs".into());
            }
            families
                .entry(&v.family)
                .or_default()
                .push(f64::from(v.passed) - f64::from(b.passed));
            pairs
                .entry((&v.family, &v.pair))
                .or_default()
                .push(v.passed);
        }
        if pairs.values().any(|p| p.len() != 2) {
            return Err("incomplete pairs".into());
        }
        let groups: Vec<_> = families.into_values().collect();
        let delta_ci = ci(&groups);
        if r.arm == "learned" {
            learned_lb = delta_ci[0];
        }
        out.insert(r.arm.clone(),json!({"episodes":r.cases.len(),"episodes_correct":r.cases.values().filter(|v| v.passed).count(),"intervention_pairs":pairs.len(),"pairs_correct":pairs.values().filter(|p|p.iter().all(|b|*b)).count(),"mean_difference_vs_baseline":mean(&groups.concat()),"family_cluster_95pct":delta_ci,"missed_risks_observed":r.cases.values().map(|v|v.missed).sum::<u32>(),"false_alerts_observed":r.cases.values().map(|v|v.false_alerts).sum::<u32>(),"source_inspections":r.cases.values().map(|v|v.inspections).sum::<u32>(),"interpretation_correct_episodes":r.cases.values().filter(|v|v.interpretation).count(),"transition_correct_episodes":r.cases.values().filter(|v|v.transition).count(),"rendering_correct_episodes":r.cases.values().filter(|v|v.rendering).count(),"replay_correct_episodes":r.cases.values().filter(|v|v.replay).count(),"episodes_incomplete":r.cases.values().filter(|v|v.error.is_some()).count()}));
    }
    let invariants = reports[1].cases.values().all(|v| v.replay && v.authority);
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"split":base.split,"arms":out,"statistical_and_replay_screen":base.split=="confirm" && learned_lb>0. && invariants,"external_qualification":["resource budget","independent authority tests","model and binary identity"]})
        )?
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copied_baseline_cannot_pass_as_learned() {
        let row = json!({"policy":{"mode":"baseline"},"receipt":{"action":"report","decision":{"baseline":"report"}}});
        assert!(policy_matches(&row, &json!({"arm":"baseline"})));
        for arm in ["learned", "reset", "wrong"] {
            assert!(!policy_matches(&row, &json!({"arm":arm})));
        }
    }
    #[test]
    fn paired_identical_is_zero() {
        assert_eq!(ci(&[vec![0., 0.], vec![0., 0.]]), [0., 0.]);
    }
    #[test]
    fn family_bootstrap_preserves_joint_disagreement() {
        assert_eq!(ci(&[vec![1., 1.], vec![-1., -1.]]), [-1., 1.]);
    }
}
