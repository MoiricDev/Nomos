use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};

use serde::{Deserialize, Serialize};

use crate::case::{Request, StudyResult, parse_bits};
use crate::features::{Design, Features};
use crate::model::{Arm, Model};
use crate::{hash, read_json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Comparison {
    request: Request,
    original: Vec<String>,
    diverse: Vec<String>,
}

#[derive(Deserialize)]
struct UnaryWeights {
    arm: Arm,
    training_roots: usize,
    seed: u64,
    ridge: f64,
    weights: Vec<f64>,
    vocabulary: BTreeMap<String, usize>,
}

#[derive(Serialize)]
struct Contribution {
    feature: String,
    value: i8,
    coefficient: Option<f64>,
}

#[derive(Serialize)]
struct Score {
    energy: f64,
    terms: Vec<Contribution>,
}

#[derive(Serialize)]
struct Mask<'a> {
    mask: &'a str,
    public_failures: u8,
    tie_rank: usize,
    tie_sha256: String,
    original: Score,
    diverse: Score,
}

#[derive(Serialize)]
struct Order<'a> {
    decider: &'static str,
    first: &'a str,
    original_minus_diverse_mask_energy: f64,
}

impl UnaryWeights {
    fn validate(&self) -> StudyResult<()> {
        let vocabulary: BTreeSet<_> = self.vocabulary.values().copied().collect();
        if self.arm != Arm::Unary
            || self.training_roots != 512
            || self.seed != 11
            || self.ridge != 0.01
            || self.weights.iter().any(|weight| !weight.is_finite())
            || self.weights.len() != self.vocabulary.len()
            || !vocabulary.into_iter().eq(0..self.weights.len())
        {
            return Err("unexpected frozen unary fit identity".into());
        }
        Ok(())
    }

    fn score(&self, features: &Features) -> Score {
        let terms = features
            .iter()
            .map(|(feature, &value)| Contribution {
                feature: feature.clone(),
                value,
                coefficient: self.vocabulary.get(feature).map(|&i| self.weights[i]),
            })
            .collect::<Vec<_>>();
        let energy = terms
            .iter()
            .filter_map(|term| {
                term.coefficient
                    .map(|weight| weight * f64::from(term.value))
            })
            .sum();
        Score { energy, terms }
    }
}

fn pair_order<'a>(masks: &[Mask<'a>; 2], original_fit: bool) -> StudyResult<Order<'a>> {
    let [original, diverse] = masks;
    let energy = |mask: &Mask| {
        if original_fit {
            mask.original.energy
        } else {
            mask.diverse.energy
        }
    };
    let (original_energy, diverse_energy) = (energy(original), energy(diverse));
    let energy_order = original_energy
        .partial_cmp(&diverse_energy)
        .ok_or("non-finite energy")?;
    let (decider, order) = [
        (
            "public_failures",
            original.public_failures.cmp(&diverse.public_failures),
        ),
        ("unary_energy", energy_order),
        ("canonical_tie", original.tie_rank.cmp(&diverse.tie_rank)),
    ]
    .into_iter()
    .find(|(_, order)| *order != Ordering::Equal)
    .ok_or("different masks must have different tie ranks")?;
    Ok(Order {
        decider,
        first: if order == Ordering::Less {
            original.mask
        } else {
            diverse.mask
        },
        original_minus_diverse_mask_energy: original_energy - diverse_energy,
    })
}

fn partition_ranking(
    model: &Model,
    request: &Request,
    pool: &BTreeSet<&str>,
) -> StudyResult<Vec<String>> {
    Ok(model
        .rank(request)?
        .into_iter()
        .filter(|mask| pool.contains(mask.as_str()))
        .collect())
}

pub fn explain(
    inputs: &str,
    original_path: &str,
    diverse_path: &str,
    output: &str,
) -> StudyResult<()> {
    let original: UnaryWeights = read_json(original_path)?;
    let diverse: UnaryWeights = read_json(diverse_path)?;
    original.validate()?;
    diverse.validate()?;
    let original_ranker: Model = read_json(original_path)?;
    let diverse_ranker: Model = read_json(diverse_path)?;
    let source = File::open(inputs).map_err(|err| err.to_string())?;
    let mut ids = BTreeSet::new();
    let mut rows = Vec::new();
    for line in BufReader::new(source).lines() {
        let comparison: Comparison = serde_json::from_str(&line.map_err(|err| err.to_string())?)
            .map_err(|err| err.to_string())?;
        let request = &comparison.request;
        if !ids.insert(request.id.clone()) {
            return Err("duplicate audit case".into());
        }
        let membership: BTreeSet<_> = comparison.original.iter().map(String::as_str).collect();
        if membership.len() != 8
            || comparison.original.len() != 8
            || comparison.diverse.len() != 8
            || membership != comparison.diverse.iter().map(String::as_str).collect()
            || comparison.original[0] == comparison.diverse[0]
        {
            return Err("expected a frozen eight-mask pool with different first choices".into());
        }
        if partition_ranking(&original_ranker, request, &membership)? != comparison.original
            || partition_ranking(&diverse_ranker, request, &membership)? != comparison.diverse
        {
            return Err("frozen ranking differs from model replay".into());
        }
        let projection = request.case.digest()?;
        let tie = |mask: &str| hash(&[&projection, mask.as_bytes()]);
        let mut tie_order: Vec<_> = membership.into_iter().collect();
        tie_order.sort_by_cached_key(|mask| (tie(mask), *mask));
        let slots = request.case.slots()?;
        let design = Design::new(&slots, false);
        let score_mask = |spelling: &str| -> StudyResult<_> {
            let index = parse_bits(spelling, slots.len())?;
            let features = design.features(&slots, index);
            Ok((
                request.case.mismatches(index)?,
                tie_order
                    .iter()
                    .position(|mask| *mask == spelling)
                    .ok_or("unknown tie rank")?,
                tie(spelling)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>(),
                original.score(&features),
                diverse.score(&features),
            ))
        };
        let [original_first, diverse_first] = [&comparison.original[0], &comparison.diverse[0]];
        let build_mask = |spelling, parts: (u8, usize, String, Score, Score)| Mask {
            mask: spelling,
            public_failures: parts.0,
            tie_rank: parts.1,
            tie_sha256: parts.2,
            original: parts.3,
            diverse: parts.4,
        };
        let masks = [
            build_mask(original_first, score_mask(original_first)?),
            build_mask(diverse_first, score_mask(diverse_first)?),
        ];
        let original_order = pair_order(&masks, true)?;
        let diverse_order = pair_order(&masks, false)?;
        if original_order.first != original_first || diverse_order.first != diverse_first {
            return Err("pairwise ordering did not reproduce the frozen first choices".into());
        }
        rows.push(serde_json::json!({
            "id": request.id,
            "masks_original_then_diverse": masks,
            "original_order": original_order,
            "diverse_order": diverse_order,
            "canonical_tie_order": tie_order,
            "frozen_original": comparison.original,
            "frozen_diverse": comparison.diverse,
        }));
    }
    if rows.len() != 2 {
        return Err("audit requires exactly two distinct losses".into());
    }
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(output)
        .map_err(|err| err.to_string())?;
    for row in &rows {
        serde_json::to_writer(&mut file, row).map_err(|err| err.to_string())?;
        writeln!(file).map_err(|err| err.to_string())?;
    }
    file.flush().map_err(|err| err.to_string())
}
