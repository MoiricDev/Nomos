use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::time::Instant;

mod model;
use model::{Model, PARAMETERS};

const FEATURES: usize = 196;
const ROW: usize = 1 + 4 + FEATURES;
const CLASSES: usize = 10;
const EPISODES: usize = 5;
const PRESENT: usize = 2048;
const BUDGET: usize = 400;
const HEADER: usize = 18;
const TEST: usize = 10_000;
const MAGIC: &[u8; 8] = b"VIOLET08";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^ (value >> 31)
    }

    fn pick(&mut self, size: usize) -> usize {
        let bound = size as u64;
        let limit = bound.wrapping_neg() % bound;
        loop {
            let val = self.next();
            if val >= limit {
                return (val % bound) as usize;
            }
        }
    }

    fn shuffle<T>(&mut self, rows: &mut [T]) {
        for i in (1..rows.len()).rev() {
            rows.swap(i, self.pick(i + 1));
        }
    }
}

#[derive(Clone)]
struct Record {
    label: u8,
    id: u32,
    image: [u8; FEATURES],
}

impl Record {
    fn decode(data: &[u8]) -> Self {
        Self {
            label: data[0],
            id: u32::from_le_bytes(data[1..5].try_into().unwrap()),
            image: data[5..].try_into().unwrap(),
        }
    }

    fn encode(&self, data: &mut Vec<u8>) {
        data.push(self.label);
        data.extend_from_slice(&self.id.to_le_bytes());
        data.extend_from_slice(&self.image);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Memory {
    None = 0,
    Fifo = 1,
    Reservoir = 2,
    Balanced = 3,
}

impl TryFrom<u8> for Memory {
    type Error = &'static str;
    fn try_from(value: u8) -> std::result::Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Fifo),
            2 => Ok(Self::Reservoir),
            3 => Ok(Self::Balanced),
            _ => Err("unknown replay policy"),
        }
    }
}

struct Checkpoint {
    seed: u64,
    episode: usize,
    policy: Memory,
    model: Model,
    buffer: Vec<Record>,
}

impl Checkpoint {
    fn read() -> Result<Self> {
        let mut data = Vec::new();
        std::fs::File::open("/previous")?
            .take((HEADER + PARAMETERS * 4 + BUDGET * ROW + 1) as u64)
            .read_to_end(&mut data)?;
        let cutoff = HEADER + PARAMETERS * 4;
        if data.len() < cutoff
            || data.len() > cutoff + BUDGET * ROW
            || !(data.len() - cutoff).is_multiple_of(ROW)
            || &data[..8] != MAGIC
        {
            return Err("invalid checkpoint size or magic".into());
        }
        let seed = u64::from_le_bytes(data[8..16].try_into().unwrap());
        let episode = usize::from(data[16]);
        let policy = Memory::try_from(data[17])?;
        let weights: Vec<_> = data[HEADER..cutoff]
            .chunks_exact(4)
            .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
            .collect();
        if !(1..=EPISODES).contains(&episode) || weights.iter().any(|w| !w.is_finite()) {
            return Err("invalid checkpoint weights or episode".into());
        }
        let buffer: Vec<_> = data[cutoff..]
            .chunks_exact(ROW)
            .map(Record::decode)
            .collect();
        let expected = if policy == Memory::None { 0 } else { BUDGET };
        if buffer.len() != expected
            || buffer
                .iter()
                .any(|record| usize::from(record.label) >= 2 * episode)
            || buffer.iter().map(|r| r.id).collect::<BTreeSet<_>>().len() != buffer.len()
        {
            return Err("invalid checkpoint examples".into());
        }
        Ok(Self {
            seed,
            episode,
            policy,
            model: Model::from_flat(weights),
            buffer,
        })
    }

    fn seal(&self) -> Result<()> {
        let mut data = Vec::with_capacity(HEADER + PARAMETERS * 4 + self.buffer.len() * ROW);
        data.extend_from_slice(MAGIC);
        data.extend_from_slice(&self.seed.to_le_bytes());
        data.push(self.episode as u8);
        data.push(self.policy as u8);
        for &weight in self.model.input.iter().chain(&self.model.output) {
            if !weight.is_finite() {
                return Err("nonfinite updated parameters".into());
            }
            data.extend_from_slice(&weight.to_le_bytes());
        }
        for row in &self.buffer {
            row.encode(&mut data);
        }
        std::io::stdout().lock().write_all(&data)?;
        Ok(())
    }
}

fn store(
    memory: Vec<Record>,
    current: Vec<Record>,
    episode: usize,
    policy: Memory,
    random: &mut Random,
) -> Vec<Record> {
    match policy {
        Memory::None => Vec::new(),
        Memory::Fifo => current.into_iter().skip(PRESENT - BUDGET).collect(),
        Memory::Reservoir => {
            let mut memory = memory;
            for (index, record) in current.into_iter().enumerate() {
                if memory.len() < BUDGET {
                    memory.push(record);
                } else {
                    let slot = random.pick((episode - 1) * PRESENT + index + 1);
                    if slot < BUDGET {
                        memory[slot] = record;
                    }
                }
            }
            memory
        }
        Memory::Balanced => {
            let classes = episode * 2;
            let mut buckets: Vec<Vec<Record>> = (0..classes).map(|_| Vec::new()).collect();
            for record in memory.into_iter().chain(current) {
                buckets[usize::from(record.label)].push(record);
            }
            for (label, bucket) in buckets.iter_mut().enumerate() {
                random.shuffle(bucket);
                bucket.truncate(BUDGET / classes + usize::from(label < BUDGET % classes));
            }
            buckets.into_iter().flatten().collect()
        }
    }
}

fn fit(seed: u64, episode: usize, policy: Memory) -> Result<()> {
    if !(1..=EPISODES).contains(&episode) {
        return Err("invalid episode".into());
    }
    let started = Instant::now();
    let mut checkpoint = if episode == 1 {
        Checkpoint {
            seed,
            episode: 0,
            policy,
            model: Model::new(&mut Random(seed ^ 0x7388_1005_ff47_6dcc)),
            buffer: Vec::new(),
        }
    } else {
        Checkpoint::read()?
    };
    if checkpoint.seed != seed || checkpoint.policy != policy || checkpoint.episode + 1 != episode {
        return Err("checkpoint lineage does not match the requested update".into());
    }
    let raw = stdin_exact(PRESENT * ROW)?;
    let current: Vec<_> = raw.chunks_exact(ROW).map(Record::decode).collect();
    let low_label = (episode - 1) * 2;
    if current
        .iter()
        .filter(|r| usize::from(r.label) == low_label)
        .count()
        != PRESENT / 2
        || current
            .iter()
            .filter(|r| usize::from(r.label) == low_label + 1)
            .count()
            != PRESENT / 2
        || current.iter().map(|r| r.id).collect::<BTreeSet<_>>().len() != current.len()
    {
        return Err("episode labels or IDs differ from projection".into());
    }
    let stage = (episode as u64) << 32;
    let mut order_random = Random(seed ^ stage ^ 0xc528_bda5_35da_938b);
    let mut replay_random = Random(seed ^ stage ^ 0x483e_f8a5_b521_f349);
    let mut retain_random = Random(seed ^ stage ^ 0x2772_318a_0367_38f4);
    let replay_source = if checkpoint.buffer.is_empty() {
        &current
    } else {
        &checkpoint.buffer
    };
    let mut drawn_by_label = [0usize; CLASSES];
    let mut order: Vec<_> = (0..PRESENT).collect();
    for _ in 0..2 {
        order_random.shuffle(&mut order);
        for chunk in order.chunks_exact(32) {
            let mut batch: Vec<_> = chunk.iter().map(|&index| &current[index]).collect();
            for _ in 0..32 {
                let draw = &replay_source[replay_random.pick(replay_source.len())];
                batch.push(draw);
                drawn_by_label[usize::from(draw.label)] += 1;
            }
            checkpoint.model.step(&batch);
        }
    }
    checkpoint.buffer = store(
        checkpoint.buffer,
        current,
        episode,
        policy,
        &mut retain_random,
    );
    checkpoint.episode = episode;
    checkpoint.seal()?;
    eprintln!(
        "{{\"updates\":128,\"supplemental_draws\":{:?},\"fit_and_seal_ns\":{}}}",
        drawn_by_label,
        started.elapsed().as_nanos()
    );
    Ok(())
}

fn stdin_exact(expected: usize) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(expected);
    std::io::stdin()
        .lock()
        .take(expected as u64 + 1)
        .read_to_end(&mut data)?;
    if data.len() != expected {
        return Err("projection byte length mismatch".into());
    }
    Ok(data)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode, seed, episode, policy] if mode == "fit" => fit(
            seed.parse()?,
            episode.parse()?,
            Memory::try_from(policy.parse::<u8>()?)?,
        ),
        [mode] if mode == "predict" => {
            let checkpoint = Checkpoint::read()?;
            let data = stdin_exact(TEST * FEATURES)?;
            let predictions: Vec<_> = data
                .chunks_exact(FEATURES)
                .map(|pixels| checkpoint.model.predict(pixels))
                .collect();
            std::io::stdout().lock().write_all(&predictions)?;
            Ok(())
        }
        _ => Err("usage: violet-x08-replay fit SEED EPISODE POLICY | predict".into()),
    }
}
