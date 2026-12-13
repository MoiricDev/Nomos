//! Mark known room names and retrieve a temporal proposal from development cases.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::process::ExitCode;

const ROOMS: [&str; 4] = ["red", "blue", "green", "yellow"];
const NEIGHBORS: usize = 5;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn split_row(line: &str) -> io::Result<(&str, &str)> {
    let (id, rest) = line
        .split_once('\t')
        .ok_or_else(|| invalid("missing case ID"))?;
    if id.len() != 24
        || !id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(invalid("malformed case ID"));
    }
    Ok((id, rest))
}

fn checked_formula(body: &str) -> (&'static str, String) {
    let tokens: Vec<_> = body.split_ascii_whitespace().take(129).collect();
    if tokens.as_slice() == ["hold"] {
        return ("hold", "-".into());
    }
    let mut slots = 1;
    for &token in &tokens {
        if slots == 0 || tokens.len() > 128 {
            return ("formula", "-".into());
        }
        slots -= 1;
        slots += match token {
            "&" | "|" => 2,
            "F" | "G" | "!" => 1,
            room if ROOMS.contains(&room) => 0,
            _ => return ("formula", "-".into()),
        };
    }
    if slots != 0 {
        return ("formula", "-".into());
    }
    ("admitted", tokens.join(" "))
}

fn mark(text: &str) -> String {
    let mut marked = String::with_capacity(text.len());
    let mut cursor = 0;
    for (end, separator) in text
        .char_indices()
        .filter(|(_, c)| !c.is_ascii_alphanumeric())
        .chain(std::iter::once((text.len(), '\0')))
    {
        let word = &text[cursor..end];
        if ROOMS.iter().any(|room| word.eq_ignore_ascii_case(room)) {
            marked.push('[');
            marked.push_str(word);
            marked.push(']');
        } else {
            marked.push_str(word);
        }
        if end != text.len() {
            marked.push(separator);
            cursor = end + separator.len_utf8();
        }
    }
    marked
}

type Features = BTreeSet<String>;

fn features(text: &str) -> Features {
    let words: Vec<_> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut out: Features = words.iter().map(|word| format!("w:{word}")).collect();
    out.extend(
        words
            .windows(2)
            .map(|pair| format!("b:{} {}", pair[0], pair[1])),
    );
    let characters = format!(" {} ", words.join(" "));
    out.extend(
        characters
            .as_bytes()
            .windows(3)
            .map(|window| format!("c:{}", std::str::from_utf8(window).expect("ASCII features"))),
    );
    out
}

struct TrainingExample {
    id: String,
    features: Features,
    target: String,
}

fn load_training(path: &std::ffi::OsStr) -> io::Result<Vec<TrainingExample>> {
    let mut examples = Vec::new();
    let mut seen = BTreeSet::new();
    for line in BufReader::new(File::open(path)?).lines() {
        let line = line?;
        let (id, rest) = split_row(&line)?;
        let (text, formula) = rest
            .split_once('\t')
            .ok_or_else(|| invalid("missing target"))?;
        let (status, target) = checked_formula(formula);
        if status != "admitted" || !seen.insert(id.to_owned()) || examples.len() >= 1024 {
            return Err(invalid("invalid development set"));
        }
        examples.push(TrainingExample {
            id: id.into(),
            features: features(text),
            target,
        });
    }
    if examples.len() < NEIGHBORS {
        return Err(invalid("too few development examples"));
    }
    Ok(examples)
}

fn retrieve(text: &str, training: &[TrainingExample]) -> String {
    let query = features(text);
    let mut neighbors: Vec<_> = training
        .iter()
        .map(|example| {
            let shared = example.features.intersection(&query).count();
            let unique = example.features.len() + query.len() - shared;
            let similarity = if unique == 0 {
                0.0
            } else {
                shared as f64 / unique as f64
            };
            (similarity, example)
        })
        .collect();
    neighbors.sort_unstable_by(|(left, a), (right, b)| {
        right.total_cmp(left).then_with(|| a.id.cmp(&b.id))
    });
    let mut scores = BTreeMap::<&str, (f64, usize)>::new();
    for (rank, (similarity, example)) in neighbors.iter().take(NEIGHBORS).enumerate() {
        let entry = scores.entry(&example.target).or_insert((0.0, rank));
        entry.0 += similarity;
    }
    scores
        .into_iter()
        .filter(|(_, (weight, _))| *weight > 0.0)
        .max_by(|(_, (a, rank_a)), (_, (b, rank_b))| {
            a.total_cmp(b).then_with(|| rank_b.cmp(rank_a))
        })
        .map_or_else(|| "hold".into(), |(target, _)| target.to_owned())
}

fn run() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let mode = args.next().ok_or_else(|| invalid("missing mode"))?;
    let training = match mode.to_str() {
        Some("mark" | "admit") => None,
        Some("retrieve") => Some(load_training(
            &args
                .next()
                .ok_or_else(|| invalid("missing development file"))?,
        )?),
        _ => return Err(invalid("unexpected mode")),
    };
    if args.next().is_some() {
        return Err(invalid("unexpected argument"));
    }
    let mut out = BufWriter::new(io::stdout().lock());
    let mut seen = BTreeSet::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let (id, value) = split_row(&line)?;
        if value.contains('\t')
            || value.len() > 8192
            || !seen.insert(id.to_owned())
            || seen.len() > 1024
        {
            return Err(invalid("invalid or duplicate candidate row"));
        }
        if mode == "admit" {
            let (status, formula) = checked_formula(value);
            writeln!(out, "{id}\t{status}\t{formula}")?;
        } else if let Some(training) = &training {
            if training.iter().any(|example| example.id == id) {
                return Err(invalid("case appears in both training and test"));
            }
            writeln!(out, "{id}\t{}", retrieve(value, training))?;
        } else {
            writeln!(out, "{id}\t{}", mark(value))?;
        }
    }
    out.flush()
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_keeps_punctuation_and_does_not_mark_substrings() {
        assert_eq!(
            mark("ré; Red, green-yellow bluetime"),
            "ré; [Red], [green]-[yellow] bluetime"
        );
    }

    #[test]
    fn validates_one_complete_typed_prefix_formula() {
        assert_eq!(
            checked_formula("F & red F blue"),
            ("admitted", "F & red F blue".into())
        );
        assert_eq!(checked_formula(" hold ").0, "hold");
        for invalid in ["F red blue", "F & red", "F R", "F X", "eventually red", ""] {
            assert_eq!(checked_formula(invalid).0, "formula");
        }
    }
}
