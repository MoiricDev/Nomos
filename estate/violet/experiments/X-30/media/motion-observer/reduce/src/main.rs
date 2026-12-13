use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Logits = BTreeMap<char, f64>;
type Interval = [i64; 2];

#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Ordered,
    InteriorReversed,
    TextOnly,
    Reverse,
}

const VISUAL: [Mode; 2] = [Mode::Ordered, Mode::InteriorReversed];

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Task {
    Answer,
    Locate,
}

#[derive(Deserialize)]
struct Scope {
    id: String,
    clip: Option<String>,
    case_id: String,
    mode: Mode,
    task: Task,
    reference: Option<char>,
}

#[derive(Deserialize)]
struct Clip {
    id: String,
    source_id: String,
    quarter: usize,
    interval_ms: Interval,
}

#[derive(Deserialize)]
struct Plan {
    schema: String,
    candidate_sha256: String,
    clips: Vec<Value>,
    requests: Vec<Scope>,
}

#[derive(Deserialize)]
struct Prediction {
    id: String,
    logits: Logits,
    input_tokens: usize,
    input_ids_sha256: String,
    model_prompt_sha256: String,
    frame_rgb_sha256: Vec<String>,
    slot_seconds: Vec<i64>,
}

#[derive(Serialize, Deserialize)]
struct Choice {
    case_id: String,
    source_id: String,
    mode: Mode,
    answer: Option<char>,
    clip: Option<String>,
    interval_ms: Option<Interval>,
    evidence_margin: Option<f64>,
}

#[derive(Deserialize)]
struct Key {
    id: String,
    source_id: String,
    correct_choice: usize,
    intervals_ms: Vec<Interval>,
}

#[derive(Deserialize)]
struct Review {
    case_id: String,
    mode: Mode,
    answer: Option<char>,
    directly_visible: bool,
}

fn require(valid: bool, message: &str) -> Result<()> {
    if !valid {
        return Err(message.into());
    }
    Ok(())
}

fn read(path: &str, sha: &str, max_bytes: u64) -> Result<Vec<u8>> {
    let info = fs::symlink_metadata(path)?;
    require(
        info.is_file() && info.len() <= max_bytes,
        "unexpected artifact extent or type",
    )?;
    let bytes = fs::read(path)?;
    require(
        format!("{:x}", Sha256::digest(&bytes)) == sha,
        "artifact commitment mismatch",
    )?;
    Ok(bytes)
}

fn save(path: &str, result: &Value) -> Result<()> {
    let mut stream = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?);
    serde_json::to_writer_pretty(&mut stream, result)?;
    stream.write_all(b"\n")?;
    stream.flush()?;
    Ok(())
}

fn best(logits: &Logits) -> Option<char> {
    let (&letter, highest) = logits
        .iter()
        .max_by(|left, right| left.1.total_cmp(right.1))?;
    let unique = logits.values().filter(|value| *value == highest).count() == 1;
    (unique && matches!(letter, 'A'..='E')).then_some(letter)
}

fn same_input(ordered: &Prediction, permuted: &Prediction, order: &[usize]) -> bool {
    ordered.model_prompt_sha256 == permuted.model_prompt_sha256
        && ordered.input_ids_sha256 == permuted.input_ids_sha256
        && ordered.slot_seconds == (0..8).collect::<Vec<_>>()
        && ordered.slot_seconds == permuted.slot_seconds
        && ordered.frame_rgb_sha256.len() == 8
        && permuted.frame_rgb_sha256.len() == 8
        && order
            .iter()
            .map(|&i| &ordered.frame_rgb_sha256[i])
            .eq(permuted.frame_rgb_sha256.iter())
        && ordered.input_tokens == permuted.input_tokens
}

fn load_predictions(path: &str, seal: &str, plan: &Plan) -> Result<BTreeMap<String, Prediction>> {
    let bytes = read(path, seal, 1024 * 1024)?;
    let lines = std::str::from_utf8(&bytes)?.lines();
    let mut seen = BTreeMap::new();
    for line in lines {
        let prediction: Prediction = serde_json::from_str(line)?;
        require(
            seen.insert(prediction.id.clone(), prediction).is_none(),
            "duplicate predictions",
        )?;
    }
    require(
        seen.len() == plan.requests.len(),
        "prediction roster is incomplete",
    )?;
    let mut scopes = BTreeSet::new();
    for request in &plan.requests {
        let row = seen.get(&request.id).ok_or("missing committed request")?;
        let legal = match request.task {
            Task::Answer => "ABCDEF",
            Task::Locate => "AB",
        };
        require(
            row.logits.keys().copied().eq(legal.chars())
                && row.logits.values().all(|x| x.is_finite()),
            "invalid response logits",
        )?;
        require(
            scopes.insert((&request.case_id, request.mode, &request.clip, request.task)),
            "duplicate request scope",
        )?;
        if request.mode == Mode::TextOnly {
            require(
                request.clip.is_none()
                    && row.slot_seconds.is_empty()
                    && row.frame_rgb_sha256.is_empty(),
                "text-only row carried a video binding",
            )?;
        }
    }
    Ok(seen)
}

fn probe(plan: &Plan, rows: &BTreeMap<String, Prediction>) -> Result<Value> {
    require(
        plan.schema == "violet-ssv2-motion-observer-probe-v1" && plan.requests.len() == 5,
        "invalid probe roster",
    )?;
    let mut outcomes = Vec::new();
    let mut pairs = BTreeMap::<&str, Vec<(&Scope, &Prediction)>>::new();
    for scope in &plan.requests {
        let row = &rows[&scope.id];
        let choice = best(&row.logits);
        outcomes.push(json!({"mode": scope.mode, "clip": scope.clip, "answer":choice,
                             "reference":scope.reference, "logits":row.logits, "input_tokens":row.input_tokens}));
        if scope.mode != Mode::TextOnly {
            pairs.entry(&scope.case_id).or_default().push((scope, row));
        }
    }
    require(pairs.len() == 2, "expected two balanced probe pairs")?;
    let mut paired_correct = 0;
    for entries in pairs.values_mut() {
        entries.sort_by_key(|(scope, _)| scope.mode);
        let [(ordered, left), (reversed, right)] = entries.as_slice() else {
            return Err("invalid pair".into());
        };
        require(
            ordered.mode == Mode::Ordered
                && reversed.mode == Mode::Reverse
                && ordered.clip == reversed.clip
                && ordered.reference.is_some()
                && reversed.reference.is_some()
                && ordered.reference != reversed.reference
                && same_input(left, right, &[7, 6, 5, 4, 3, 2, 1, 0]),
            "probe inputs do not match",
        )?;
        if best(&left.logits) == ordered.reference && best(&right.logits) == reversed.reference {
            paired_correct += 1;
        }
    }
    Ok(
        json!({"schema": "violet-ssv2-motion-observer-probe-result-v1", "paired_correct": paired_correct,
              "pairs": pairs.len(), "rows": outcomes}),
    )
}

fn select(plan: &Plan, rows: &BTreeMap<String, Prediction>) -> Result<Value> {
    require(
        plan.schema == "violet-nextgqa-motion-plan-v1"
            && plan.requests.len() == 102
            && plan.clips.len() == 12,
        "invalid visual projection roster",
    )?;
    let clips = plan
        .clips
        .iter()
        .cloned()
        .map(serde_json::from_value::<Clip>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    let clips = clips
        .iter()
        .map(|clip| (clip.id.as_str(), clip))
        .collect::<BTreeMap<_, _>>();
    require(clips.len() == 12, "duplicate clip bindings")?;
    let mut cases = BTreeMap::new();
    for scope in &plan.requests {
        let key = (scope.mode, scope.clip.as_deref(), scope.task);
        cases
            .entry(&scope.case_id)
            .or_insert_with(BTreeMap::new)
            .insert(key, &rows[&scope.id]);
    }
    require(cases.len() == 6, "expected six case bindings")?;
    let mut chosen = Vec::new();
    for (case, group) in cases {
        let ordered = group
            .keys()
            .filter(|(mode, _, task)| *mode == Mode::Ordered && *task == Task::Answer);
        let candidates = ordered
            .map(|(_, id, _)| {
                clips
                    .get(id.ok_or("visual scope lacks clip")?)
                    .copied()
                    .ok_or("missing clip binding")
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        require(
            candidates.len() == 4
                && candidates
                    .iter()
                    .map(|x| x.quarter)
                    .collect::<BTreeSet<_>>()
                    == BTreeSet::from([0, 1, 2, 3])
                && candidates.iter().all(|x| {
                    x.source_id == candidates[0].source_id && x.interval_ms[0] < x.interval_ms[1]
                }),
            "case quarter bindings do not match",
        )?;
        let find = |mode, clip, task| {
            group
                .get(&(mode, clip, task))
                .copied()
                .ok_or("incomplete comparison binding")
        };
        for clip in &candidates {
            for task in [Task::Answer, Task::Locate] {
                let left = find(Mode::Ordered, Some(clip.id.as_str()), task)?;
                let right = find(Mode::InteriorReversed, Some(clip.id.as_str()), task)?;
                require(
                    same_input(left, right, &[0, 6, 5, 4, 3, 2, 1, 7]),
                    "matched video order does not preserve tokens, endpoints and frame multiset",
                )?;
            }
        }
        for mode in VISUAL {
            let mut ranked = Vec::new();
            for clip in &candidates {
                let prediction = find(mode, Some(clip.id.as_str()), Task::Locate)?;
                ranked.push((prediction.logits[&'A'] - prediction.logits[&'B'], *clip));
            }
            ranked.sort_by(|(a, x), (b, y)| b.total_cmp(a).then_with(|| x.quarter.cmp(&y.quarter)));
            let (margin, clip) = ranked[0];
            let answer = best(&find(mode, Some(clip.id.as_str()), Task::Answer)?.logits);
            chosen.push(Choice {
                case_id: case.clone(),
                source_id: clip.source_id.clone(),
                mode,
                answer,
                clip: Some(clip.id.clone()),
                interval_ms: Some(clip.interval_ms),
                evidence_margin: Some(margin),
            });
        }
        let answer = best(&find(Mode::TextOnly, None, Task::Answer)?.logits);
        chosen.push(Choice {
            case_id: case.clone(),
            source_id: candidates[0].source_id.clone(),
            mode: Mode::TextOnly,
            answer,
            clip: None,
            interval_ms: None,
            evidence_margin: None,
        });
    }
    Ok(json!({"schema": "violet-nextgqa-motion-selection-v1", "rows": chosen}))
}

fn hit(prediction: Interval, reference: Interval) -> [bool; 2] {
    let [a, b] = prediction;
    let [x, y] = reference;
    let intersection = (b.min(y) - a.max(x)).max(0);
    [
        intersection * 2 >= b - a,
        intersection * 2 >= b.max(y) - a.min(x),
    ]
}

fn grade(selection: &[u8], key: &[u8], review: Option<&[u8]>) -> Result<Value> {
    let packed: Value = serde_json::from_slice(selection)?;
    require(
        packed["schema"] == "violet-nextgqa-motion-selection-v1",
        "unexpected selection schema",
    )?;
    let choices: Vec<Choice> = serde_json::from_value(packed["rows"].clone())?;
    let keys: Vec<Key> = serde_json::from_slice(key)?;
    let marks: Vec<Review> = review
        .map(serde_json::from_slice)
        .transpose()?
        .unwrap_or_default();
    let keys = keys
        .iter()
        .map(|key| (key.id.as_str(), key))
        .collect::<BTreeMap<_, _>>();
    let marks = marks
        .iter()
        .map(|mark| ((mark.case_id.as_str(), mark.mode), mark))
        .collect::<BTreeMap<_, _>>();
    require(
        choices.len() == 18 && keys.len() == 6 && (review.is_none() || marks.len() == 12),
        "expected full six-case denominators",
    )?;
    let mut by_case = BTreeSet::new();
    let mut results = Vec::new();
    for choice in &choices {
        let key = keys.get(choice.case_id.as_str()).ok_or("missing key")?;
        require(
            by_case.insert((&choice.case_id, choice.mode))
                && choice.source_id == key.source_id
                && key.correct_choice < 5
                && !key.intervals_ms.is_empty()
                && key
                    .intervals_ms
                    .iter()
                    .all(|[a, b]| 0 <= *a && a < b && *b <= 58_000),
            "invalid or duplicate answer key binding",
        )?;
        let reference = char::from(b'A' + key.correct_choice as u8);
        let correct = choice.answer == Some(reference);
        let mut timing = [false; 3];
        if let Some(interval) = choice.interval_ms {
            require(
                0 <= interval[0] && interval[0] < interval[1] && interval[1] <= 58_000,
                "invalid half-open prediction interval",
            )?;
            for &gold in &key.intervals_ms {
                let [iop, iou] = hit(interval, gold);
                timing[0] |= iop;
                timing[1] |= iou;
                timing[2] |= iop && iou;
            }
        }
        let sufficiency = match (review, choice.mode) {
            (Some(_), mode) if VISUAL.contains(&mode) => {
                let mark = marks
                    .get(&(choice.case_id.as_str(), mode))
                    .ok_or("missing blind review")?;
                Some(mark.directly_visible && mark.answer == Some(reference))
            }
            _ => None,
        };
        results.push(json!({"case_id":choice.case_id,"source_id":choice.source_id,"mode":choice.mode,
                            "correct":correct,"iop":timing[0],"iou":timing[1],"same_span":timing[2],
                            "native_grounded":correct && timing[0],
                            "geometry_and_correct":correct && timing[2], "sufficient":sufficiency,
                            "strict_grounded":sufficiency.map(|visible| visible && correct && timing[2])}));
    }
    Ok(
        json!({"schema":"violet-nextgqa-motion-score-v1","enrolled":keys.len(),"review_present":review.is_some(),"rows":results}),
    )
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [method, plan, plan_sha, trace, trace_sha, output] if method == "probe" || method == "select" => {
            let plan: Plan = serde_json::from_slice(&read(plan, plan_sha, 128 * 1024)?)?;
            let rows = load_predictions(trace, trace_sha, &plan)?;
            let mut outcome = if method == "probe" { probe(&plan,&rows)? } else { select(&plan,&rows)? };
            outcome["plan_sha256"] = json!(plan_sha);
            outcome["projection_sha256"] = json!(plan.candidate_sha256);
            outcome["predictions_sha256"] = json!(trace_sha);
            (output,outcome)
        }
        [method, select, select_sha, key, key_sha, output, extras @ ..] if method == "grade" => {
            let selection = read(select, select_sha, 128 * 1024)?;
            let keys = read(key, key_sha, 128 * 1024)?;
            let review = match extras {
                [] => None,
                [path, sha] => Some(read(path, sha, 128 * 1024)?),
                _ => return Err("review requires a path and digest".into()),
            };
            let mut outcome = grade(&selection, &keys, review.as_deref())?;
            outcome["selection_sha256"] = json!(select_sha);
            outcome["key_sha256"] = json!(key_sha);
            outcome["review_sha256"] = json!(extras.get(1));
            (output, outcome)
        }
        _ => return Err("use probe|select PLAN SHA TRACE SHA OUTPUT or grade SELECTION SHA KEY SHA OUTPUT [REVIEW SHA]".into()),
    };
    require(!Path::new(result.0).exists(), "use a fresh result path")?;
    save(result.0, &result.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporal_thresholds_cover_different_errors() {
        assert_eq!(hit([0, 100], [50, 100]), [true, true]);
        assert_eq!(hit([0, 100], [51, 100]), [false, false]);
        assert_eq!(hit([50, 60], [0, 100]), [true, false]);
        assert_eq!(hit([0, 100], [100, 150]), [false, false]);
    }

    #[test]
    fn abstention_and_top_tie_keep_the_case_unanswered() {
        assert_eq!(
            best(&BTreeMap::from([('A', 4.), ('B', 7.), ('F', 8.)])),
            None
        );
        assert_eq!(
            best(&BTreeMap::from([('A', 7.), ('B', 7.), ('F', 1.)])),
            None
        );
        assert_eq!(
            best(&BTreeMap::from([('A', 5.), ('B', 7.), ('F', 1.)])),
            Some('B')
        );
    }
}
