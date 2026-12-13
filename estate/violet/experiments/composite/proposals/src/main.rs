#![allow(dead_code)]

mod audit;
#[path = "../../../X-16/src/case.rs"]
mod case;
#[path = "../../../X-16/src/features.rs"]
mod features;
#[path = "../../../X-16/src/model.rs"]
mod model;
mod retrieval;
mod training;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, BufRead, BufWriter, Write};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use case::{Request, Slot, StudyResult, bit, bits, parse_bits};
use model::Model;
use retrieval::Index;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Grammar,
    Retrieval,
    Dcoder,
    Full,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Quota {
    source: Source,
    count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Selector {
    Public,
    Fixed,
    Unary,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    sources: Vec<Quota>,
    selector: Selector,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiffusionRequest {
    request: Request,
    slot_logits: Vec<[f64; 2]>,
}

#[derive(Serialize)]
struct Prediction<'a> {
    id: &'a str,
    prediction: Vec<String>,
}

struct Assignment {
    mask: usize,
    failures: u8,
    tie: [u8; 32],
    fixed_tie: [u8; 32],
}

fn hash(parts: &[&[u8]]) -> [u8; 32] {
    let mut sha = Sha256::new();
    for part in parts {
        sha.update(part);
    }
    sha.finalize().into()
}

fn grammar_penalty(slot: &Slot, alternative: usize) -> u32 {
    let value = slot.alternatives[alternative].as_str();
    match slot.kind {
        "value" if matches!(value, "x" | "y") => 0,
        "value" => 1 + value.parse::<i32>().unwrap().unsigned_abs().min(4),
        "arithmetic" => u32::from(value == "*"),
        "comparison" => u32::from(matches!(value, "<=" | ">=" | "!=")),
        _ => unreachable!(),
    }
}

fn additive_scores(table: &[[f64; 2]]) -> Vec<f64> {
    (0..1 << table.len())
        .map(|mask| {
            table
                .iter()
                .enumerate()
                .map(|(slot, logits)| logits[bit(mask, table.len(), slot)])
                .sum()
        })
        .collect()
}

fn propose(
    request: &Request,
    config: &Config,
    retrieval: Option<&Index>,
    model: Option<&Model>,
    slot_logits: Option<&[[f64; 2]]>,
) -> StudyResult<Vec<String>> {
    let slots = request.case.slots()?;
    let width = slots.len();
    let projection = request.case.digest()?;
    let assignments = (0..1 << width)
        .map(|mask| {
            let spelling = bits(mask, width);
            Ok(Assignment {
                mask,
                failures: request.case.mismatches(mask)?,
                tie: hash(&[&projection, spelling.as_bytes()]),
                fixed_tie: hash(&[
                    b"violet/composite/v1/fixed\0",
                    &projection,
                    spelling.as_bytes(),
                ]),
            })
        })
        .collect::<StudyResult<Vec<_>>>()?;

    let mut unique = BTreeSet::new();
    for source in &config.sources {
        let mut order = assignments.iter().collect::<Vec<_>>();
        match source.source {
            Source::Grammar => order.sort_unstable_by_key(|candidate| {
                let penalty = slots
                    .iter()
                    .enumerate()
                    .map(|(index, slot)| grammar_penalty(slot, bit(candidate.mask, width, index)))
                    .sum::<u32>();
                (candidate.failures, penalty, candidate.tie, candidate.mask)
            }),
            Source::Retrieval => {
                let index = retrieval.ok_or("missing trained retrieval index")?;
                let table = index.slot_scores(&request.case, &slots)?;
                let scores = additive_scores(&table);
                order.sort_unstable_by(|a, b| {
                    scores[b.mask]
                        .total_cmp(&scores[a.mask])
                        .then(a.failures.cmp(&b.failures))
                        .then(a.tie.cmp(&b.tie))
                        .then(a.mask.cmp(&b.mask))
                });
            }
            Source::Dcoder => {
                let logits = slot_logits.ok_or("missing diffusion logits")?;
                if logits.len() != width || !logits.iter().flatten().all(|value| value.is_finite())
                {
                    return Err("invalid diffusion logits".into());
                }
                let scores = additive_scores(logits);
                order.sort_unstable_by(|a, b| {
                    scores[b.mask]
                        .total_cmp(&scores[a.mask])
                        .then(a.tie.cmp(&b.tie))
                        .then(a.mask.cmp(&b.mask))
                });
            }
            Source::Full => (),
        }
        unique.extend(
            order
                .iter()
                .take(source.count)
                .map(|candidate| candidate.mask),
        );
    }

    // The selector receives only the union of masks. Source identity and source
    // ordering cannot affect a decision, including after duplicate proposals.
    let selected = match config.selector {
        Selector::Unary => {
            let ranking = model.ok_or("missing unary ranker")?.rank(request)?;
            return ranking
                .into_iter()
                .filter_map(|spelling| match parse_bits(&spelling, width) {
                    Ok(mask) if unique.contains(&mask) => Some(Ok(spelling)),
                    Ok(_) => None,
                    Err(error) => Some(Err(error)),
                })
                .collect();
        }
        Selector::Public => {
            let mut selected = unique
                .into_iter()
                .map(|mask| &assignments[mask])
                .collect::<Vec<_>>();
            selected.sort_unstable_by_key(|entry| (entry.failures, entry.tie, entry.mask));
            selected
        }
        Selector::Fixed => {
            let mut selected = unique
                .into_iter()
                .map(|mask| &assignments[mask])
                .collect::<Vec<_>>();
            selected.sort_unstable_by_key(|entry| (entry.fixed_tie, entry.mask));
            selected
        }
    };
    Ok(selected
        .iter()
        .map(|candidate| bits(candidate.mask, width))
        .collect())
}

fn read_json<T: serde::de::DeserializeOwned>(path: &str) -> StudyResult<T> {
    let file = File::open(path).map_err(|err| err.to_string())?;
    serde_json::from_reader(io::BufReader::new(file)).map_err(|err| err.to_string())
}

fn serve(config_path: &str) -> StudyResult<()> {
    let config: Config = read_json(config_path)?;
    let external = config
        .sources
        .iter()
        .any(|quota| matches!(quota.source, Source::Dcoder));
    let retrieval = config
        .sources
        .iter()
        .any(|quota| matches!(quota.source, Source::Retrieval))
        .then(|| read_json("/candidate/retrieval.json"))
        .transpose()?;
    let unary = matches!(config.selector, Selector::Unary)
        .then(|| read_json("/candidate/unary.json"))
        .transpose()?;

    let mut out = BufWriter::new(io::stdout().lock());
    writeln!(out, "{{\"ready\":true}}")
        .and_then(|()| out.flush())
        .map_err(|err| err.to_string())?;

    for line in io::stdin().lock().lines() {
        let line = line.map_err(|err| err.to_string())?;
        let (request, logits) = if external {
            let input: DiffusionRequest =
                serde_json::from_str(&line).map_err(|err| err.to_string())?;
            (input.request, Some(input.slot_logits))
        } else {
            (
                serde_json::from_str(&line).map_err(|err| err.to_string())?,
                None,
            )
        };
        let prediction = propose(
            &request,
            &config,
            retrieval.as_ref(),
            unary.as_ref(),
            logits.as_deref(),
        )?;
        serde_json::to_writer(
            &mut out,
            &Prediction {
                id: &request.id,
                prediction,
            },
        )
        .map_err(|err| err.to_string())?;
        writeln!(out)
            .and_then(|()| out.flush())
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [mode, config] if mode == "predict" => serve(config),
        [mode, shard, index, receipt] if mode == "index" => retrieval::build(shard, index, receipt),
        [mode, inputs, original, diverse, output] if mode == "explain-losses" => {
            audit::explain(inputs, original, diverse, output)
        }
        [mode, original, other, out, receipt] if mode == "diversify" => {
            training::diversify(original, other, out, receipt)
        }
        [mode, train, output, arm, seed, ridge] if mode == "fit" => {
            training::fit(train, output, arm, seed, ridge)
        }
        _ => Err("usage: predict CONFIG | index SHARD INDEX RECEIPT | explain-losses REQUESTS ORIGINAL DIVERSE OUTPUT | diversify ORIGINAL OTHER OUT RECEIPT | fit TRAIN MODEL ARM SEED RIDGE".into()),
    };
    if let Err(err) = result {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
