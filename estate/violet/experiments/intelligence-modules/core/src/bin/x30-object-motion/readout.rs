use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

use super::{Result, Track, check};

const MAX_CENTER: i64 = 2_000_000;
const QUIET: i64 = 50_000;
const STRONG: i64 = 150_000;
const RADIUS_LIMIT: i64 = QUIET / 2;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub(super) enum Direction {
    Up,
    Down,
    NoEvent,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Choice {
    pub(super) direction: Direction,
    pub(super) interval: Option<usize>,
}

const NO_EVENT: Choice = Choice {
    direction: Direction::NoEvent,
    interval: None,
};

fn directional(interval: usize, difference: i64) -> Choice {
    Choice {
        direction: if difference > 0 {
            Direction::Down
        } else {
            Direction::Up
        },
        interval: Some(interval),
    }
}

fn differences(sent: [i64; 4]) -> [i64; 3] {
    [sent[1] - sent[0], sent[2] - sent[1], sent[3] - sent[2]]
}

fn strict(deltas: [i64; 3]) -> Option<Choice> {
    let mut outside_quiet = deltas
        .into_iter()
        .enumerate()
        .filter(|(_, dy)| dy.abs() > QUIET);
    let Some((at, value)) = outside_quiet.next() else {
        return Some(NO_EVENT);
    };
    (value.abs() >= STRONG && outside_quiet.next().is_none()).then(|| directional(at, value))
}

fn dominant(deltas: [i64; 3]) -> Option<Choice> {
    let mut ranked = [0, 1, 2];
    ranked.sort_unstable_by_key(|&slot| std::cmp::Reverse(deltas[slot].abs()));
    let strongest = deltas[ranked[0]];
    let second = deltas[ranked[1]].abs();
    if strongest.abs() <= QUIET {
        Some(NO_EVENT)
    } else if strongest.abs() >= STRONG && strongest.abs() - second >= STRONG - QUIET {
        Some(directional(ranked[0], strongest))
    } else {
        None
    }
}

fn complete(centers: [Option<i64>; 4]) -> Option<[i64; 4]> {
    let [Some(a), Some(b), Some(c), Some(d)] = centers else {
        return None;
    };
    Some([a, b, c, d])
}

pub(super) fn vertical_decision(track: Track) -> Option<Choice> {
    let centers = complete(track.map(|bbox| bbox.map(|[_, y0, _, y1]| y0 + y1)))?;
    strict(differences(centers))
}

// The reachable integer positions at each checkpoint form an interval.
// Translating it by all allowed steps and intersecting the next center's
// uncertainty interval therefore loses no feasible trajectories.
fn feasible(centers: [i64; 4], choice: Choice, radius: i64) -> bool {
    let [first, rest @ ..] = centers;
    let mut lower = 0.max(first - radius);
    let mut upper = MAX_CENTER.min(first + radius);
    for (index, center) in rest.into_iter().enumerate() {
        let (min_delta, max_delta) = match (choice.interval == Some(index), choice.direction) {
            (true, Direction::Down) => (STRONG, MAX_CENTER),
            (true, Direction::Up) => (-MAX_CENTER, -STRONG),
            _ => (-QUIET, QUIET),
        };
        lower = (lower + min_delta).max((center - radius).max(0));
        upper = (upper + max_delta).min((center + radius).min(MAX_CENTER));
        if lower > upper {
            return false;
        }
    }
    true
}

fn minimum_radius(centers: [i64; 4], choice: Choice) -> Option<i64> {
    if !feasible(centers, choice, RADIUS_LIMIT) {
        return None;
    }
    let (mut lower, mut upper) = (0, RADIUS_LIMIT);
    while lower < upper {
        let middle = (lower + upper) / 2;
        if feasible(centers, choice, middle) {
            upper = middle;
        } else {
            lower = middle + 1;
        }
    }
    Some(lower)
}

fn nearest(centers: [i64; 4]) -> (Option<Choice>, Option<i64>) {
    let alternatives = [0, 1, 2]
        .into_iter()
        .flat_map(|at| [directional(at, -1), directional(at, 1)]);
    let mut winner = None;
    let mut distance = RADIUS_LIMIT + 1;
    for choice in std::iter::once(NO_EVENT).chain(alternatives) {
        if let Some(radius) = minimum_radius(centers, choice) {
            if radius < distance {
                winner = Some(choice);
                distance = radius;
            } else if radius == distance {
                winner = None;
            }
        }
    }
    (winner, (distance <= RADIUS_LIMIT).then_some(distance))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    schema: String,
    rows: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    centers_y2: [Option<i64>; 4],
}

#[derive(Serialize)]
struct Estimate {
    id: String,
    strict: Option<Choice>,
    dominant: Option<Choice>,
    nearest: Option<Choice>,
    nearest_radius_y2: Option<i64>,
}

pub(super) fn compare(input: &[u8]) -> Result<Value> {
    let Input { schema, rows } = serde_json::from_slice(input)?;
    check(
        schema == "violet-motion-readout-input-v1" && (1..=256).contains(&rows.len()),
        "invalid motion readout envelope",
    )?;
    let mut ids = BTreeSet::new();
    let mut estimates = Vec::with_capacity(rows.len());
    for row in rows {
        check(
            row.id.len() == 24
                && row
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && ids.insert(row.id.clone())
                && row
                    .centers_y2
                    .into_iter()
                    .flatten()
                    .all(|n| (0..=MAX_CENTER).contains(&n)),
            "invalid or duplicate motion readout row",
        )?;
        let (strict, dominant, nearest, nearest_radius_y2) = match complete(row.centers_y2) {
            Some(centers) => {
                let deltas = differences(centers);
                let (answer, radius) = nearest(centers);
                (strict(deltas), dominant(deltas), answer, radius)
            }
            None => (None, None, None, None),
        };
        estimates.push(Estimate {
            id: row.id,
            strict,
            dominant,
            nearest,
            nearest_radius_y2,
        });
    }
    Ok(json!({"schema":"violet-motion-readout-output-v1", "rows":estimates}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_exact_repair_can_recover_a_weak_spike_without_changing_citations() {
        let mut centers = [500_000, 500_000, 640_001, 640_001];
        assert_eq!(strict(differences(centers)), None);
        assert_eq!(dominant(differences(centers)), None);
        assert_eq!(nearest(centers), (Some(directional(1, 1)), Some(5_000)));
        centers.reverse();
        assert_eq!(nearest(centers), (Some(directional(1, -1)), Some(5_000)));
    }

    #[test]
    fn equally_close_quiet_and_strong_trajectories_abstain() {
        assert_eq!(
            nearest([500_000, 600_000, 600_000, 600_000]),
            (None, Some(25_000))
        );
        assert_eq!(
            nearest([0, 100_000, 100_000, 100_000]),
            (Some(NO_EVENT), Some(25_000))
        );
        assert_eq!(
            nearest([500_000, 500_000, 2_000_000, 500_000]),
            (None, None)
        );
    }

    #[test]
    fn dominant_rule_accepts_a_unique_leader_with_nonquiet_second_place() {
        let centers = [0, 70_000, 240_000, 240_000];
        assert_eq!(strict(differences(centers)), None);
        assert_eq!(dominant(differences(centers)), Some(directional(1, 1)));
    }
}
