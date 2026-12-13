use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};

use super::cohort::{Cohort, Suite};
use super::types::{candidate_path, publish, read};
use crate::sys_metrics::{sha256_bytes, sha256_file};

#[derive(Serialize)]
struct ReferenceProbe {
    reference: &'static str,
    source_sha256: String,
    records_checked: usize,
    exact_matches: usize,
}

pub fn public_probe(train: &Path, candidates: &Path, stage: &Path, out: &Path) -> Result<()> {
    candidate_path(train)?;
    candidate_path(candidates)?;
    let contents = fs::read_to_string(train)?;
    let mut strings = BTreeSet::new();
    let mut grids = BTreeSet::new();
    let mut train_lines = 0;
    for line in contents.lines() {
        let row: Value = serde_json::from_str(line)?;
        ensure!(row["split"] == "train", "expected train-only trajectory");
        index(&row, &mut strings, &mut grids);
        train_lines += 1;
    }
    ensure!(train_lines > 0, "empty training shard");

    let cohort: Cohort = read(candidates)?;
    cohort.validate(false)?;
    let mut references = Vec::new();
    for (suite, reference) in [
        (Suite::Diagnostics, "real_conversations"),
        (Suite::Dev, "stateful_multi_turn_dev"),
        (Suite::SansIo, "sansio_48"),
    ] {
        let episodes: Vec<_> = cohort
            .episodes
            .iter()
            .filter(|ep| ep.suite == suite)
            .collect();
        let mut turn_prompts = 0;
        let mut exact_matches = 0;
        for ep in &episodes {
            let donor = ep.wrong_episode.iter().flat_map(|donor| &donor.turns);
            for turn in ep.turns.iter().chain(donor) {
                turn_prompts += 1;
                exact_matches += usize::from(strings.contains(&normalize(&turn.user)));
            }
        }
        references.push(ReferenceProbe {
            reference,
            source_sha256: sha256_file(candidates)?,
            records_checked: if suite == Suite::Diagnostics {
                turn_prompts
            } else {
                episodes.len()
            },
            exact_matches,
        });
    }

    for reference in ["arc_agi_1", "arc_agi_2"] {
        let source = stage
            .join("arc/candidate")
            .join(reference)
            .join("evaluation_clean_challenges.json");
        candidate_path(&source)?;
        let data: Value = read(&source)?;
        let obj = data.as_object().context("expected ARC task map")?;
        let mut arc_grids = BTreeSet::new();
        index(&data, &mut BTreeSet::new(), &mut arc_grids);
        references.push(ReferenceProbe {
            reference,
            source_sha256: sha256_file(&source)?,
            records_checked: obj.len(),
            exact_matches: obj
                .keys()
                .filter(|id| strings.contains(&normalize(id)))
                .count()
                + grids.intersection(&arc_grids).count(),
        });
    }

    let hle = stage.join("hle/candidate/hle_text_only_candidate.jsonl");
    candidate_path(&hle)?;
    let bytes = fs::read(&hle)?;
    let mut records_checked = 0;
    let mut exact_matches = 0;
    for line in std::str::from_utf8(&bytes)?.lines() {
        let item: Value = serde_json::from_str(line)?;
        let text = item["question"].as_str().context("missing HLE question")?;
        records_checked += 1;
        exact_matches += usize::from(strings.contains(&normalize(text)));
    }
    references.push(ReferenceProbe {
        reference: "hle",
        source_sha256: sha256_bytes(&bytes),
        records_checked,
        exact_matches,
    });
    let total_hits: usize = references.iter().map(|r| r.exact_matches).sum();
    let hash = publish(
        out,
        &json!({
            "schema":"violet-x50-public-overlap-probe-v1",
            "scope":"exact normalized candidate text, ARC challenge IDs and nontrivial grids",
            "shard_sha256":sha256_bytes(contents.as_bytes()),
            "train_turns":train_lines,
            "references":references,
            "total_exact_matches":total_hits,
            "unscanned":["stateful_multi_turn_confirm","x17_held_families","custodian1024",
                "ARC grader-only grids","HLE canaries","subsequence overlap","other evaluation sources"]
        }),
    )?;
    println!("public_probe_sha256={hash} exact_matches={total_hits}");
    ensure!(total_hits == 0, "public overlap detected");
    Ok(())
}

fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn index(value: &Value, strings: &mut BTreeSet<String>, grids: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => {
            strings.insert(normalize(text));
        }
        Value::Array(items) => {
            if items.len() >= 2
                && items.iter().all(|row| {
                    row.as_array().is_some_and(|row| {
                        row.len() >= 2
                            && row.iter().all(|cell| cell.as_u64().is_some_and(|n| n < 10))
                    })
                })
            {
                grids.insert(value.to_string());
            }
            for item in items {
                index(item, strings, grids);
            }
        }
        Value::Object(items) => {
            for value in items.values() {
                index(value, strings, grids);
            }
        }
        _ => {}
    }
}
