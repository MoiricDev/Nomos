use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::case::{Request, Slot, StudyResult, bit, bits, parse_bits};
use crate::features::{Design, Features, context};

const EPOCHS: usize = 16;
const BATCH: usize = 16;
const HIDDEN: usize = 16;
const RATE: f64 = 0.003;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    Fixed,
    Examples,
    Frequency,
    Lookup,
    Unary,
    Pairwise,
    Nonlinear,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrainingRow {
    pub request: Request,
    pub valid_bits: Vec<String>,
}

#[derive(Default, Deserialize, Serialize)]
struct Counts {
    grammar: BTreeMap<String, f64>,
    lookup: BTreeMap<String, [f64; 2]>,
}

#[derive(Deserialize, Serialize)]
pub struct Model {
    arm: Arm,
    seed: u64,
    ridge: f64,
    training_roots: usize,
    training_order_sha256: String,
    vocabulary: BTreeMap<String, usize>,
    weights: Vec<f64>,
    counts: Counts,
}

type Sparse = Vec<(usize, f64)>;

impl Arm {
    pub fn parse(arm: &str) -> StudyResult<Self> {
        match arm {
            "fixed" => Ok(Self::Fixed),
            "examples" => Ok(Self::Examples),
            "frequency" => Ok(Self::Frequency),
            "lookup" => Ok(Self::Lookup),
            "unary" => Ok(Self::Unary),
            "pairwise" => Ok(Self::Pairwise),
            "nonlinear" => Ok(Self::Nonlinear),
            _ => Err(format!("unknown arm {arm:?}")),
        }
    }

    fn learned(self) -> bool {
        matches!(self, Self::Unary | Self::Pairwise | Self::Nonlinear)
    }

    fn interactions(self) -> bool {
        matches!(self, Self::Pairwise | Self::Nonlinear)
    }
}

pub struct SplitMix(u64);

impl SplitMix {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut word = self.0;
        word = (word ^ (word >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        word = (word ^ (word >> 27)).wrapping_mul(0x94d049bb133111eb);
        word ^= word >> 31;
        (word >> 11) as f64 * (1.0 / (1_u64 << 53) as f64)
    }
}

impl Counts {
    fn observe(&mut self, arm: Arm, slots: &[Slot], valid: &[bool]) {
        let weight = 1.0 / valid.iter().filter(|&&ok| ok).count() as f64;
        for (index, slot) in slots.iter().enumerate() {
            let mut lookup = if arm == Arm::Lookup {
                Some(self.lookup.entry(context(slot)).or_default())
            } else {
                None
            };
            for (mask, &ok) in valid.iter().enumerate() {
                if ok {
                    let selected = bit(mask, slots.len(), index);
                    if let Some(counts) = &mut lookup {
                        counts[usize::from(slot.spin(selected) > 0)] += weight;
                    }
                    let key = format!("{}|{}", slot.kind, slot.alternatives[selected]);
                    *self.grammar.entry(key).or_default() += weight;
                }
            }
        }
    }

    fn energy(&self, arm: Arm, slots: &[Slot], mask: usize) -> f64 {
        slots
            .iter()
            .enumerate()
            .map(|(index, slot)| {
                let selected = bit(mask, slots.len(), index);
                if arm == Arm::Lookup
                    && let Some(counts) = self.lookup.get(&context(slot))
                {
                    let canonical = usize::from(slot.spin(selected) > 0);
                    return -((counts[canonical] + 0.5) / (counts[0] + counts[1] + 1.0)).ln();
                }
                let counts = slot
                    .alternatives
                    .iter()
                    .map(|token| {
                        let key = format!("{}|{token}", slot.kind);
                        self.grammar.get(&key).copied().unwrap_or(0.0) + 0.5
                    })
                    .collect::<Vec<_>>();
                -(counts[selected] / (counts[0] + counts[1])).ln()
            })
            .sum()
    }
}

impl Model {
    pub fn fit(arm: Arm, seed: u64, ridge: f64, rows: &[TrainingRow]) -> StudyResult<Self> {
        if arm.learned() && !matches!(ridge, 0.001 | 0.01) {
            return Err("registered ridge penalties are 0.001 and 0.01".into());
        }
        let mut model = Self {
            arm,
            seed,
            ridge,
            training_roots: 0,
            vocabulary: BTreeMap::new(),
            training_order_sha256: String::new(),
            weights: Vec::new(),
            counts: Counts::default(),
        };
        if matches!(arm, Arm::Fixed | Arm::Examples) {
            if !rows.is_empty() {
                return Err("fixed and examples arms require no training rows".into());
            }
            return Ok(model);
        }
        if rows.is_empty() {
            return Err("train-fitted arm received no roots".into());
        }

        let mut ordered = rows.iter().collect::<Vec<_>>();
        ordered.sort_by_cached_key(|&row| {
            let mut hash = Sha256::new();
            hash.update(b"violet/X-16/v1/fit-order\0");
            hash.update(seed.to_le_bytes());
            hash.update(row.request.id.as_bytes());
            (hash.finalize(), row.request.id.as_str())
        });
        let ordered_ids = ordered
            .iter()
            .map(|row| &row.request.id)
            .collect::<Vec<_>>();
        let encoded = serde_json::to_vec(&ordered_ids).map_err(|error| error.to_string())?;
        model.training_order_sha256 = format!("{:x}", Sha256::digest(encoded));
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut roots = Vec::with_capacity(rows.len());
        for row in ordered {
            if !ids.insert(&row.request.id) {
                return Err(format!("repeated training root {:?}", row.request.id));
            }
            let slots = row.request.case.slots()?;
            let mut valid = vec![false; 1 << slots.len()];
            for text in &row.valid_bits {
                let mask = parse_bits(text, slots.len())?;
                if valid[mask] || row.request.case.mismatches(mask)? != 0 {
                    return Err(format!(
                        "inconsistent validity label for {:?}",
                        row.request.id
                    ));
                }
                valid[mask] = true;
            }
            if !valid.iter().any(|&value| value) {
                return Err(format!(
                    "empty valid assignment set for {:?}",
                    row.request.id
                ));
            }
            if arm.learned() {
                let design = Design::new(&slots, arm.interactions());
                names.extend(design.names().map(str::to_owned));
                roots.push((slots, valid, design));
            } else {
                model.counts.observe(arm, &slots, &valid);
            }
        }
        model.training_roots = rows.len();
        if !arm.learned() {
            return Ok(model);
        }
        model.vocabulary = names
            .into_iter()
            .enumerate()
            .map(|(index, name)| (name, index))
            .collect();

        let roots = roots
            .into_iter()
            .map(|(slots, valid, design)| {
                let assignments = (0..valid.len())
                    .map(|mask| model.encode(design.features(&slots, mask)))
                    .collect();
                Root { assignments, valid }
            })
            .collect::<Vec<_>>();
        let width = model.vocabulary.len();
        let mut rng = SplitMix(seed);
        if arm == Arm::Nonlinear {
            let first_bound = (6.0 / (width + HIDDEN) as f64).sqrt();
            let output_bound = (6.0 / (HIDDEN + 1) as f64).sqrt();
            model
                .weights
                .extend((0..HIDDEN * width).map(|_| (2.0 * rng.unit() - 1.0) * first_bound));
            model.weights.extend([0.0; HIDDEN]);
            model
                .weights
                .extend((0..HIDDEN).map(|_| (2.0 * rng.unit() - 1.0) * output_bound));
            model.weights.push(0.0);
        } else {
            model.weights.resize(width, 0.0);
        }
        model.train(&roots)?;
        Ok(model)
    }

    fn encode(&self, features: Features) -> Sparse {
        features
            .into_iter()
            .filter_map(|(key, value)| {
                self.vocabulary
                    .get(&key)
                    .map(|&index| (index, f64::from(value)))
            })
            .collect()
    }

    fn energy(&self, features: &Sparse) -> f64 {
        if self.arm == Arm::Nonlinear {
            let hidden = self.hidden(features);
            let output = self.output_offset();
            self.weights[output + HIDDEN]
                + hidden
                    .iter()
                    .enumerate()
                    .map(|(index, value)| self.weights[output + index] * value)
                    .sum::<f64>()
        } else {
            dot(&self.weights, features)
        }
    }

    fn output_offset(&self) -> usize {
        HIDDEN * (self.vocabulary.len() + 1)
    }

    fn hidden(&self, features: &Sparse) -> [f64; HIDDEN] {
        let width = self.vocabulary.len();
        std::array::from_fn(|index| {
            let row = &self.weights[index * width..(index + 1) * width];
            (self.weights[HIDDEN * width + index] + dot(row, features)).tanh()
        })
    }

    fn add_gradient(&self, features: &Sparse, derivative: f64, gradient: &mut [f64]) {
        if self.arm == Arm::Nonlinear {
            let width = self.vocabulary.len();
            let output = self.output_offset();
            gradient[output + HIDDEN] += derivative;
            for (unit, value) in self.hidden(features).into_iter().enumerate() {
                gradient[output + unit] += derivative * value;
                let back = derivative * self.weights[output + unit] * (1.0 - value * value);
                gradient[HIDDEN * width + unit] += back;
                let row = &mut gradient[unit * width..(unit + 1) * width];
                add_sparse(row, features, back);
            }
        } else {
            add_sparse(gradient, features, derivative);
        }
    }

    fn train(&mut self, roots: &[Root]) -> StudyResult<()> {
        let mut adam = Adam::new(self.weights.len());
        let mut gradient = vec![0.0; self.weights.len()];
        let mut energies = Vec::with_capacity(16);
        for _ in 0..EPOCHS {
            for batch in roots.chunks(BATCH) {
                gradient.fill(0.0);
                for root in batch {
                    energies.clear();
                    energies.extend(
                        root.assignments
                            .iter()
                            .map(|features| self.energy(features)),
                    );
                    let all = log_normalizer(&energies, None);
                    let valid = log_normalizer(&energies, Some(&root.valid));
                    for ((features, &energy), &is_valid) in
                        root.assignments.iter().zip(&energies).zip(&root.valid)
                    {
                        let posterior = if is_valid {
                            (-energy - valid).exp()
                        } else {
                            0.0
                        };
                        let prior = (-energy - all).exp();
                        self.add_gradient(features, posterior - prior, &mut gradient);
                    }
                }
                for (update, &weight) in gradient.iter_mut().zip(&self.weights) {
                    *update = *update / batch.len() as f64 + self.ridge * weight;
                }
                adam.step(&mut self.weights, &gradient);
            }
        }
        if self.weights.iter().any(|value| !value.is_finite()) {
            return Err("fit produced non-finite weights".into());
        }
        Ok(())
    }

    pub fn rank(&self, request: &Request) -> StudyResult<Vec<String>> {
        let slots = request.case.slots()?;
        let public_digest = request.case.digest()?;
        let design = Design::new(&slots, self.arm.interactions());
        let mut ranked = Vec::with_capacity(1 << slots.len());
        for mask in 0..(1 << slots.len()) {
            let id = bits(mask, slots.len());
            let mut hasher = Sha256::new();
            hasher.update(public_digest);
            hasher.update(id.as_bytes());
            let tie: [u8; 32] = hasher.finalize().into();
            let failures = if self.arm == Arm::Fixed {
                0
            } else {
                request.case.mismatches(mask)?
            };
            let energy = match self.arm {
                Arm::Fixed | Arm::Examples => 0.0,
                Arm::Frequency | Arm::Lookup => self.counts.energy(self.arm, &slots, mask),
                _ => self.energy(&self.encode(design.features(&slots, mask))),
            };
            if !energy.is_finite() {
                return Err("non-finite ranking energy".into());
            }
            ranked.push((failures, energy, tie, id));
        }
        ranked.sort_unstable_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.partial_cmp(&b.1).unwrap())
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.3.cmp(&b.3))
        });
        Ok(ranked.into_iter().map(|(_, _, _, id)| id).collect())
    }
}

struct Root {
    assignments: Vec<Sparse>,
    valid: Vec<bool>,
}

fn log_normalizer(energies: &[f64], keep: Option<&[bool]>) -> f64 {
    let selected = || {
        energies
            .iter()
            .enumerate()
            .filter(|(index, _)| keep.is_none_or(|valid| valid[*index]))
            .map(|(_, &value)| -value)
    };
    let largest = selected().fold(f64::NEG_INFINITY, f64::max);
    largest
        + selected()
            .map(|value| (value - largest).exp())
            .sum::<f64>()
            .ln()
}

fn dot(weights: &[f64], features: &Sparse) -> f64 {
    features
        .iter()
        .map(|&(index, value)| weights[index] * value)
        .sum()
}

fn add_sparse(gradient: &mut [f64], features: &Sparse, scale: f64) {
    for &(index, value) in features {
        gradient[index] += scale * value;
    }
}

struct Adam {
    means: Vec<f64>,
    squares: Vec<f64>,
    mean_decay: f64,
    square_decay: f64,
}

impl Adam {
    fn new(width: usize) -> Self {
        Self {
            means: vec![0.0; width],
            squares: vec![0.0; width],
            mean_decay: 1.0,
            square_decay: 1.0,
        }
    }

    fn step(&mut self, weights: &mut [f64], gradient: &[f64]) {
        self.mean_decay *= 0.9;
        self.square_decay *= 0.999;
        for (index, (&gradient, weight)) in gradient.iter().zip(weights).enumerate() {
            self.means[index] = 0.9 * self.means[index] + 0.1 * gradient;
            self.squares[index] = 0.999 * self.squares[index] + 0.001 * gradient * gradient;
            let mean = self.means[index] / (1.0 - self.mean_decay);
            let square = self.squares[index] / (1.0 - self.square_decay);
            *weight -= RATE * mean / (square.sqrt() + 1e-8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditional_set_gradient_matches_finite_difference() {
        let energies = [0.5, -0.8, 1.1];
        let valid = [true, false, true];
        let loss = |energies: &[f64]| {
            log_normalizer(energies, None) - log_normalizer(energies, Some(&valid))
        };
        let all = log_normalizer(&energies, None);
        let good = log_normalizer(&energies, Some(&valid));
        let step = 1e-6;
        for (index, &energy) in energies.iter().enumerate() {
            let mut plus = energies;
            let mut minus = energies;
            plus[index] += step;
            minus[index] -= step;
            let finite = (loss(&plus) - loss(&minus)) / (2.0 * step);
            let expected = (if valid[index] {
                (-energy - good).exp()
            } else {
                0.0
            }) - (-energy - all).exp();
            assert!((expected - finite).abs() < 1e-8);
        }
    }

    #[test]
    fn tanh_gradient_matches_finite_difference() {
        let mut model = Model {
            arm: Arm::Nonlinear,
            seed: 11,
            ridge: 0.01,
            training_roots: 1,
            training_order_sha256: String::new(),
            vocabulary: [("a".to_string(), 0), ("b".to_string(), 1)].into(),
            weights: (0..(4 * HIDDEN + 1))
                .map(|index| (index as f64 - 32.0) * 0.005)
                .collect(),
            counts: Counts::default(),
        };
        let features = vec![(0, -2.0), (1, 1.0)];
        let mut gradient = vec![0.0; model.weights.len()];
        model.add_gradient(&features, 1.0, &mut gradient);
        let step = 1e-6;
        for (index, &derivative) in gradient.iter().enumerate() {
            model.weights[index] += step;
            let plus = model.energy(&features);
            model.weights[index] -= 2.0 * step;
            let minus = model.energy(&features);
            model.weights[index] += step;
            assert!((derivative - (plus - minus) / (2.0 * step)).abs() < 1e-8);
        }
    }

    #[test]
    fn first_adam_update_replays_analytical_step() {
        let initial = [0.2, -0.1, 0.0];
        let gradient: [f64; 3] = [-0.23, 0.42, 0.0];
        let mut first = initial;
        let mut replayed = initial;
        Adam::new(initial.len()).step(&mut first, &gradient);
        Adam::new(initial.len()).step(&mut replayed, &gradient);
        assert_eq!(first.map(f64::to_bits), replayed.map(f64::to_bits));
        for (index, value) in first.into_iter().enumerate() {
            let expected = initial[index] - RATE * gradient[index] / (gradient[index].abs() + 1e-8);
            assert!((value - expected).abs() < 1e-14);
        }
    }
}
