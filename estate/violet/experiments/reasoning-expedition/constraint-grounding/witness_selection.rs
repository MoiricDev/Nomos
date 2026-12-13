//! Choose two unlabeled boundaries that separate the most pairs of candidate rules.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead};
use std::process::ExitCode;

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct Boundary {
    scalars: usize,
    offset: usize,
    id: String,
}

fn partition(bits: &str) -> io::Result<u8> {
    let bits = bits.as_bytes();
    if bits.len() != 4 || bits.iter().any(|bit| !matches!(bit, b'0' | b'1')) {
        return Err(invalid("expected four binary predictions"));
    }
    let mut separated = 0;
    let mut index = 0;
    for (left, bit) in bits.iter().enumerate() {
        for other in &bits[left + 1..] {
            if bit != other {
                separated |= 1 << index;
            }
            index += 1;
        }
    }
    Ok(separated)
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn run() -> io::Result<()> {
    let mut groups = BTreeMap::<u8, Boundary>::new();
    let mut ids = BTreeSet::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let columns: Vec<_> = line.split('\t').collect();
        let [id, scalars, offset, predictions] = columns.as_slice() else {
            return Err(invalid("expected ID, scalar count, offset and predictions"));
        };
        if id.len() != 24
            || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !ids.insert(id.to_string())
        {
            return Err(invalid("invalid or duplicate boundary identifier"));
        }
        let scalars = scalars
            .parse::<usize>()
            .map_err(|_| invalid("invalid length"))?;
        let offset = offset
            .parse::<usize>()
            .map_err(|_| invalid("invalid offset"))?;
        if offset == 0 || offset >= scalars {
            return Err(invalid("expected an interior offset"));
        }
        let point = Boundary {
            scalars,
            offset,
            id: id.to_string(),
        };
        let key = partition(predictions)?;
        let first = groups.entry(key).or_insert_with(|| point.clone());
        if point < *first {
            *first = point;
        }
    }

    // Equal partitions separate exactly the same pairs at any other point.
    // The first representative in the registered order is sufficient.
    let values: Vec<_> = groups.into_iter().collect();
    let mut best = None;
    for (index, (a_mask, a)) in values.iter().enumerate() {
        for (b_mask, b) in &values[index + 1..] {
            let separated = (a_mask | b_mask).count_ones();
            let (first, second) = if a < b { (a, b) } else { (b, a) };
            let score = (std::cmp::Reverse(separated), first, second);
            if best.is_none_or(|old| score < old) {
                best = Some(score);
            }
        }
    }
    let Some((std::cmp::Reverse(separated), first, second)) = best else {
        return Err(invalid("fewer than two distinct partitions"));
    };
    println!("{}\t{}\t{}", first.id, second.id, separated);
    Ok(())
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
