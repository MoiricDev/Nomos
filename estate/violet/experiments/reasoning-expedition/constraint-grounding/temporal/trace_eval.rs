//! Evaluate warehouse LTL on a trace whose last state repeats forever.
//! Supported operators follow Spot's precedence and associativity, tl.pdf §3.1.

use std::env;
use std::io::{self, BufRead, BufWriter, Read, Write};
use std::process::ExitCode;

const MAX_LINE_BYTES: usize = 32_768;
const MAX_FORMULA_TOKENS: usize = 512;
const MAX_TRACE_STATES: usize = 4096;

#[derive(Clone, Copy)]
pub(crate) enum Mode {
    Equivalence,
    OneWay,
}

#[derive(Clone, Copy)]
enum Infix {
    Implies,
    DoubleImplies,
    Or,
    And,
    Until,
}

impl Infix {
    fn parse(token: &str) -> Option<Self> {
        Some(match token {
            "implies" => Self::Implies,
            "double_implies" => Self::DoubleImplies,
            "or" => Self::Or,
            "and" => Self::And,
            "until" => Self::Until,
            _ => return None,
        })
    }

    // A higher minimum binding power on the right gives left association.
    fn binding(self) -> (u8, u8) {
        match self {
            Self::Implies | Self::DoubleImplies => (1, 1),
            Self::Or => (2, 3),
            Self::And => (3, 4),
            Self::Until => (4, 4),
        }
    }

    fn apply(self, left: &mut [bool], right: &[bool], mode: Mode) {
        // Strong until is a least fixed point. At the repeated last state it
        // holds precisely when its right operand holds there.
        let mut later = false;
        for (a, &b) in left.iter_mut().zip(right).rev() {
            *a = match self {
                Self::Implies => !*a || b,
                Self::DoubleImplies => match mode {
                    Mode::Equivalence => *a == b,
                    Mode::OneWay => !*a || b,
                },
                Self::Or => *a || b,
                Self::And => *a && b,
                Self::Until => b || (*a && later),
            };
            later = *a;
        }
    }
}

struct Parser<'a> {
    tokens: std::iter::Peekable<std::vec::IntoIter<&'a str>>,
    trace: &'a [u8],
    mode: Mode,
}

impl Parser<'_> {
    fn expression(&mut self, min_binding: u8) -> io::Result<Vec<bool>> {
        let mut left = self.prefix()?;
        while let Some(op) = self.tokens.peek().and_then(|token| Infix::parse(token)) {
            let (left_binding, right_binding) = op.binding();
            if left_binding < min_binding {
                break;
            }
            self.tokens.next();
            let right = self.expression(right_binding)?;
            op.apply(&mut left, &right, self.mode);
        }
        Ok(left)
    }

    fn prefix(&mut self) -> io::Result<Vec<bool>> {
        let token = self
            .tokens
            .next()
            .ok_or_else(|| invalid("expected an operand"))?;
        let proposition_mask = match token {
            "prop_1" => 1,
            "prop_2" => 2,
            "prop_3" => 4,
            "(" => {
                let expression = self.expression(1)?;
                if self.tokens.next() != Some(")") {
                    return Err(invalid("missing closing parenthesis"));
                }
                return Ok(expression);
            }
            "not" | "next" | "finally" | "globally" => {
                // Each supported prefix operator binds tighter than all infix operators.
                let mut values = self.prefix()?;
                match token {
                    "not" => values.iter_mut().for_each(|value| *value = !*value),
                    "next" => {
                        let last = values[values.len() - 1];
                        values.rotate_left(1);
                        *values.last_mut().expect("nonempty trace") = last;
                    }
                    "finally" | "globally" => {
                        let universal = token == "globally";
                        let mut later = universal;
                        for value in values.iter_mut().rev() {
                            later = if universal {
                                *value && later
                            } else {
                                *value || later
                            };
                            *value = later;
                        }
                    }
                    _ => unreachable!(),
                }
                return Ok(values);
            }
            _ => return Err(invalid(format!("unexpected operand {token:?}"))),
        };
        Ok(self
            .trace
            .iter()
            .map(|state| state & proposition_mask != 0)
            .collect())
    }
}

pub(crate) fn evaluate(formula: &str, trace: &[u8], mode: Mode) -> io::Result<bool> {
    let tokens: Vec<_> = formula
        .split_ascii_whitespace()
        .take(MAX_FORMULA_TOKENS + 1)
        .collect();
    if tokens.len() > MAX_FORMULA_TOKENS {
        return Err(invalid("formula exceeds the token bound"));
    }
    let mut parser = Parser {
        tokens: tokens.into_iter().peekable(),
        trace,
        mode,
    };
    let values = parser.expression(1)?;
    if let Some(token) = parser.tokens.next() {
        return Err(invalid(format!("unexpected trailing token {token:?}")));
    }
    Ok(values[0])
}

fn parse_trace(encoded: &str) -> io::Result<Vec<u8>> {
    let mut states = Vec::new();
    for state in encoded.split(',') {
        if states.len() == MAX_TRACE_STATES {
            return Err(invalid("trace exceeds the state bound"));
        }
        let [mask @ b'0'..=b'7'] = state.as_bytes() else {
            return Err(invalid(
                "each trace state must be one ASCII digit from 0 to 7",
            ));
        };
        states.push(mask - b'0');
    }
    Ok(states)
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn evaluate_row(line: &str, mode: Mode) -> io::Result<(&str, bool)> {
    let mut columns = line.split('\t');
    let (Some(id), Some(formula), Some(trace), None) = (
        columns.next(),
        columns.next(),
        columns.next(),
        columns.next(),
    ) else {
        return Err(invalid("expected ID, formula and trace separated by tabs"));
    };
    if id.is_empty() {
        return Err(invalid("ID must be nonempty"));
    }
    Ok((id, evaluate(formula, &parse_trace(trace)?, mode)?))
}

fn run() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let mode = match args.next().as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("--equivalence") => Mode::Equivalence,
        Some("--one-way") => Mode::OneWay,
        _ => return Err(invalid("expected --equivalence or --one-way")),
    };
    if args.next().is_some() {
        return Err(invalid("unexpected argument"));
    }

    let mut input = io::stdin().lock();
    let mut output = BufWriter::new(io::stdout().lock());
    let mut line = String::new();
    let mut row = 0;
    loop {
        line.clear();
        let width = (&mut input)
            .take(MAX_LINE_BYTES as u64 + 1)
            .read_line(&mut line)?;
        if width == 0 {
            break;
        }
        row += 1;
        if width > MAX_LINE_BYTES {
            return Err(invalid(format!("line {row} exceeds the byte bound")));
        }
        let record = if let Some(record) = line.strip_suffix('\n') {
            record.strip_suffix('\r').unwrap_or(record)
        } else {
            &line
        };
        let (id, value) =
            evaluate_row(record, mode).map_err(|error| invalid(format!("line {row}: {error}")))?;
        writeln!(output, "{id}\t{}", u8::from(value))?;
    }
    output.flush()
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}\nUsage: trace_eval (--equivalence|--one-way) < points.tsv");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds(formula: &str, trace: &[u8]) -> bool {
        evaluate(formula, trace, Mode::Equivalence).unwrap()
    }

    #[test]
    fn spot_precedence_and_right_association() {
        assert!(holds("prop_1 or prop_2 and prop_3", &[1]));
        assert!(holds("prop_1 implies prop_2 implies prop_3", &[0]));
        assert!(!holds("prop_1 double_implies prop_2 implies prop_3", &[4]));
        assert!(holds("prop_1 until prop_2 until prop_3", &[1, 4]));
        assert!(!holds("( prop_1 until prop_2 ) until prop_3", &[1, 4]));
    }

    #[test]
    fn terminal_self_loop() {
        assert!(holds("next next prop_1", &[0, 1]));
        assert!(holds("next prop_1", &[1]));
        assert!(holds("globally finally prop_3", &[0, 4]));
        assert!(!holds("globally finally prop_3", &[4, 0]));
        assert!(holds("prop_1 until prop_2", &[1, 2]));
        assert!(!holds("prop_1 until prop_2", &[1, 1]));
        assert!(!holds("prop_1 until prop_2", &[0, 2]));
    }

    #[test]
    fn implication_modes_and_malformed_fields() {
        let row = "opaque id\tprop_1 double_implies prop_2\t2";
        assert_eq!(
            evaluate_row(row, Mode::Equivalence).unwrap(),
            ("opaque id", false)
        );
        assert_eq!(
            evaluate_row(row, Mode::OneWay).unwrap(),
            ("opaque id", true)
        );
        assert!(evaluate_row("x\tprop_4\t1", Mode::Equivalence).is_err());
        assert!(evaluate_row("x\tprop_1\t1,", Mode::Equivalence).is_err());
        assert!(evaluate_row("x\tprop_1\t8", Mode::Equivalence).is_err());
        assert!(evaluate_row("x\tprop_1\t", Mode::Equivalence).is_err());
    }
}
