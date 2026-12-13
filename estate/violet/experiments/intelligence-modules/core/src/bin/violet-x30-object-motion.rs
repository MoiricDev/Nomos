//! Reduce frozen camera-frame tracks to source-bound proposals and replay independent reviews.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use violet_modules::world::{Claim, Decision, Event, EventData, Query, Scope, Span, World};

#[path = "x30-object-motion/ranking.rs"]
mod ranking;
#[path = "x30-object-motion/readout.rs"]
mod readout;
use readout::{Choice, Direction, vertical_decision};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type BoxPpm = [i64; 4];
type Track = [Option<BoxPpm>; 4];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Forward,
    Reverse,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
enum Arm {
    Static,
    Anchor,
    Sequential,
    Learned,
    DetectorStatic,
    DetectorFrame,
    DetectorAssociated,
    DetectorTrack,
    ReferenceTrack,
}

const ARMS: [Arm; 3] = [Arm::Static, Arm::Anchor, Arm::Sequential];
const LEARNED_ARMS: [Arm; 4] = [Arm::Static, Arm::Anchor, Arm::Sequential, Arm::Learned];
const NAMED_ARMS: [Arm; 5] = [
    Arm::DetectorStatic,
    Arm::DetectorFrame,
    Arm::DetectorAssociated,
    Arm::DetectorTrack,
    Arm::ReferenceTrack,
];

fn arm_set(arms: impl Iterator<Item = Arm>) -> &'static [Arm] {
    match arms.max() {
        Some(arm) if arm >= Arm::DetectorStatic => &NAMED_ARMS,
        Some(Arm::Learned) => &LEARNED_ARMS,
        _ => &ARMS,
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Binding {
    id: String,
    mode: Mode,
    source_id: String,
    source_sha256: String,
    rgb_sha256: String,
    source_frames: [u64; 4],
    source_times_us: [u64; 4],
    frame_sha256: [String; 4],
}

#[derive(Deserialize)]
struct Projection {
    schema: String,
    key_sha256: String,
    rows: Vec<Binding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trace {
    id: String,
    rgb_sha256: String,
    arms: BTreeMap<Arm, Track>,
}

#[derive(Deserialize, Serialize)]
struct Proposal {
    binding: Binding,
    arm: Arm,
    track: Track,
    choice: Option<Choice>,
    cited_slots: Vec<usize>,
}

#[derive(Deserialize)]
struct Key {
    id: String,
    source_id: String,
    source_sha256: String,
    frames: [u64; 4],
    timestamps_us: [u64; 4],
    boxes_ppm: [BoxPpm; 4],
    direction: Direction,
    interval: Option<usize>,
}

#[derive(Debug, Serialize)]
struct Outcome {
    id: String,
    source: String,
    mode: Mode,
    arm: Arm,
    answered: bool,
    expected: Choice,
    submitted: Option<Choice>,
    direction_correct: bool,
    interval_correct: bool,
    checkpoint_iou: [f64; 4],
    grounded: bool,
    known_after_review: bool,
}

fn check(valid: bool, detail: &str) -> Result<()> {
    if !valid {
        return Err(detail.into());
    }
    Ok(())
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn read_pinned(path: &str, expected: &str) -> Result<Vec<u8>> {
    let info = fs::symlink_metadata(path)?;
    check(
        info.is_file() && info.len() <= 2 * 1024 * 1024,
        "unexpected artifact extent",
    )?;
    check(is_digest(expected), "invalid commitment")?;
    let contents = fs::read(path)?;
    check(contents.len() as u64 == info.len(), "artifact size changed")?;
    let mut hash = Command::new("/usr/bin/sha256sum")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    hash.stdin
        .take()
        .ok_or("missing digest input")?
        .write_all(&contents)?;
    let verified = hash.wait_with_output()?;
    let line = std::str::from_utf8(&verified.stdout)?;
    check(
        verified.status.success() && line.starts_with(&format!("{expected} ")),
        "artifact digest mismatch",
    )?;
    Ok(contents)
}

fn valid_box([x0, y0, x1, y1]: BoxPpm) -> bool {
    0 <= x0 && x0 < x1 && x1 <= 1_000_000 && 0 <= y0 && y0 < y1 && y1 <= 1_000_000
}

fn cited_slots(choice: Option<Choice>) -> Vec<usize> {
    match choice {
        Some(Choice {
            interval: Some(at), ..
        }) => vec![at, at + 1],
        Some(_) => vec![0, 1, 2, 3],
        None => Vec::new(),
    }
}

fn project_proposals(fixture: &[u8], forward: &[u8], reverse: &[u8]) -> Result<Value> {
    let projection: Projection = serde_json::from_slice(fixture)?;
    check(
        projection.schema == "violet-object-motion-binding-v1"
            && is_digest(&projection.key_sha256)
            && matches!(projection.rows.len(), 24 | 30 | 36),
        "invalid projection binding",
    )?;
    let mut traces = BTreeMap::new();
    for (mode, trace) in [(Mode::Forward, forward), (Mode::Reverse, reverse)] {
        for line in std::str::from_utf8(trace)?.lines() {
            let row: Trace = serde_json::from_str(line)?;
            check(
                traces.insert((row.id.clone(), mode), row).is_none(),
                "duplicate trace row",
            )?;
        }
    }
    let mut seen = BTreeSet::new();
    let mut proposals = Vec::new();
    let expected_arms = arm_set(traces.values().flat_map(|trace| trace.arms.keys().copied()));
    for binding in &projection.rows {
        let row = traces
            .get(&(binding.id.clone(), binding.mode))
            .ok_or("missing frozen track")?;
        check(
            seen.insert((&binding.id, binding.mode))
                && row.rgb_sha256 == binding.rgb_sha256
                && is_digest(&binding.source_sha256)
                && is_digest(&binding.rgb_sha256)
                && binding.frame_sha256.iter().all(|d| is_digest(d))
                && row.arms.keys().eq(expected_arms),
            "incorrect projection or arm binding",
        )?;
        for (&arm, &track) in &row.arms {
            check(
                track.iter().flatten().copied().all(valid_box),
                "invalid predicted box",
            )?;
            let choice = vertical_decision(track);
            proposals.push(Proposal {
                binding: binding.clone(),
                arm,
                track,
                choice,
                cited_slots: cited_slots(choice),
            });
        }
    }
    check(
        seen.len() == traces.len(),
        "trace adds rows outside the bound projection",
    )?;
    Ok(
        json!({"schema":"violet-object-motion-proposals-v1","key_sha256":projection.key_sha256,
              "proposals":proposals}),
    )
}

fn overlap(a: Option<BoxPpm>, b: BoxPpm) -> (i64, i64) {
    let Some([ax0, ay0, ax1, ay1]) = a else {
        return (0, 1);
    };
    let [bx0, by0, bx1, by1] = b;
    let intersection = (ax1.min(bx1) - ax0.max(bx0)).max(0) * (ay1.min(by1) - ay0.max(by0)).max(0);
    (
        intersection,
        (ax1 - ax0) * (ay1 - ay0) + (bx1 - bx0) * (by1 - by0) - intersection,
    )
}

fn replay(proposal: &Proposal, accepted: bool) -> Result<bool> {
    let mut indexed = World::default();
    let mut scan = World::guarded_timestamp_scan();
    let mut events = Vec::new();
    for &slot in &proposal.cited_slots {
        check(slot < 4, "invalid cited slot")?;
        let start = (slot as u64) * 1000;
        events.push(Event {
            id: format!("frame-{slot}"),
            observed_ms: start + 1,
            data: EventData::Observe {
                span: Span {
                    source: format!("{}-{:?}", proposal.binding.source_id, proposal.binding.mode),
                    start_ms: start,
                    end_ms: start + 1,
                    object_sha256: proposal.binding.frame_sha256[slot].clone(),
                },
                modality: "rgb24".into(),
                text: None,
            },
        });
    }
    let request = Query {
        entity: proposal.binding.id.clone(),
        predicate: "vertical_motion".into(),
        scope: Scope::Observed,
        at_ms: 3001,
        max_bytes: 2048,
    };
    let append = |world: &mut World, event: &Event| world.apply(event.clone()).map(|_| ());
    for event in &events {
        append(&mut indexed, event)?;
        append(&mut scan, event)?;
    }
    if let Some(choice) = proposal.choice {
        let references = events
            .iter()
            .map(|event| event.id.clone())
            .collect::<Vec<_>>();
        let serialized = serde_json::to_string(&choice)?;
        let hypothesis = Event {
            id: "proposal".into(),
            observed_ms: 3001,
            data: EventData::Propose {
                claim: Claim {
                    entity: request.entity.clone(),
                    predicate: request.predicate.clone(),
                    scope: request.scope,
                    value: Some(serialized.clone()),
                    effective_ms: 3001,
                },
                evidence: references.clone(),
            },
        };
        append(&mut indexed, &hypothesis)?;
        append(&mut scan, &hypothesis)?;
        for world in [&indexed, &scan] {
            check(
                world.view(&request)?.status == Decision::Unknown,
                "unreviewed proposal escaped into world read",
            )?;
        }
        let review = Event {
            id: "benchmark-review".into(),
            observed_ms: 3001,
            data: EventData::Review {
                proposal: "proposal".into(),
                verifier: "perception-test-annotation-evaluation".into(),
                accepted,
                evidence: references.clone(),
                supersedes: None,
            },
        };
        append(&mut indexed, &review)?;
        append(&mut scan, &review)?;
        let a = indexed.view(&request)?;
        let b = scan.view(&request)?;
        check(a == b, "state index and guarded scan differ")?;
        if accepted {
            check(
                a.status == Decision::Known
                    && a.value == Some(serialized)
                    && a.support.len() == 1
                    && a.support[0].observations == references
                    && a.support[0].review == "benchmark-review",
                "accepted claim lost its exact source references",
            )?;
            check(
                indexed
                    .view(&Query {
                        at_ms: 3000,
                        ..request
                    })?
                    .status
                    == Decision::Unknown,
                "claim leaked before its effective time",
            )?;
        } else {
            check(
                a.status == Decision::Unknown && a.support.is_empty(),
                "review rejected a claim that escaped into world state",
            )?;
        }
        Ok(a.status == Decision::Known)
    } else {
        check(
            !accepted && indexed.view(&request)?.status == Decision::Unknown,
            "abstention must stay unknown",
        )?;
        Ok(false)
    }
}

fn grade(proposals: &[u8], key: &[u8], key_sha: &str) -> Result<Value> {
    let package: Value = serde_json::from_slice(proposals)?;
    check(
        package["schema"] == "violet-object-motion-proposals-v1"
            && package["key_sha256"] == key_sha,
        "grade key is not the frozen cohort",
    )?;
    let proposals: Vec<Proposal> = serde_json::from_value(package["proposals"].clone())?;
    let keys: Vec<Key> = serde_json::from_slice(key)?;
    let by_case: BTreeMap<_, _> = keys.iter().map(|row| (row.id.as_str(), row)).collect();
    let expected_arms = arm_set(proposals.iter().map(|proposal| proposal.arm));
    check(
        matches!(keys.len(), 12 | 15 | 18)
            && by_case.len() == keys.len()
            && proposals.len() == 2 * expected_arms.len() * keys.len(),
        "incomplete grade roster",
    )?;
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for proposal in &proposals {
        let row = &proposal.binding;
        let gold = by_case.get(row.id.as_str()).ok_or("no sealed reference")?;
        check(
            seen.insert((&row.id, row.mode, proposal.arm))
                && expected_arms.contains(&proposal.arm)
                && gold.source_id == row.source_id
                && gold.source_sha256 == row.source_sha256
                && gold.boxes_ppm.into_iter().all(valid_box)
                && vertical_decision(gold.boxes_ppm.map(Some))
                    == Some(Choice {
                        direction: gold.direction,
                        interval: gold.interval,
                    }),
            "incorrect case and reference binding",
        )?;
        let mut frames = gold.frames;
        let mut times = gold.timestamps_us;
        let mut boxes = gold.boxes_ppm;
        if row.mode == Mode::Reverse {
            frames.reverse();
            times.reverse();
            boxes.reverse();
        }
        check(
            row.source_frames == frames
                && row.source_times_us == times
                && proposal.choice == vertical_decision(proposal.track)
                && proposal.cited_slots == cited_slots(proposal.choice),
            "proposal, physical frames and source clock do not agree",
        )?;
        let expected = vertical_decision(boxes.map(Some)).ok_or("unclear benchmark direction")?;
        let scores: [(i64, i64); 4] = std::array::from_fn(|i| overlap(proposal.track[i], boxes[i]));
        let direction_correct = proposal
            .choice
            .is_some_and(|c| c.direction == expected.direction);
        let interval_correct = proposal
            .choice
            .is_some_and(|c| c.interval == expected.interval);
        let grounded = proposal.choice == Some(expected)
            && proposal
                .cited_slots
                .iter()
                .all(|&i| scores[i].0 * 2 >= scores[i].1);
        let known_after_review = replay(proposal, grounded)?;
        check(
            known_after_review == grounded,
            "annotation review changed predicted admission",
        )?;
        result.push(Outcome {
            id: row.id.clone(),
            source: row.source_id.clone(),
            mode: row.mode,
            arm: proposal.arm,
            answered: proposal.choice.is_some(),
            expected,
            submitted: proposal.choice,
            direction_correct,
            interval_correct,
            checkpoint_iou: scores.map(|(hit, area)| hit as f64 / area as f64),
            grounded,
            known_after_review,
        });
    }
    Ok(json!({"schema":"violet-object-motion-score-v1","sources":keys.len(),"outcomes":result}))
}

fn save(path: &str, data: &Value) -> Result<()> {
    let mut output = BufWriter::new(
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(Path::new(path))?,
    );
    serde_json::to_writer_pretty(&mut output, data)?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [action, binding, digest, forward, forward_sha, reverse, reverse_sha, out] if action == "propose" => {
            let mut evidence = project_proposals(&read_pinned(binding,digest)?,
                  &read_pinned(forward,forward_sha)?, &read_pinned(reverse,reverse_sha)?)?;
            evidence["binding_sha256"] = json!(digest);
            evidence["traces_sha256"] = json!({"forward":forward_sha,"reverse":reverse_sha});
            save(out,&evidence)
        }
        [action, proposals, proposal_sha, key, key_sha, out] if action == "grade" => {
            let mut score = grade(&read_pinned(proposals,proposal_sha)?,&read_pinned(key,key_sha)?,key_sha)?;
            score["proposals_sha256"] = json!(proposal_sha);
            score["key_sha256"] = json!(key_sha);
            save(out,&score)
        }
        [action, inputs, input_sha, out] if action == "readout" => {
            save(out, &readout::compare(&read_pinned(inputs, input_sha)?)?)
        }
        [action, input, input_sha, detector, detector_sha, ranks, rank_sha, out] if action == "rank" => {
            let choices = ranking::choose(&read_pinned(input, input_sha)?,
                &read_pinned(detector, detector_sha)?, &read_pinned(ranks, rank_sha)?)?;
            save(out, &choices)
        }
        [action, input, input_sha, detector, detector_sha, out] if matches!(action.as_str(), "video-map" | "davis-map") => {
            let mut choices = ranking::choose_video_frames(&read_pinned(input, input_sha)?, &read_pinned(detector, detector_sha)?)?;
            choices["manifest_sha256"] = json!(input_sha);
            choices["predictions_sha256"] = json!(detector_sha);
            save(out, &choices)
        }
        _ => Err("use propose BINDING SHA FORWARD SHA REVERSE SHA OUT, grade PROPOSALS SHA KEY SHA OUT, readout INPUTS SHA OUT, rank INPUT SHA DETECTOR SHA RANKING SHA OUT, or davis-map INPUT SHA DETECTOR SHA OUT".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_direction_reverses_the_interval_and_missing_remains_unknown() {
        let mut track = [
            [0, 100_000, 50_000, 200_000],
            [0, 200_000, 50_000, 300_000],
            [0, 200_000, 50_000, 300_000],
            [0, 220_000, 50_000, 320_000],
        ]
        .map(Some);
        assert_eq!(
            vertical_decision(track),
            Some(Choice {
                direction: Direction::Down,
                interval: Some(0)
            })
        );
        track.reverse();
        assert_eq!(
            vertical_decision(track),
            Some(Choice {
                direction: Direction::Up,
                interval: Some(2)
            })
        );
        track[0] = None;
        assert_eq!(vertical_decision(track), None);
    }

    #[test]
    fn partial_box_overlap_requires_consistent_object_identity() {
        assert_eq!(overlap(Some([0, 0, 30, 10]), [10, 0, 40, 10]), (200, 400));
        assert_eq!(overlap(None, [10, 0, 40, 10]), (0, 1));
    }
}
