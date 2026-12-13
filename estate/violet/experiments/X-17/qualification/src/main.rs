use serde::Deserialize;
use serde_json::{Value, json};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

const CATEGORIES: [&str; 3] = ["OJ_A", "OJ_V", "OJ_VA"];

#[derive(Deserialize)]
struct Pair {
    category: String,
    pair_id: usize,
    problem_id: usize,
    program_1_code: String,
    program_2_code: String,
    truth_label: bool,
    #[serde(flatten)]
    metadata: BTreeMap<String, Value>,
}

#[derive(Default)]
struct Tally {
    positive: usize,
    tied: usize,
    negative: usize,
}

impl Tally {
    fn add(&mut self, ordering: Ordering) {
        match ordering {
            Ordering::Greater => self.positive += 1,
            Ordering::Equal => self.tied += 1,
            Ordering::Less => self.negative += 1,
        }
    }

    fn report(self) -> Value {
        json!({"positive_wins": self.positive, "ties": self.tied, "negative_wins": self.negative})
    }
}

fn compare((an, ad): (usize, usize), (bn, bd): (usize, usize)) -> Ordering {
    ((an as u128) * (bd as u128)).cmp(&((bn as u128) * (ad as u128)))
}

fn trigram(a: &[u8], b: &[u8]) -> (usize, usize) {
    let a: HashSet<_> = a.windows(3).collect();
    let b: HashSet<_> = b.windows(3).collect();
    let intersection = a.intersection(&b).count();
    let union = a.len() + b.len() - intersection;
    if union == 0 {
        (1, 1)
    } else {
        (intersection, union)
    }
}

fn tokens(bytes: &[u8]) -> HashMap<&[u8], usize> {
    let mut counts = HashMap::new();
    let mut cursor = 0;
    while let Some(&start) = bytes.get(cursor) {
        let from = cursor;
        cursor += 1;
        if matches!(start, b' ' | b'\t'..=b'\r') {
            continue;
        }
        if start.is_ascii_alphabetic() || start == b'_' {
            while bytes
                .get(cursor)
                .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'_')
            {
                cursor += 1;
            }
        } else if start.is_ascii_digit() {
            while bytes.get(cursor).is_some_and(u8::is_ascii_digit) {
                cursor += 1;
            }
        }
        *counts.entry(&bytes[from..cursor]).or_default() += 1;
    }
    counts
}

fn dice(a: &[u8], b: &[u8]) -> (usize, usize) {
    let a = tokens(a);
    let b = tokens(b);
    let intersection: usize = a
        .iter()
        .map(|(key, count)| *count.min(b.get(key).unwrap_or(&0)))
        .sum();
    let size: usize = a.values().chain(b.values()).sum();
    if size == 0 {
        (1, 1)
    } else {
        (2 * intersection, size)
    }
}

fn blank(source: &[u8]) -> bool {
    source.iter().all(|b| matches!(b, b' ' | b'\t'..=b'\r'))
}

fn read(path: &Path, category: &str) -> Vec<Pair> {
    let input = fs::read_to_string(path).unwrap();
    assert!(input.len() <= 4_000_000);
    let rows: Vec<Pair> = input
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 400);
    assert_eq!(
        rows.iter()
            .map(|row| row.pair_id)
            .collect::<BTreeSet<_>>()
            .len(),
        rows.len()
    );
    assert!(rows.iter().all(|row| row.category == category));
    rows
}

fn main() {
    let arg = std::env::args_os()
        .nth(1)
        .expect("expected pinned input directory");
    let input = Path::new(&arg);
    let data: Vec<_> = CATEGORIES
        .iter()
        .map(|category| read(&input.join(format!("{category}.jsonl")), category))
        .collect();
    let mut source_roots = HashMap::<&str, BTreeSet<(&str, usize)>>::new();
    let mut anchor_sets = Vec::new();
    let mut category_reports = BTreeMap::new();
    for (category, pairs) in CATEGORIES.into_iter().zip(&data) {
        let mut roots = BTreeMap::<usize, Vec<&Pair>>::new();
        let mut metadata = BTreeSet::new();
        for pair in pairs {
            roots.entry(pair.problem_id).or_default().push(pair);
            metadata.extend(pair.metadata.keys());
            for source in [&pair.program_1_code, &pair.program_2_code] {
                source_roots
                    .entry(source)
                    .or_default()
                    .insert((category, pair.problem_id));
            }
        }
        assert_eq!(roots.len(), 200);
        let mut tri = Tally::default();
        let mut token = Tally::default();
        let mut nonblank_tri = Tally::default();
        let mut nonblank_token = Tally::default();
        let mut empty_sources = [0; 3];
        let mut blank_sources = [0; 3];
        let mut anchors = BTreeSet::new();
        for moves in roots.values() {
            assert_eq!(moves.len(), 2);
            assert!(
                moves[0].program_1_code == moves[1].program_1_code,
                "anchor mismatch"
            );
            assert_ne!(moves[0].truth_label, moves[1].truth_label);
            let (positive, negative) = if moves[0].truth_label {
                (moves[0], moves[1])
            } else {
                (moves[1], moves[0])
            };
            anchors.insert(positive.program_1_code.as_str());
            let a = positive.program_1_code.as_bytes();
            let p = positive.program_2_code.as_bytes();
            let n = negative.program_2_code.as_bytes();
            let tri_order = compare(trigram(a, p), trigram(a, n));
            let token_order = compare(dice(a, p), dice(a, n));
            tri.add(tri_order);
            token.add(token_order);
            let sources = [a, p, n];
            for (i, source) in sources.into_iter().enumerate() {
                empty_sources[i] += usize::from(source.is_empty());
                blank_sources[i] += usize::from(blank(source));
            }
            if !sources.into_iter().any(blank) {
                nonblank_tri.add(tri_order);
                nonblank_token.add(token_order);
            }
        }
        let exact_source_count = source_roots
            .values()
            .filter(|locations| locations.iter().any(|(c, _)| c == &category))
            .count();
        let input_fields = [
            "input",
            "inputs",
            "test_inputs",
            "test_cases",
            "execution_trace",
            "traces",
            "trace",
        ];
        let found: Vec<_> = input_fields
            .iter()
            .filter(|key| metadata.contains(&key.to_string()))
            .collect();
        category_reports.insert(category, json!({
            "pairs": pairs.len(), "root_groups": roots.len(),
            "exact_distinct_anchors": anchors.len(), "exact_distinct_sources": exact_source_count,
            "trigram_jaccard": tri.report(), "token_dice": token.report(),
            "empty_sources_in_anchor_positive_negative_order": empty_sources,
            "blank_sources_in_anchor_positive_negative_order": blank_sources,
            "nonblank_group_trigram_jaccard": nonblank_tri.report(),
            "nonblank_group_token_dice": nonblank_token.report(),
            "upstream_fields_outside_source_and_labels": metadata, "execution_input_or_trace_fields": found,
        }));
        anchor_sets.push((category, anchors));
    }
    let mut shared = BTreeMap::new();
    for (i, (a, a_set)) in anchor_sets.iter().enumerate() {
        for (b, b_set) in &anchor_sets[i + 1..] {
            shared.insert(format!("{a}/{b}"), a_set.intersection(b_set).count());
        }
    }
    let cross_category = source_roots
        .values()
        .filter(|locations| {
            locations
                .iter()
                .map(|(category, _)| category)
                .collect::<BTreeSet<_>>()
                .len()
                > 1
        })
        .count();
    let cross_root = source_roots
        .values()
        .filter(|locations| locations.len() > 1)
        .count();
    println!("{}", serde_json::to_string_pretty(&json!({
        "schema": "violet/x17-equibench-qualification/v1", "categories": category_reports,
        "unique_exact_sources": source_roots.len(), "exact_sources_in_multiple_category_roots": cross_root,
        "exact_sources_in_multiple_categories": cross_category, "exact_shared_anchors_by_category_pair": shared,
    })).unwrap());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparisons_use_exact_fractions() {
        assert_eq!(compare((2, 6), (1, 3)), Ordering::Equal);
        assert_eq!(compare((3, 4), (2, 3)), Ordering::Greater);
        assert_eq!(trigram(b"abcd", b"abce"), (1, 3));
        assert_eq!(dice(b"a a 1", b"a 2 2"), (2, 6));
    }
}
