use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::case::{Case, Slot, StudyResult};
use crate::training::{open_lines, write_json};

const LICENSES: &[&str] = &[
    "apache-2.0",
    "mit",
    "bsd-2-clause",
    "bsd-3-clause",
    "isc",
    "cc0-1.0",
    "unlicense",
];
const OPERATORS: &[&str] = &["+", "-", "*", "<", "<=", "==", "!=", ">=", ">"];
type Trigram = (String, String, String);

#[derive(Deserialize)]
struct Commit {
    commit: String,
    license: String,
    repos: String,
    lang: String,
    old_contents: String,
    new_contents: String,
}

#[derive(Deserialize, Serialize)]
pub struct Index {
    inside: BTreeMap<String, u64>,
    aside: BTreeMap<String, u64>,
    global: BTreeMap<String, u64>,
}

fn lex(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let byte = bytes[i];
        i += 1;
        if byte.is_ascii_whitespace() || !byte.is_ascii() {
            continue;
        }
        if bytes[start..].starts_with(b"//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[start..].starts_with(b"/*") {
            i += 1;
            let mut depth = 1;
            while i < bytes.len() && depth != 0 {
                if bytes[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if bytes[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if byte == b'"' {
            while i < bytes.len() {
                let consumed = bytes[i];
                i += 1;
                if consumed == b'"' {
                    break;
                }
                if consumed == b'\\' && i < bytes.len() {
                    i += 1;
                }
            }
            continue;
        }
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
        } else if byte == b'{' {
            let digits = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i > digits && bytes.get(i) == Some(&b'}') {
                i += 1;
            } else {
                i = digits;
            }
        } else if (matches!(byte, b'<' | b'>' | b'!' | b'=') && bytes.get(i) == Some(&b'='))
            || (byte == b':' && bytes.get(i) == Some(&b':'))
        {
            i += 1;
        }
        out.push(&text[start..i]);
    }
    out
}

fn atom(token: &str) -> &str {
    if matches!(
        token,
        "if" | "else"
            | "let"
            | "return"
            | "{"
            | "}"
            | "("
            | ")"
            | "["
            | "]"
            | ","
            | ";"
            | "="
            | ":"
            | "::"
            | "^"
            | "|"
            | "&"
            | "#"
            | ""
    ) || OPERATORS.contains(&token)
    {
        return token;
    }
    "@atom"
}

fn candidate_token(token: &str) -> bool {
    OPERATORS.contains(&token)
        || matches!(token, "x" | "y")
        || token
            .parse::<i32>()
            .is_ok_and(|value| (0..=4).contains(&value))
}

fn contexts(text: &str) -> BTreeMap<Trigram, u64> {
    let lexemes = lex(text);
    let mut out = BTreeMap::new();
    for window in lexemes.windows(3) {
        let [left, token, right] = window else {
            unreachable!()
        };
        if candidate_token(token) {
            *out.entry((atom(left).into(), (*token).into(), atom(right).into()))
                .or_default() += 1;
        }
    }
    out
}

fn count(map: &BTreeMap<String, u64>, key: &str) -> f64 {
    map.get(key).copied().unwrap_or(0) as f64
}

impl Index {
    fn incorporate(&mut self, old: &str, new: &str) -> u64 {
        let old = contexts(old);
        let new = contexts(new);
        let mut observations = 0;
        for ((left, token, right), occurrences) in new {
            let seen = (left.as_str(), token.as_str(), right.as_str());
            let delta = occurrences.saturating_sub(
                old.get(&(left.clone(), token.clone(), right.clone()))
                    .copied()
                    .unwrap_or(0),
            );
            if delta == 0 {
                continue;
            }
            observations += delta;
            *self
                .inside
                .entry(format!("{} {} {}", seen.0, seen.1, seen.2))
                .or_default() += delta;
            *self
                .aside
                .entry(format!("L {} {}", seen.0, seen.1))
                .or_default() += delta;
            *self
                .aside
                .entry(format!("R {} {}", seen.1, seen.2))
                .or_default() += delta;
            *self.global.entry(token).or_default() += delta;
        }
        observations
    }

    pub fn slot_scores(&self, case: &Case, slots: &[Slot]) -> StudyResult<Vec<[f64; 2]>> {
        let serialized = serde_json::to_value(case).map_err(|err| err.to_string())?;
        let template = serialized["template"]
            .as_str()
            .ok_or("missing typed template")?;
        let lexemes = lex(template);
        let mut scores = Vec::with_capacity(slots.len());
        for (i, slot) in slots.iter().enumerate() {
            let placeholder = format!("{{{i}}}");
            let at = lexemes
                .iter()
                .position(|token| *token == placeholder)
                .ok_or("missing template placeholder")?;
            let left = atom(at.checked_sub(1).map_or("", |prev| lexemes[prev]));
            let right = atom(lexemes.get(at + 1).copied().unwrap_or(""));
            let weights = slot.alternatives.each_ref().map(|token| {
                let token = token
                    .strip_prefix('-')
                    .filter(|digits| !digits.is_empty())
                    .unwrap_or(token);
                let inner = count(&self.inside, &format!("{left} {token} {right}"));
                let backoff = count(&self.aside, &format!("L {left} {token}"))
                    + count(&self.aside, &format!("R {token} {right}"));
                1.0 + inner + backoff / 8.0 + count(&self.global, token) / 128.0
            });
            let total = weights.iter().sum::<f64>();
            scores.push(weights.map(|weight| (weight / total).ln()));
        }
        Ok(scores)
    }
}

pub fn build(shard: &str, index_path: &str, receipt: &str) -> StudyResult<()> {
    let mut index = Index {
        inside: BTreeMap::new(),
        aside: BTreeMap::new(),
        global: BTreeMap::new(),
    };
    let mut rows = 0;
    let mut allowed = 0;
    let mut usable = 0;
    let mut observations = 0;
    let mut repos = BTreeSet::new();
    let mut identities = BTreeSet::new();
    let mut admitted_licenses = BTreeMap::new();
    for line in open_lines(shard)?.lines() {
        let line = line.map_err(|err| err.to_string())?;
        let row: Commit = serde_json::from_str(&line).map_err(|err| err.to_string())?;
        rows += 1;
        if !row.lang.eq_ignore_ascii_case("rust")
            || !LICENSES.contains(&row.license.as_str())
            || row.repos.is_empty()
            || row.commit.is_empty()
        {
            continue;
        }
        allowed += 1;
        let identity = crate::hash(&[
            row.old_contents.as_bytes(),
            b"\0",
            row.new_contents.as_bytes(),
        ]);
        if !identities.insert(identity) {
            continue;
        }
        let delta = index.incorporate(&row.old_contents, &row.new_contents);
        if delta > 0 {
            usable += 1;
            observations += delta;
            *admitted_licenses.entry(row.license).or_insert(0) += 1;
            repos.extend(row.repos.split(',').map(str::to_owned));
        }
    }
    if usable == 0 || observations == 0 {
        return Err("licensed shard contains no usable Rust edit contexts".into());
    }
    write_json(index_path, &index)?;
    write_json(
        receipt,
        &json!({
            "rows": rows, "license_admitted": allowed, "usable_distinct_edits": usable,
            "repositories": repos.len(), "license_counts": admitted_licenses, "contexts": index.inside.len(),
            "observations": observations,
        }),
    )
}
