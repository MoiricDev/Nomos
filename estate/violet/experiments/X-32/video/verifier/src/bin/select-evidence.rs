use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead, Write};

const MAX_SENTENCES: usize = 128;
const MAX_LINE_BYTES: usize = 131_072;
const BUDGETS: usize = 4;
const COVERAGE_ARMS: [(&str, f64); 4] = [
    ("coverage_025", 0.25),
    ("coverage_050", 0.50),
    ("coverage_100", 1.00),
    ("coverage_200", 2.00),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    id: String,
    claim: String,
    sentences: Vec<String>,
}

#[derive(Serialize)]
struct Output {
    id: String,
    arms: BTreeMap<&'static str, Vec<Vec<usize>>>,
}

struct Features {
    weights: Vec<f64>,
    sentence_terms: Vec<Vec<usize>>,
    bm25: Vec<f64>,
}

fn features(claim: &str, sentences: &[String]) -> Features {
    let terms: BTreeSet<_> = tokens(claim).into_iter().collect();
    let terms: Vec<_> = terms.into_iter().collect();
    let mut frequencies = Vec::with_capacity(sentences.len());
    let mut lengths = Vec::with_capacity(sentences.len());
    for sentence in sentences {
        let mut counts = BTreeMap::new();
        let words = tokens(sentence);
        lengths.push(words.len());
        for word in words {
            *counts.entry(word).or_insert(0) += 1;
        }
        frequencies.push(counts);
    }
    let n = sentences.len() as f64;
    let average_length = (lengths.iter().sum::<usize>() as f64 / n).max(1.0);
    let weights: Vec<_> = terms
        .iter()
        .map(|word| {
            let df = frequencies.iter().filter(|m| m.contains_key(word)).count() as f64;
            (1.0 + (n - df + 0.5) / (df + 0.5)).ln()
        })
        .collect();
    let mut sentence_terms = Vec::with_capacity(sentences.len());
    let mut bm25 = Vec::with_capacity(sentences.len());
    for (counts, length) in frequencies.iter().zip(lengths) {
        let normalizer = 1.2 * (0.25 + 0.75 * length as f64 / average_length);
        let mut present = Vec::new();
        let mut relevance = 0.0;
        for (index, term) in terms.iter().enumerate() {
            if let Some(&count) = counts.get(term) {
                present.push(index);
                let frequency = f64::from(count);
                relevance += weights[index] * frequency * 2.2 / (frequency + normalizer);
            }
        }
        sentence_terms.push(present);
        bm25.push(relevance);
    }
    Features {
        weights,
        sentence_terms,
        bm25,
    }
}

fn tokens(text: &str) -> Vec<String> {
    // All arms use the same segmentation and retain words such as "no".
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn prefixes(order: &[usize]) -> Vec<Vec<usize>> {
    (1..=BUDGETS)
        .map(|count| order[..count.min(order.len())].to_vec())
        .collect()
}

fn best_by_score(indices: impl Iterator<Item = usize>, score: impl Fn(usize) -> f64) -> usize {
    // Earlier sentence indices break exact ties in each independent arm.
    indices
        .map(|index| (index, score(index)))
        .max_by(|&(i, left), &(j, right)| left.total_cmp(&right).then_with(|| j.cmp(&i)))
        .expect("nonempty candidate set")
        .0
}

fn bm25_order(relevance: &[f64]) -> Vec<usize> {
    let mut order: Vec<_> = (0..relevance.len()).collect();
    order.sort_by(|&i, &j| {
        relevance[j]
            .total_cmp(&relevance[i])
            .then_with(|| i.cmp(&j))
    });
    order
}

fn best_windows(relevance: &[f64]) -> Vec<Vec<usize>> {
    (1..=BUDGETS)
        .map(|count| {
            let size = count.min(relevance.len());
            let start = best_by_score(0..=relevance.len() - size, |i| {
                relevance[i..i + size].iter().sum()
            });
            (start..start + size).collect()
        })
        .collect()
}

fn coverage_order(features: &Features, alpha: f64) -> Vec<usize> {
    let n = features.bm25.len();
    let mut present = vec![false; features.weights.len()];
    let mut used = vec![false; n];
    let mut order = Vec::new();
    for _ in 0..BUDGETS.min(n) {
        let index = best_by_score((0..n).filter(|&i| !used[i]), |i| {
            let added = features.sentence_terms[i]
                .iter()
                .filter(|&&term| !present[term])
                .map(|&term| features.weights[term])
                .sum::<f64>();
            alpha * features.bm25[i] + added
        });
        for &term in &features.sentence_terms[index] {
            present[term] = true;
        }
        used[index] = true;
        order.push(index);
    }
    order
}

fn select(input: Input, arms: &[(&'static str, f64)]) -> Result<Output, &'static str> {
    if input.id.is_empty()
        || input.id.len() > 64
        || !input
            .id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || input.claim.trim().is_empty()
        || input.claim.len() > 4096
        || input.sentences.is_empty()
        || input.sentences.len() > MAX_SENTENCES
    {
        return Err("invalid claim or abstract");
    }
    let features = features(&input.claim, &input.sentences);
    let mut selections = BTreeMap::from([
        ("bm25", prefixes(&bm25_order(&features.bm25))),
        ("window", best_windows(&features.bm25)),
    ]);
    for &(name, alpha) in arms {
        selections.insert(name, prefixes(&coverage_order(&features, alpha)));
    }
    Ok(Output {
        id: input.id,
        arms: selections,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let coverage_arms = match args.as_slice() {
        [phase] if phase == "calibration" => &COVERAGE_ARMS[..],
        [phase, arm] if phase == "held" => {
            let index = COVERAGE_ARMS
                .iter()
                .position(|(name, _)| name == arm)
                .ok_or("unknown frozen coverage arm")?;
            &COVERAGE_ARMS[index..index + 1]
        }
        _ => return Err("use calibration or held COVERAGE_ARM".into()),
    };
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let mut ids = BTreeSet::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.len() > MAX_LINE_BYTES {
            return Err("claim JSON exceeds the input bound".into());
        }
        let result = select(serde_json::from_str(&line)?, coverage_arms)?;
        if !ids.insert(result.id.clone()) {
            return Err("duplicate claim identity".into());
        }
        serde_json::to_writer(&mut stdout, &result)?;
        stdout.write_all(b"\n")?;
    }
    stdout.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_can_choose_a_complementary_sentence() {
        let input = Features {
            weights: vec![1.0, 1.0],
            sentence_terms: vec![vec![0], vec![0], vec![1]],
            bm25: vec![2.0, 1.9, 1.0],
        };
        assert_eq!(&bm25_order(&input.bm25)[..2], &[0, 1]);
        assert_eq!(&coverage_order(&input, 1.0)[..2], &[0, 2]);
    }

    #[test]
    fn selection_preserves_ties_and_caps_short_documents() {
        let result = select(
            Input {
                id: "control-1".into(),
                claim: "zebra".into(),
                sentences: vec!["x".into(), "y".into()],
            },
            &COVERAGE_ARMS,
        )
        .unwrap();
        for rows in result.arms.values() {
            assert_eq!(*rows, vec![vec![0], vec![0, 1], vec![0, 1], vec![0, 1]]);
        }
    }
}
