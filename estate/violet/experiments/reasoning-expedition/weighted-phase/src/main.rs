mod solvers;

use std::error::Error;
use std::fs;
use std::time::{Duration, Instant};

pub struct Graph {
    pub n: usize,
    pub edges: Vec<(usize, usize, i32)>,
    pub neighbors: Vec<Vec<(usize, i32)>>,
}

impl Graph {
    fn read(input: &str) -> Result<Self, Box<dyn Error>> {
        let mut fields = input.split_ascii_whitespace();
        let n = parse(&mut fields)?;
        let edge_count = parse(&mut fields)?;
        if !(2..=100).contains(&n) || edge_count > n * (n - 1) / 2 {
            return Err("invalid RUDY graph size".into());
        }
        let mut edges = Vec::with_capacity(edge_count);
        let mut neighbors = vec![Vec::new(); n];
        let mut seen = vec![vec![false; n]; n];
        for _ in 0..edge_count {
            let u = parse(&mut fields)?;
            let v = parse(&mut fields)?;
            let weight: i32 = fields.next().ok_or("missing edge weight")?.parse()?;
            if !(1..=n).contains(&u)
                || !(1..=n).contains(&v)
                || u == v
                || !(-1..=1).contains(&weight)
            {
                return Err("invalid RUDY edge".into());
            }
            let (u, v) = (u.min(v) - 1, u.max(v) - 1);
            if std::mem::replace(&mut seen[u][v], true) {
                return Err("duplicate RUDY edge".into());
            }
            if weight != 0 {
                edges.push((u, v, weight));
                neighbors[u].push((v, weight));
                neighbors[v].push((u, weight));
            }
        }
        if fields.next().is_some() {
            return Err("unexpected trailing RUDY fields".into());
        }
        Ok(Self {
            n,
            edges,
            neighbors,
        })
    }

    pub fn score(&self, bits: &[u8]) -> i32 {
        self.edges
            .iter()
            .filter(|&&(u, v, _)| bits[u] != bits[v])
            .map(|&(_, _, weight)| weight)
            .sum()
    }
}

fn parse(fields: &mut std::str::SplitAsciiWhitespace<'_>) -> Result<usize, Box<dyn Error>> {
    Ok(fields.next().ok_or("incomplete RUDY graph")?.parse()?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [path, arm, variant, seed, budget, cap] = args.as_slice() else {
        return Err("use GRAPH ARM VARIANT SEED BUDGET_NS STEP_CAP".into());
    };
    let method = solvers::ARMS
        .iter()
        .position(|&name| name == arm)
        .ok_or("unknown method")?;
    let variant: usize = variant.parse()?;
    let budget: u64 = budget.parse()?;
    let cap: u64 = cap.parse()?;
    if variant >= 3 || !(1..=4_000_000_000).contains(&budget) || cap == 0 {
        return Err("invalid configuration or budget".into());
    }
    let graph = Graph::read(&fs::read_to_string(path)?)?;
    let outcome = solvers::solve(
        &graph,
        method,
        variant,
        seed.parse()?,
        start + Duration::from_nanos(budget),
        cap,
    );
    if outcome.assignment.len() != graph.n
        || !outcome.assignment.iter().all(|bit| *bit <= 1)
        || outcome.steps > cap
        || outcome.score != graph.score(&outcome.assignment)
    {
        return Err("invalid cut witness".into());
    }
    println!(
        "{{\"assignment\":{:?},\"score\":{},\"steps\":{},\"elapsed_ns\":{}}}",
        outcome.assignment,
        outcome.score,
        outcome.steps,
        start.elapsed().as_nanos(),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_original_signed_edges_and_validates_zero_edges() {
        let graph = Graph::read("3 3\n1 2 1\n3 1 -1\n2 3 0\n").unwrap();
        assert_eq!(graph.score(&[0, 1, 0]), 1);
        assert_eq!(graph.score(&[0, 0, 1]), -1);
        assert_eq!(graph.score(&[0, 1, 1]), 0);
        assert!(Graph::read("3 2\n1 3 0\n3 1 -1\n").is_err());
        assert!(Graph::read("3 1\n1 2 1\n2 3 0\n").is_err());
    }
}
