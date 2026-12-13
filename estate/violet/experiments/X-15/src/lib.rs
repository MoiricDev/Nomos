use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub vertices: usize,
    pub edges: Vec<[usize; 2]>,
    pub source: usize,
    pub target: usize,
}

impl Graph {
    pub fn validate(&self) -> Result<()> {
        if self.source >= self.vertices || self.target >= self.vertices {
            return Err("marked vertex out of range".into());
        }
        let mut edges = self.edges.clone();
        edges.sort_unstable();
        if edges.iter().flatten().any(|&v| v >= self.vertices) {
            return Err("edge vertex out of range".into());
        }
        if edges.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("duplicate directed edge".into());
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub id: String,
    pub case: Graph,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LabeledGraph {
    pub case: Graph,
    pub reachable: bool,
}

pub type LabeledRoot = [LabeledGraph; 2];

pub fn read_json<T: serde::de::DeserializeOwned>(path: impl AsRef<Path>) -> Result<T> {
    Ok(serde_json::from_reader(BufReader::new(File::open(path)?))?)
}

pub fn write_json(path: impl AsRef<Path>, value: &impl Serialize) -> Result<()> {
    let mut out = new_output(path)?;
    serde_json::to_writer(&mut out, value)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

pub fn new_output(path: impl AsRef<Path>) -> Result<BufWriter<File>> {
    Ok(BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?))
}

/// SplitMix64. Distinct domains use separately seeded streams.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d049bb133111eb);
        mixed ^ (mixed >> 31)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        let bound = limit as u64;
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let number = self.next_u64();
            if number >= threshold {
                return (number % bound) as usize;
            }
        }
    }

    pub fn shuffle<T>(&mut self, values: &mut [T]) {
        for i in (1..values.len()).rev() {
            values.swap(i, self.below(i + 1));
        }
    }

}
