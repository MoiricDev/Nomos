use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::error::Error;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;

const CAPACITIES: [i16; 3] = [3, 5, 7];
const RESERVOIR_ACTIONS: [&str; 3] = ["raise", "take", "reverse"];
const TEST_GROUPS: usize = 6;

type Fallible<T> = Result<T, Box<dyn Error>>;
type State = [i16; 2];

#[derive(Deserialize)]
struct Payload {
    observations: Vec<i16>,
}

#[derive(Deserialize)]
struct Row {
    split: String,
    family: (String, i16, bool),
    group: String,
    canonical_actions: Vec<String>,
    replay: Vec<State>,
    payload: Payload,
}

enum Evidence {
    Exhaustive { checked_transitions: usize },
    Counterexample(Value),
    Sample(Value),
    NoObservations,
}

fn claim(id: &str, scope: Value, evidence: Evidence) -> Value {
    let (verdict, detail) = match evidence {
        Evidence::Exhaustive {
            checked_transitions,
        } => (
            "Proved",
            json!({"checked_transitions": checked_transitions}),
        ),
        Evidence::Counterexample(witness) => ("Refuted", witness),
        Evidence::Sample(measurement) => ("Tested", measurement),
        Evidence::NoObservations => ("Unknown", json!({"observed_rows": 0})),
    };
    json!({"id": id, "scope": scope, "verdict": verdict, "evidence": detail})
}

fn reservoir(
    capacity: i16,
    shifted: bool,
    [level, direction]: State,
    action: &str,
) -> Fallible<State> {
    let step = match action {
        "raise" => 1,
        "take" if shifted => -2,
        "take" => -1,
        "reverse" => return Ok([level, direction ^ 1]),
        _ => return Err("unexpected reservoir action".into()),
    };
    let signed_step = if direction == 0 { step } else { -step };
    Ok([(level + signed_step).clamp(0, capacity), direction])
}

fn rotor(capacity: i16, [position, speed]: State, action: &str) -> Fallible<State> {
    let span = capacity + 1;
    let next_speed = (speed + 1) % 3;
    match action {
        "turn" => Ok([(position + next_speed) % span, next_speed]),
        "brake" => Ok([position, 0]),
        "coast" => Ok([(position + speed) % span, speed]),
        _ => Err("unexpected rotor action".into()),
    }
}

fn prove_closure() -> Fallible<Evidence> {
    let mut checked_transitions = 0;
    for capacity in CAPACITIES {
        for shifted in [false, true] {
            for level in 0..=capacity {
                for direction in 0..=1 {
                    for action in RESERVOIR_ACTIONS {
                        let [next_level, next_direction] =
                            reservoir(capacity, shifted, [level, direction], action)?;
                        if !(0..=capacity).contains(&next_level)
                            || !(0..=1).contains(&next_direction)
                        {
                            return Err(format!("state closure fails at {capacity}/{shifted}/{level}/{direction}/{action}").into());
                        }
                        checked_transitions += 1;
                    }
                }
            }
        }
    }
    Ok(Evidence::Exhaustive {
        checked_transitions,
    })
}

fn find_counterexample(rows: &[Row]) -> Fallible<Evidence> {
    for row in rows {
        let (kind, capacity, shifted) = &row.family;
        if kind != "reservoir" || !shifted {
            continue;
        }
        for (index, (pair, action)) in row
            .replay
            .windows(2)
            .zip(&row.canonical_actions)
            .enumerate()
        {
            let before = pair[0];
            let after = reservoir(*capacity, *shifted, before, action)?;
            if after != pair[1] {
                return Err("counterexample trace disagrees with the transition checker".into());
            }
            if (after[0] - before[0]).abs() > 1 {
                return Ok(Evidence::Counterexample(json!({
                    "group": row.group, "capacity": capacity, "shifted": shifted,
                    "step": index, "action": action, "before": before, "after": after
                })));
            }
        }
    }
    Err("published evaluator supplied no counterexample to unit motion".into())
}

fn test_rotor_observations(rows: &[Row]) -> Fallible<Evidence> {
    let mut available = BTreeSet::new();
    let mut groups = Vec::new();
    let mut traces = BTreeSet::new();
    let mut checked_steps = 0_usize;
    for row in rows
        .iter()
        .filter(|row| row.family.0 == "rotor" && row.split == "long_horizon")
    {
        let group = row.group.as_str();
        if available.insert(group) && groups.len() < TEST_GROUPS {
            groups.push(group);
        }
        if !groups.contains(&group) {
            continue;
        }
        let first = row.replay.first().ok_or("empty sampled trace")?;
        if !traces.insert((group, *first)) {
            continue;
        }
        if row.family.2
            || row.replay.len() != row.canonical_actions.len() + 1
            || !row
                .replay
                .iter()
                .map(|state| state[0])
                .eq(row.payload.observations.iter().copied())
        {
            return Err("sample violates the regular rotor projection".into());
        }
        for (pair, action) in row.replay.windows(2).zip(&row.canonical_actions) {
            if rotor(row.family.1, pair[0], action)? != pair[1] {
                return Err("sample does not replay".into());
            }
            checked_steps += 1;
        }
    }
    if groups.len() != TEST_GROUPS || groups.len() >= available.len() {
        return Err("frozen sample count is not a strict subset of available groups".into());
    }
    Ok(Evidence::Sample(json!({
        "groups": groups, "available_groups": available.len(),
        "checked_traces": traces.len(), "checked_steps": checked_steps
    })))
}

fn main() -> Fallible<()> {
    let args: Vec<_> = std::env::args().collect();
    let [_, evaluator, digest] = args.as_slice() else {
        return Err("usage: violet-scoped-verification EVALUATOR EVALUATOR_SHA256".into());
    };
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|value| matches!(value, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("invalid evaluator digest".into());
    }
    let source = BufReader::new(File::open(Path::new(evaluator))?);
    let rows: Vec<Row> = source
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
        .collect::<Fallible<_>>()?;
    if rows.is_empty()
        || rows
            .iter()
            .any(|row| row.family.0 == "rotor" && row.family.1 == 9)
    {
        return Err("release does not satisfy the frozen unobserved-capacity case".into());
    }
    let reservoir_scope = json!({
        "mechanism": "reservoir", "capacities": CAPACITIES, "shifted": [false, true],
        "actions": RESERVOIR_ACTIONS, "horizon": 1,
    });
    let report = json!({
        "schema": 1,
        "evaluator_sha256": digest,
        "claims": [
            claim("reservoir_state_closure", reservoir_scope.clone(), prove_closure()?),
            claim("reservoir_unit_motion", reservoir_scope, find_counterexample(&rows)?),
            claim("long_rotor_replay",
                  json!({"mechanism": "rotor", "partition": "long_horizon", "sample_groups": TEST_GROUPS}),
                  test_rotor_observations(&rows)?),
            claim("unreleased_rotor_capacity", json!({"mechanism": "rotor", "capacity": 9}),
                  Evidence::NoObservations),
        ]
    });
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &report)?;
    writeln!(stdout)?;
    Ok(())
}
