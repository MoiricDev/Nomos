//! Produce a minimum separating family of room histories for the development formulas.

use std::collections::{BTreeSet, HashSet};
use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::process::ExitCode;

const ROOMS: [&str; 5] = ["outside", "blue", "green", "red", "yellow"];
const MAX_FORMULAS: usize = 16;

#[derive(Debug)]
enum Formula {
    Room(usize),
    Not(Box<Self>),
    Eventually(Box<Self>),
    Always(Box<Self>),
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn parse(tokens: &mut std::str::SplitAsciiWhitespace<'_>) -> io::Result<Formula> {
    let token = tokens
        .next()
        .ok_or_else(|| invalid("truncated prefix formula"))?;
    Ok(match token {
        "!" => Formula::Not(Box::new(parse(tokens)?)),
        "F" => Formula::Eventually(Box::new(parse(tokens)?)),
        "G" => Formula::Always(Box::new(parse(tokens)?)),
        "&" => Formula::And(Box::new(parse(tokens)?), Box::new(parse(tokens)?)),
        "|" => Formula::Or(Box::new(parse(tokens)?), Box::new(parse(tokens)?)),
        room => Formula::Room(
            ROOMS
                .iter()
                .enumerate()
                .skip(1)
                .find(|&(_, name)| *name == room)
                .map(|(index, _)| index)
                .ok_or_else(|| invalid("unknown room"))?,
        ),
    })
}

fn checked(text: &str) -> io::Result<Formula> {
    if text.split_ascii_whitespace().take(129).count() > 128 {
        return Err(invalid("formula is too long"));
    }
    let mut tokens = text.split_ascii_whitespace();
    let formula = parse(&mut tokens)?;
    if tokens.next().is_some() {
        return Err(invalid("trailing prefix tokens"));
    }
    Ok(formula)
}

struct History {
    loop_entry: usize,
    rooms: Vec<usize>,
    truth: u16,
}

fn eval(formula: &Formula, rooms: &[usize], reachable: &[u8], all: u8) -> u8 {
    match formula {
        Formula::Room(room) => rooms.iter().enumerate().fold(0, |bits, (i, present)| {
            bits | (u8::from(room == present) << i)
        }),
        Formula::Not(child) => !eval(child, rooms, reachable, all) & all,
        Formula::And(left, right) => {
            eval(left, rooms, reachable, all) & eval(right, rooms, reachable, all)
        }
        Formula::Or(left, right) => {
            eval(left, rooms, reachable, all) | eval(right, rooms, reachable, all)
        }
        Formula::Eventually(child) | Formula::Always(child) => {
            let values = eval(child, rooms, reachable, all);
            let universal = matches!(formula, Formula::Always(_));
            reachable.iter().enumerate().fold(0, |bits, (i, &visited)| {
                let covered = values & visited;
                let true_here = if universal {
                    covered == visited
                } else {
                    covered != 0
                };
                bits | (u8::from(true_here) << i)
            })
        }
    }
}

fn histories(deck: &[Formula]) -> Vec<History> {
    let mut rows = Vec::new();
    for length in 1_usize..=4 {
        let all = (1_u8 << length) - 1;
        for loop_entry in 0..length {
            // From a listed state the suffix and the repeated cycle are reachable.
            let reachable: Vec<_> = (0..length)
                .map(|i| all & !((1_u8 << i.min(loop_entry)) - 1))
                .collect();
            for mut state in 0..ROOMS.len().pow(length as u32) {
                let mut rooms = vec![0; length];
                for room in rooms.iter_mut().rev() {
                    *room = state % ROOMS.len();
                    state /= ROOMS.len();
                }
                let truth = deck.iter().enumerate().fold(0_u16, |bits, (i, formula)| {
                    bits | (u16::from(eval(formula, &rooms, &reachable, all) & 1) << i)
                });
                rows.push(History {
                    loop_entry,
                    rooms,
                    truth,
                });
            }
        }
    }
    rows
}

fn search(
    uncovered: u128,
    depth: usize,
    by_pair: &[Vec<usize>],
    partitions: &[(usize, u128)],
    impossible: &mut HashSet<(u128, usize)>,
    chosen: &mut Vec<usize>,
) -> bool {
    if uncovered == 0 {
        return true;
    }
    if depth == 0 || impossible.contains(&(uncovered, depth)) {
        return false;
    }
    let pair = (0..by_pair.len())
        .filter(|&index| uncovered & (1 << index) != 0)
        .min_by_key(|&index| by_pair[index].len())
        .expect("an uncovered pair exists");
    for &index in &by_pair[pair] {
        let (history, covers) = partitions[index];
        chosen.push(history);
        if search(
            uncovered & !covers,
            depth - 1,
            by_pair,
            partitions,
            impossible,
            chosen,
        ) {
            return true;
        }
        chosen.pop();
    }
    impossible.insert((uncovered, depth));
    false
}

fn minimum_basis(rows: &[History], n: usize) -> io::Result<(Vec<usize>, usize, usize)> {
    let pairs: Vec<_> = (0..n)
        .flat_map(|a| (a + 1..n).map(move |b| (a, b)))
        .collect();
    let mut partitions = Vec::new();
    let mut seen = BTreeSet::new();
    let mut by_pair = vec![Vec::new(); pairs.len()];
    for (index, row) in rows.iter().enumerate() {
        let covers = pairs.iter().enumerate().fold(0_u128, |bits, (i, &(a, b))| {
            let differs = ((row.truth >> a) ^ (row.truth >> b)) & 1;
            bits | (u128::from(differs) << i)
        });
        // Opposite truth columns separate exactly the same pairs.
        if covers == 0 || !seen.insert(covers) {
            continue;
        }
        for (i, options) in by_pair.iter_mut().enumerate() {
            if covers & (1 << i) != 0 {
                options.push(partitions.len());
            }
        }
        partitions.push((index, covers));
    }
    if by_pair.iter().any(Vec::is_empty) {
        return Err(invalid(
            "the bounded history universe leaves a pair indistinguishable",
        ));
    }
    let lower = usize::BITS as usize - (n - 1).leading_zeros() as usize;
    let uncovered = (1_u128 << pairs.len()) - 1;
    let mut impossible = HashSet::new();
    for depth in lower..n {
        let mut chosen = Vec::new();
        // Any solution must cover the selected uncovered pair. Branching on
        // each possible covering history is complete for the fixed depth.
        if search(
            uncovered,
            depth,
            &by_pair,
            &partitions,
            &mut impossible,
            &mut chosen,
        ) {
            chosen.sort_unstable();
            return Ok((chosen, lower, partitions.len()));
        }
    }
    Err(invalid("separating history search exhausted"))
}

fn output(directory: &Path, name: &str) -> io::Result<BufWriter<File>> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join(name))
        .map(BufWriter::new)
}

fn write_history(
    stream: &mut impl Write,
    index: usize,
    history: &History,
    n: usize,
) -> io::Result<()> {
    let rooms = history
        .rooms
        .iter()
        .map(|&room| ROOMS[room])
        .collect::<Vec<_>>()
        .join(",");
    let bits: String = (0..n)
        .map(|i| {
            if history.truth & (1 << i) == 0 {
                '0'
            } else {
                '1'
            }
        })
        .collect();
    writeln!(stream, "{index}\t{}\t{rooms}\t{bits}", history.loop_entry)
}

fn run(training: &Path, directory: &Path) -> io::Result<()> {
    let mut texts = BTreeSet::new();
    for line in BufReader::new(File::open(training)?).lines() {
        let line = line?;
        let parts: Vec<_> = line.split('\t').collect();
        let [_, _, formula] = parts.as_slice() else {
            return Err(invalid("invalid development row"));
        };
        texts.insert(
            formula
                .split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    let n = texts.len();
    if !(2..=MAX_FORMULAS).contains(&n) {
        return Err(invalid(
            "formula deck count is outside the supported bounds",
        ));
    }
    let deck: Vec<_> = texts
        .iter()
        .map(|item| checked(item))
        .collect::<io::Result<_>>()?;
    let rows = histories(&deck);
    let (basis, lower, partitions) = minimum_basis(&rows, n)?;
    let signatures: Vec<u16> = (0..n)
        .map(|i| {
            basis.iter().enumerate().fold(0, |bits, (j, &index)| {
                bits | (((rows[index].truth >> i) & 1) << j)
            })
        })
        .collect();
    let distance = (0..n)
        .flat_map(|a| {
            let columns = &signatures;
            (a + 1..n).map(move |b| (columns[a] ^ columns[b]).count_ones())
        })
        .min()
        .expect("there are at least two formulas");
    let mut formulas = output(directory, "deck.tsv")?;
    for (i, text) in texts.iter().enumerate() {
        writeln!(formulas, "D{:02}\t{text}", i + 1)?;
    }
    formulas.flush()?;
    let mut universe = output(directory, "universe.tsv")?;
    for (index, history) in rows.iter().enumerate() {
        write_history(&mut universe, index, history, n)?;
    }
    universe.flush()?;
    let mut selected = output(directory, "basis.tsv")?;
    for &index in &basis {
        write_history(&mut selected, index, &rows[index], n)?;
    }
    selected.flush()?;
    let mut proof = output(directory, "proof.json")?;
    writeln!(
        proof,
        concat!(
            "{{\"formulas\":{},\"histories\":{},\"partitions\":{},",
            "\"queries\":{},\"information_lower_bound\":{},\"minimum_distance\":{}}}"
        ),
        n,
        rows.len(),
        partitions,
        basis.len(),
        lower,
        distance
    )?;
    proof.flush()
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let outcome = match args.as_slice() {
        [training, directory] => run(Path::new(training), Path::new(directory)),
        _ => Err(invalid("expected DEVELOPMENT_TSV OUTPUT_DIRECTORY")),
    };
    if let Err(error) = outcome {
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
    fn cycle_can_reach_earlier_visited_states() {
        let rows = histories(&[checked("G F red").unwrap(), checked("F G red").unwrap()]);
        assert!(
            rows.iter()
                .any(|row| row.loop_entry == 0 && row.rooms == [0, 3] && row.truth == 1)
        );
        assert!(
            rows.iter()
                .any(|row| row.loop_entry == 1 && row.rooms == [0, 3] && row.truth == 3)
        );
    }

    #[test]
    fn exact_search_distinguishes_three_classes_in_two_queries() {
        let formulas = ["F red", "F blue", "F green"].map(|item| checked(item).unwrap());
        let (rows, lower, _) = minimum_basis(&histories(&formulas), formulas.len()).unwrap();
        assert_eq!((rows.len(), lower), (2, 2));
    }
}
