use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::os::unix::fs::OpenOptionsExt;

use serde::Serialize;
use serde_json::json;

use crate::case::StudyResult;
use crate::model::{Arm, Model, TrainingRow};

pub fn open_lines(path: &str) -> StudyResult<BufReader<File>> {
    File::open(path)
        .map(BufReader::new)
        .map_err(|error| error.to_string())
}

fn output(path: &str) -> StudyResult<BufWriter<File>> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o400)
        .open(path)
        .map(BufWriter::new)
        .map_err(|error| error.to_string())
}

pub fn write_json(path: &str, value: &impl Serialize) -> StudyResult<()> {
    let mut file = output(path)?;
    serde_json::to_writer(&mut file, value).map_err(|error| error.to_string())?;
    writeln!(file)
        .and_then(|()| file.flush())
        .map_err(|error| error.to_string())
}

fn labels(path: &str) -> StudyResult<Vec<TrainingRow>> {
    open_lines(path)?
        .lines()
        .map(|line| {
            serde_json::from_str(&line.map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())
        })
        .collect()
}

pub fn fit(train: &str, model: &str, arm: &str, seed: &str, ridge: &str) -> StudyResult<()> {
    let seed = seed
        .parse()
        .map_err(|error: std::num::ParseIntError| error.to_string())?;
    let ridge = ridge
        .parse()
        .map_err(|error: std::num::ParseFloatError| error.to_string())?;
    let trained = Model::fit(Arm::parse(arm)?, seed, ridge, &labels(train)?)?;
    write_json(model, &trained)
}

struct Entry {
    width: usize,
    labels: String,
    id: String,
    source: usize,
    tie: [u8; 32],
    features: BTreeSet<String>,
}

fn load(path: &str, source: usize) -> StudyResult<Vec<Entry>> {
    open_lines(path)?
        .lines()
        .map(|line| {
            let line = line.map_err(|error| error.to_string())?;
            let row: TrainingRow =
                serde_json::from_str(&line).map_err(|error| error.to_string())?;
            let slots = row.request.case.slots()?;
            let mut features = BTreeSet::new();
            let mut combination = slots.iter().map(|slot| slot.kind).collect::<Vec<_>>();
            combination.sort_unstable();
            features.insert(format!("kinds|{}", combination.join("|")));
            for slot in &slots {
                let [a, b] = slot.canonical_choices();
                let depth = slot.path.len().min(5);
                features.insert(format!("depth|{}|{depth}", slot.kind));
                features.insert(format!("parent|{}|{}", slot.kind, slot.parent));
                features.insert(format!("alternatives|{}|{a}|{b}", slot.kind));
                features.insert(format!("interaction|{}|{}|{depth}", slot.kind, slot.parent));
            }
            let id = row.request.id;
            let tie = crate::hash(&[b"violet/composite/v1/diverse\0", id.as_bytes()]);
            Ok(Entry {
                width: slots.len(),
                labels: line,
                id,
                source,
                tie,
                features,
            })
        })
        .collect()
}

pub fn diversify(original: &str, other: &str, out: &str, receipt: &str) -> StudyResult<()> {
    let mut population = load(original, 0)?;
    let baseline = population.len();
    let mut quotas = BTreeMap::new();
    let mut original_features = BTreeMap::new();
    for entry in &population {
        *quotas.entry(entry.width).or_insert(0) += 1;
        for feature in &entry.features {
            *original_features.entry(feature.clone()).or_insert(0) += 1;
        }
    }
    let extra = load(other, 1)?;
    if baseline != 512 || extra.len() != 512 {
        return Err("comparison requires the complete two 512-root training releases".into());
    }
    population.extend(extra);
    let ids: BTreeSet<_> = population.iter().map(|entry| &entry.id).collect();
    if ids.len() != population.len() {
        return Err("candidate training population has duplicate case IDs".into());
    }
    let mut selected_features = BTreeMap::new();
    let mut from = [0; 2];
    let mut selected = Vec::with_capacity(baseline);
    for _ in 0..baseline {
        let choice = population
            .iter()
            .enumerate()
            .filter(|(_, entry)| quotas[&entry.width] > 0)
            .max_by_key(|(_, entry)| {
                // Diminishing returns prefer previously unseen public features
                // and avoid rewarding exact duplicated slot contexts.
                let gain = entry
                    .features
                    .iter()
                    .map(|feature| {
                        1024 / (1 + selected_features.get(feature).copied().unwrap_or(0))
                    })
                    .sum::<usize>();
                (gain, std::cmp::Reverse(entry.tie))
            })
            .map(|(index, _)| index)
            .ok_or("insufficient candidates for the original width quotas")?;
        let entry = population.swap_remove(choice);
        *quotas.get_mut(&entry.width).unwrap() -= 1;
        from[entry.source] += 1;
        for feature in &entry.features {
            *selected_features.entry(feature.clone()).or_insert(0) += 1;
        }
        selected.push(entry);
    }
    let mut file = output(out)?;
    for row in &selected {
        writeln!(file, "{}", row.labels).map_err(|error| error.to_string())?;
    }
    file.flush().map_err(|error| error.to_string())?;
    write_json(
        receipt,
        &json!({
            "total": baseline,
            "original_rows_in_diverse": from[0],
            "historical_rows_in_diverse": from[1],
            "original_public_feature_types": original_features.len(),
            "diverse_public_feature_types": selected_features.len(),
            "slot_width_counts": {
                "3": selected.iter().filter(|row| row.width == 3).count(),
                "4": selected.iter().filter(|row| row.width == 4).count(),
            },
        }),
    )
}
