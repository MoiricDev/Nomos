//! Find the shortest distinguishing warehouse trace, breaking ties lexicographically.

#[allow(dead_code)]
#[path = "trace_eval.rs"]
mod trace_eval;

use std::collections::HashMap;
use std::env;
use std::io::{self, BufRead, BufWriter, Read, Write};
use std::process::ExitCode;
use trace_eval::{Mode, evaluate};

const VALUATIONS: usize = 8;
const MAX_TRACE_LEN: usize = 4;
const MAX_LINE_BYTES: u64 = 32_768;
const MAX_CACHED_QUERIES: usize = 128;

type Witness = (Option<Vec<u8>>, usize);

struct Graph {
    starts: u8,
    terminals: u8,
    edges: [u8; VALUATIONS],
}

struct Search<'a> {
    graph: Graph,
    original: &'a str,
    mutant: &'a str,
    tested: usize,
}

impl Search<'_> {
    fn first_at_length(&mut self, trace: &mut [u8], index: usize, allowed: u8) -> io::Result<bool> {
        let last = index + 1 == trace.len();
        let allowed = if last {
            allowed & self.graph.terminals
        } else {
            allowed
        };
        for valuation in 0..VALUATIONS {
            if allowed & (1 << valuation) == 0 {
                continue;
            }
            trace[index] = valuation as u8;
            if last {
                self.tested += 1;
                let original = evaluate(self.original, trace, Mode::Equivalence)?;
                let mutant = evaluate(self.mutant, trace, Mode::Equivalence)?;
                if original != mutant {
                    return Ok(true);
                }
            } else if self.first_at_length(trace, index + 1, self.graph.edges[valuation])? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn run(mut self) -> io::Result<Witness> {
        // Validate formulas even if the graph has no allowed trace.
        evaluate(self.original, &[0], Mode::Equivalence)
            .map_err(|error| invalid(format!("invalid original formula ({error})")))?;
        evaluate(self.mutant, &[0], Mode::Equivalence)
            .map_err(|error| invalid(format!("invalid mutant formula ({error})")))?;

        let mut buffer = [0; MAX_TRACE_LEN];
        for len in 1..=MAX_TRACE_LEN {
            let trace = &mut buffer[..len];
            if self.first_at_length(trace, 0, self.graph.starts)? {
                return Ok((Some(trace.to_vec()), self.tested));
            }
        }
        Ok((None, self.tested))
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn mask(text: &str) -> io::Result<u8> {
    text.parse::<u8>()
        .ok()
        .filter(|_| text.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or_else(|| {
            invalid(format!(
                "invalid decimal mask {text:?}, expected 0 through 255"
            ))
        })
}

fn parse_row(line: &str) -> io::Result<(&str, Search<'_>)> {
    let fields: Vec<_> = line.splitn(7, '\t').collect();
    let [id, original, mutant, starts, terminals, edges] = fields.as_slice() else {
        return Err(invalid(
            "expected ID, two formulas, start mask, terminal mask and edge masks",
        ));
    };
    if id.is_empty() {
        return Err(invalid("ID must be nonempty"));
    }
    let edges = edges
        .splitn(VALUATIONS + 1, ',')
        .map(mask)
        .collect::<io::Result<Vec<_>>>()?;
    let graph = Graph {
        starts: mask(starts)?,
        terminals: mask(terminals)?,
        edges: edges
            .try_into()
            .map_err(|_| invalid("expected eight edge masks"))?,
    };
    Ok((
        id,
        Search {
            original,
            mutant,
            graph,
            tested: 0,
        },
    ))
}

fn run() -> io::Result<()> {
    if env::args_os().nth(1).is_some() {
        return Err(invalid("unexpected CLI argument"));
    }
    let mut input = io::stdin().lock();
    let mut output = BufWriter::new(io::stdout().lock());
    let mut cache: HashMap<String, Witness> = HashMap::new();
    let mut line = String::new();
    let mut row = 0;
    loop {
        line.clear();
        let width = (&mut input).take(MAX_LINE_BYTES + 1).read_line(&mut line)?;
        if width == 0 {
            break;
        }
        row += 1;
        if width as u64 > MAX_LINE_BYTES {
            return Err(invalid(format!("line {row} exceeds the byte bound")));
        }
        let record = if let Some(record) = line.strip_suffix('\n') {
            record.strip_suffix('\r').unwrap_or(record)
        } else {
            &line
        };
        let result = (|| -> io::Result<_> {
            let (id, search) = parse_row(record)?;
            let params = &record[id.len() + 1..];
            let (witness, count) = if let Some(result) = cache.get(params) {
                result.clone()
            } else {
                let result = search.run()?;
                if cache.len() == MAX_CACHED_QUERIES {
                    cache.clear();
                }
                cache.insert(params.to_owned(), result.clone());
                result
            };
            Ok((id, witness, count))
        })();
        let (id, witness, count) =
            result.map_err(|error| invalid(format!("line {row}: {error}")))?;
        write!(output, "{id}\t")?;
        if let Some(trace) = witness {
            for (index, valuation) in trace.into_iter().enumerate() {
                if index != 0 {
                    write!(output, ",")?;
                }
                write!(output, "{valuation}")?;
            }
        } else {
            write!(output, "-")?;
        }
        writeln!(output, "\t{count}")?;
    }
    output.flush()
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}\nUsage: trace_witness < points.tsv");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortest_witness_wins_before_lexicographic_order() {
        let line = "short\tfinally prop_1 or prop_2\tprop_1 and not prop_1\t5\t7\t2,0,0,0,0,0,0,0";
        let (_, search) = parse_row(line).unwrap();
        assert_eq!(search.run().unwrap(), (Some(vec![2]), 2));
    }

    #[test]
    fn graph_filters_paths_and_ties_are_lexicographic() {
        let line = "ordered\tfinally prop_2\tprop_1 and not prop_1\t9\t6\t6,0,0,4,0,0,0,0";
        let (_, search) = parse_row(line).unwrap();
        assert_eq!(search.run().unwrap(), (Some(vec![0, 2]), 2));

        let line = "none\tprop_1\tprop_2\t1\t4\t2,0,0,0,0,0,0,0";
        let (_, search) = parse_row(line).unwrap();
        assert_eq!(search.run().unwrap(), (None, 0));
    }

    #[test]
    fn exhaustion_counts_each_legal_trace_once() {
        let line = "same\tprop_1\tprop_1\t255\t255\t255,255,255,255,255,255,255,255";
        let (_, search) = parse_row(line).unwrap();
        assert_eq!(search.run().unwrap(), (None, 4680));
    }
}
