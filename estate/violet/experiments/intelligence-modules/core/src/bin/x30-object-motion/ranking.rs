use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use super::{BoxPpm, Result, check, is_digest, overlap, valid_box};

#[derive(Deserialize)]
struct Manifest {
    schema: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    image_sha256: String,
    width: u16,
    height: u16,
    prompts: Vec<Prompt>,
    boxes_ppm: Vec<BoxPpm>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prompt {
    id: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FramePanel {
    schema: String,
    cases: Vec<FrameQuery>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameQuery {
    id: String,
    image_sha256: String,
    width: u16,
    height: u16,
    prompts: [Prompt; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Detector {
    id: String,
    image_sha256: String,
    predictions: Vec<Proposal>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    id: String,
    detections: Vec<Detection>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Detection {
    box_ppm: BoxPpm,
    score_ppm: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ranker {
    id: String,
    image_sha256: String,
    prompts: Vec<Score>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Score {
    id: String,
    crop_micros: Vec<i64>,
    blur_micros: Vec<i64>,
}

#[derive(Serialize)]
struct Choice {
    id: String,
    category_order: Option<usize>,
    dino_free: Option<BoxPpm>,
    dino_mapped: Option<usize>,
    clip_crop: Option<usize>,
    clip_blur: Option<usize>,
    clip_combined: Option<usize>,
    clip_category: Option<usize>,
}

fn weighted_overlap(a: BoxPpm, b: &Detection) -> (i128, i128) {
    let (shared, union) = overlap(Some(a), b.box_ppm);
    (
        i128::from(shared) * i128::from(b.score_ppm),
        i128::from(union),
    )
}

fn mapped(boxes: &[BoxPpm], detections: &[Detection]) -> Option<usize> {
    let mut best = (0, 1);
    let mut winner = (!boxes.is_empty() && !detections.is_empty()).then_some(0);
    for (index, bbox) in boxes.iter().enumerate() {
        for detection in detections {
            let score = weighted_overlap(*bbox, detection);
            if score.0 * best.1 > best.0 * score.1 {
                best = score;
                winner = Some(index);
            }
        }
    }
    winner
}

fn winner(scores: impl Iterator<Item = i64>) -> Option<usize> {
    scores
        .enumerate()
        .max_by_key(|(index, value)| (*value, Reverse(*index)))
        .map(|(index, _)| index)
}

fn combined(score: &Score) -> Option<usize> {
    winner(
        score
            .crop_micros
            .iter()
            .zip(&score.blur_micros)
            .map(|(crop, blur)| crop + blur),
    )
}

fn read_lines<T: for<'a> Deserialize<'a>>(raw: &[u8]) -> Result<Vec<T>> {
    Ok(std::str::from_utf8(raw)?
        .lines()
        .map(serde_json::from_str)
        .collect::<std::result::Result<_, _>>()?)
}

fn index<T>(rows: Vec<T>, id: impl Fn(&T) -> &str) -> Result<BTreeMap<String, T>> {
    let mut output = BTreeMap::new();
    for row in rows {
        let key = id(&row).to_owned();
        check(output.insert(key, row).is_none(), "duplicate row or prompt")?;
    }
    Ok(output)
}

fn checked_candidates(case: &Case, detector: Detector, ranker: Ranker) -> Result<Vec<Choice>> {
    check(
        is_digest(&case.image_sha256)
            && case.image_sha256 == detector.image_sha256
            && case.image_sha256 == ranker.image_sha256
            && (96..=1024).contains(&case.width)
            && (96..=1024).contains(&case.height),
        "unbound image identity or extent",
    )?;
    let detections = index(detector.predictions, |row| &row.id)?;
    let scores = index(ranker.prompts, |row| &row.id)?;
    check(
        case.prompts.len() == 3 && detections.len() == 3 && scores.len() == 3,
        "expected the same three prompts per image",
    )?;
    let mut category = None;
    let mut ids = BTreeSet::new();
    for prompt in &case.prompts {
        check(ids.insert(&prompt.id), "duplicate input prompt")?;
        let row = detections
            .get(&prompt.id)
            .ok_or("missing detector prompt")?;
        let score = scores.get(&prompt.id).ok_or("missing ranker prompt")?;
        check(
            row.detections.len() <= 5
                && row.detections.iter().all(|hypothesis| {
                    valid_box(hypothesis.box_ppm) && (0..=1_000_000).contains(&hypothesis.score_ppm)
                })
                && score.crop_micros.len() == case.boxes_ppm.len()
                && score.blur_micros.len() == case.boxes_ppm.len()
                && score
                    .crop_micros
                    .iter()
                    .chain(&score.blur_micros)
                    .all(|value| (-1_000_000..=1_000_000).contains(value)),
            "invalid candidate boxes or scores",
        )?;
        if prompt.text.split_ascii_whitespace().count() <= 2 {
            check(
                category.replace(prompt.id.as_str()).is_none(),
                "multiple category prompts",
            )?;
        }
    }
    let category = category.ok_or("missing category prompt")?;
    check(
        detections[category]
            .detections
            .iter()
            .map(|b| b.box_ppm)
            .eq(case.boxes_ppm.iter().copied()),
        "ranker boxes differ from the detector shortlist order",
    )?;
    let clip_category = combined(&scores[category]);
    Ok(case
        .prompts
        .iter()
        .filter(|prompt| prompt.id != category)
        .map(|prompt| {
            let free = &detections[&prompt.id].detections;
            let score = &scores[&prompt.id];
            Choice {
                id: prompt.id.clone(),
                category_order: (!case.boxes_ppm.is_empty()).then_some(0),
                dino_free: free.first().map(|b| b.box_ppm),
                dino_mapped: mapped(&case.boxes_ppm, free),
                clip_crop: winner(score.crop_micros.iter().copied()),
                clip_blur: winner(score.blur_micros.iter().copied()),
                clip_combined: combined(score),
                clip_category,
            }
        })
        .collect())
}

pub(super) fn choose(manifest: &[u8], detector: &[u8], ranker: &[u8]) -> Result<Value> {
    let manifest: Manifest = serde_json::from_slice(manifest)?;
    let mut detections = index(read_lines::<Detector>(detector)?, |row| &row.id)?;
    let mut scores = index(read_lines::<Ranker>(ranker)?, |row| &row.id)?;
    let count = manifest.cases.len();
    check(
        manifest.schema == "violet-referring-rank-input-v1"
            && (1..=24).contains(&count)
            && detections.len() == count
            && scores.len() == count,
        "ranker envelope mismatch",
    )?;
    let mut output = Vec::with_capacity(count);
    for case in manifest.cases {
        let detector = detections
            .remove(&case.id)
            .ok_or("unknown detector image")?;
        let ranker = scores.remove(&case.id).ok_or("unknown ranking image")?;
        let targets = checked_candidates(&case, detector, ranker)?;
        output.push(json!({"id":case.id,"image_sha256":case.image_sha256,"targets":targets}));
    }
    Ok(json!({"schema":"violet-referring-rank-choices-v1","cases":output}))
}

pub(super) fn choose_video_frames(manifest: &[u8], detector: &[u8]) -> Result<Value> {
    let manifest: FramePanel = serde_json::from_slice(manifest)?;
    let mut detections = index(read_lines::<Detector>(detector)?, |row| &row.id)?;
    let count = manifest.cases.len();
    let (valid_count, max_size, output_schema) = match manifest.schema.as_str() {
        "violet-davis-frame-queries-input-v1" => (
            (48..=72).contains(&count) && count.is_multiple_of(4), 1152,
            "violet-davis-frame-choices-v1",
        ),
        "violet-creator-frame-queries-input-v1" => (count == 8, 1280, "violet-creator-frame-choices-v1"),
        _ => return Err("unknown video detector input type".into()),
    };
    check(valid_count && detections.len() == count, "invalid video detector extent")?;
    let mut output = Vec::with_capacity(count);
    for frame in manifest.cases {
        let detector = detections.remove(&frame.id).ok_or("unexpected frame ID")?;
        check(
            is_digest(&frame.image_sha256)
                && frame.image_sha256 == detector.image_sha256
                && (96..=max_size).contains(&frame.width)
                && (96..=max_size).contains(&frame.height),
            "unbound video frame identity or dimensions",
        )?;
        check(
            frame.prompts.iter().map(|prompt| &prompt.id).collect::<BTreeSet<_>>().len() == 3
                && frame.prompts.iter().map(|prompt| &prompt.text).collect::<BTreeSet<_>>().len() == 3
                && detector.predictions.len() == 3,
            "expected three distinct ordered prompts",
        )?;
        for (prompt, proposal) in frame.prompts.iter().zip(&detector.predictions) {
            let boxes = &proposal.detections;
            check(
                prompt.id == proposal.id
                    && boxes.len() <= 5
                    && boxes.iter().map(|hypothesis| hypothesis.box_ppm).collect::<BTreeSet<_>>().len() == boxes.len()
                    && boxes.iter().all(|hypothesis| {
                        valid_box(hypothesis.box_ppm) && (0..=1_000_000).contains(&hypothesis.score_ppm)
                    })
                    && boxes.windows(2).all(|pair| pair[0].score_ppm >= pair[1].score_ppm),
                "invalid video detector proposal or score order",
            )?;
        }
        let category: Vec<_> = detector.predictions[0].detections.iter().map(|d| d.box_ppm).collect();
        let choices: Vec<_> = detector.predictions[1..]
            .iter()
            .map(|proposal| {
                json!({
                    "id": proposal.id,
                    "free": proposal.detections.first().map(|d| d.box_ppm),
                    "mapped": mapped(&category, &proposal.detections).map(|i| category[i]),
                })
            })
            .collect();
        output.push(json!({"id":frame.id,"image_sha256":frame.image_sha256,
                          "category_shortlist":category,"descriptions":choices}));
    }
    Ok(json!({"schema":output_schema,"cases":output}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_overlap_uses_detector_confidence_and_keeps_the_first_tie() {
        let a = [0, 0, 100, 100];
        let b = [100, 100, 200, 200];
        let equal = [
            Detection {
                box_ppm: a,
                score_ppm: 4,
            },
            Detection {
                box_ppm: b,
                score_ppm: 4,
            },
        ];
        assert_eq!(mapped(&[a, b], &equal), Some(0));
        assert_eq!(mapped(&[a, b], &equal[1..]), Some(1));
        assert_eq!(mapped(&[a, b], &[]), None);
        assert_eq!(mapped(&[], &equal), None);
    }

    #[test]
    fn both_views_are_combined_in_fixed_box_order() {
        let score = Score {
            id: "x".into(),
            crop_micros: vec![1, 3, 0],
            blur_micros: vec![4, 0, 5],
        };
        assert_eq!(winner(score.crop_micros.iter().copied()), Some(1));
        assert_eq!(winner(score.blur_micros.iter().copied()), Some(2));
        assert_eq!(combined(&score), Some(0));
    }
}
