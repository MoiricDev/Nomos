//! Check candidate formulas for vocabulary, proposition scope, and LTL grammar.

#[allow(dead_code)]
#[path = "trace_eval.rs"]
mod trace_eval;

use std::collections::HashSet;
use std::env;
use std::io::{self, BufRead, BufWriter, Read, Write};
use std::process::ExitCode;
use trace_eval::{Mode, evaluate};

const ID_BYTES: usize = 24;
const MAX_ROW_BYTES: u64 = 16_384;
const MAX_PROPOSAL_BYTES: usize = 8192;
const MAX_ROWS: usize = 16_384;

#[derive(Debug, PartialEq, Eq)]
enum Admission {
    Admitted(String),
    Rejected(&'static str),
}

impl Admission {
    fn fields(&self) -> (&str, &str) {
        match self {
            Self::Admitted(formula) => ("admitted", formula),
            Self::Rejected(status) => (status, "-"),
        }
    }
}

fn tokens(proposal: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    for word in proposal.split_ascii_whitespace() {
        let mut start = 0;
        for (index, byte) in word.bytes().enumerate() {
            if matches!(byte, b'(' | b')') {
                if start < index {
                    tokens.push(&word[start..index]);
                }
                tokens.push(&word[index..index + 1]);
                start = index + 1;
            }
        }
        if start < word.len() {
            tokens.push(&word[start..]);
        }
    }
    tokens
}

fn admit(proposal: &str, allowed: u8) -> Admission {
    if proposal.len() > MAX_PROPOSAL_BYTES {
        return Admission::Rejected("syntax");
    }
    let tokens = tokens(proposal);
    if tokens.is_empty() {
        return Admission::Rejected("empty");
    }

    let mut used = 0;
    for &token in &tokens {
        used |= match token {
            "prop_1" => 1,
            "prop_2" => 2,
            "prop_3" => 4,
            "(" | ")" | "not" | "next" | "finally" | "globally" | "until" | "and" | "or"
            | "implies" | "double_implies" => 0,
            _ => return Admission::Rejected("vocabulary"),
        };
    }
    if used & !allowed != 0 {
        return Admission::Rejected("scope");
    }
    let normalized = tokens.join(" ");
    if evaluate(&normalized, &[0], Mode::Equivalence).is_err() {
        return Admission::Rejected("syntax");
    }
    Admission::Admitted(normalized)
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn parse_row(line: &str) -> io::Result<(&str, u8, &str)> {
    if !line.is_ascii() {
        return Err(invalid("expected an ASCII row"));
    }
    let mut columns = line.split('\t');
    let (Some(id), Some(mask), Some(proposal), None) = (
        columns.next(),
        columns.next(),
        columns.next(),
        columns.next(),
    ) else {
        return Err(invalid(
            "expected ID, allowed proposition mask and proposal separated by tabs",
        ));
    };
    if id.len() != ID_BYTES
        || !id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(invalid("ID must be 24 lowercase hexadecimal digits"));
    }
    let [mask @ b'1'..=b'7'] = mask.as_bytes() else {
        return Err(invalid(
            "allowed proposition mask must be one digit from 1 to 7",
        ));
    };
    Ok((id, *mask - b'0', proposal))
}

fn read_roster(mut input: impl BufRead) -> io::Result<Vec<(String, Admission)>> {
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        let bytes = (&mut input).take(MAX_ROW_BYTES + 1).read_line(&mut line)?;
        if bytes == 0 {
            break;
        }
        let row = results.len() + 1;
        if bytes as u64 > MAX_ROW_BYTES || row > MAX_ROWS {
            return Err(invalid(format!("row {row} exceeds the input bounds")));
        }
        let record = if let Some(record) = line.strip_suffix('\n') {
            record.strip_suffix('\r').unwrap_or(record)
        } else {
            &line
        };
        let (id, allowed, proposal) =
            parse_row(record).map_err(|error| invalid(format!("row {row}: {error}")))?;
        let id = id.to_owned();
        if !seen.insert(id.clone()) {
            return Err(invalid(format!("row {row} repeats ID {id}")));
        }
        results.push((id, admit(proposal, allowed)));
    }
    Ok(results)
}

fn run() -> io::Result<()> {
    if env::args_os().nth(1).is_some() {
        return Err(invalid("unexpected CLI argument"));
    }
    let results = read_roster(io::stdin().lock())?;
    let mut output = BufWriter::new(io::stdout().lock());
    for (id, admission) in results {
        let (status, normalized) = admission.fields();
        writeln!(output, "{id}\t{status}\t{normalized}")?;
    }
    output.flush()
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}\nUsage: admit_formula < candidates.tsv");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whitespace_and_parenthesis_separation_are_normalized() {
        assert_eq!(
            admit("  not(prop_1 until(next(prop_2)))  ", 3),
            Admission::Admitted("not ( prop_1 until ( next ( prop_2 ) ) )".to_owned())
        );
        assert_eq!(admit("notprop_1", 7), Admission::Rejected("vocabulary"));
        assert_eq!(admit("```prop_1```", 7), Admission::Rejected("vocabulary"));
        assert_eq!(
            admit("(prop_1)or(prop_2)", 3).fields(),
            ("admitted", "( prop_1 ) or ( prop_2 )")
        );
    }

    #[test]
    fn grammar_and_scope_reject_independently() {
        assert_eq!(admit("prop_1 and", 7), Admission::Rejected("syntax"));
        assert_eq!(admit("(prop_2", 7), Admission::Rejected("syntax"));
        assert_eq!(admit("prop_3", 3), Admission::Rejected("scope"));
        assert_eq!(admit("prop_2", 7), Admission::Admitted("prop_2".to_owned()));
        assert_eq!(admit("   ", 7), Admission::Rejected("empty"));
    }

    #[test]
    fn duplicate_or_non_ascii_input_rejects_the_roster() {
        let id = "0123456789abcdef01234567";
        let duplicates = format!("{id}\t7\tprop_1\n{id}\t3\tprop_2\n");
        assert!(read_roster(duplicates.as_bytes()).is_err());
        let invalid = format!("{id}\t7\t¬prop_1\n");
        assert!(read_roster(invalid.as_bytes()).is_err());
    }
}
