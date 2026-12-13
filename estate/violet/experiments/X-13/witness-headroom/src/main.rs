use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;

const TRAIN_HASH: &str = "1e71b29118e6f988c60ddd31d5366ecf2a87ae1bb7b19186c45fda823509e68e";
const DEV_HASH: &str = "745a1fa3b51c92b08d3ea3ff8bbaefd5b784b5acd0ea47d387717b58950ec6aa";
const TRAIN_ROWS: usize = 384;
const DEV_ROWS: usize = 48;
const MAX_INPUT_BYTES: u64 = 1024 * 1024;
const PATCHES: usize = 32;
const DOMAIN: i32 = 4;
const SIDE: usize = (2 * DOMAIN + 1) as usize;
const CELLS: usize = SIDE * SIDE;
const CALL_LIMIT: usize = 2;
const SIGN_FIELDS: [usize; 3] = [4, 5, 6];

type Slots = [usize; 4];
type Params = [i32; 9];
type Probes = [[i32; 3]; 6];
type Behavior = [i32; CELLS];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Train {
    id: String,
    p: Params,
    probes: Probes,
    slots: Slots,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Root {
    id: String,
    p: Params,
    probes: Probes,
}

struct Prior {
    predicates: [u64; 4],
    signs: [[[u64; 2]; 2]; 3],
}

impl Prior {
    fn fit(rows: &[Train]) -> Self {
        let mut prior = Self {
            predicates: [1; 4],
            signs: [[[1; 2]; 2]; 3],
        };
        for row in rows {
            prior.predicates[row.slots[0]] += 1;
            for (j, field) in SIGN_FIELDS.into_iter().enumerate() {
                prior.signs[j][usize::from(row.p[field] < 0)][row.slots[j + 1]] += 1;
            }
        }
        prior
    }

    fn weight(&self, p: Params, slots: Slots) -> u64 {
        SIGN_FIELDS
            .into_iter()
            .enumerate()
            .fold(self.predicates[slots[0]], |weight, (j, field)| {
                weight * self.signs[j][usize::from(p[field] < 0)][slots[j + 1]]
            })
    }
}

fn slots(index: usize) -> Slots {
    [index >> 3, (index >> 2) & 1, (index >> 1) & 1, index & 1]
}

fn signed(sign: usize, x: i32, y: i32) -> i32 {
    if sign == 0 { x + y } else { x - y }
}

// Same arithmetic and slot order as X-18 edits' exact grammar reference.
fn evaluate([a, b, c, m, n, k, l, d, e]: Params, slots: Slots, x: i32, y: i32) -> i32 {
    let guard = a * x + b * y - c;
    let base = signed(slots[1], m * x, n * y);
    let left = match slots[0] {
        0 => guard >= 0,
        1 => guard > 0,
        2 => guard <= 0,
        3 => guard < 0,
        _ => unreachable!("validated predicate slot"),
    };
    if left {
        signed(slots[2], base, k * x * y + d)
    } else {
        signed(slots[3], base, l * x * y + e)
    }
}

fn coordinate(index: usize) -> (i32, i32) {
    (
        (index / SIDE) as i32 - DOMAIN,
        (index % SIDE) as i32 - DOMAIN,
    )
}

fn behavior(p: Params, slots: Slots) -> Behavior {
    std::array::from_fn(|index| {
        let (x, y) = coordinate(index);
        evaluate(p, slots, x, y)
    })
}

fn public_fit(p: Params, slots: Slots, probes: &Probes) -> bool {
    probes
        .iter()
        .all(|&[x, y, expected]| evaluate(p, slots, x, y) == expected)
}

fn require(condition: bool, message: impl Into<String>) -> io::Result<()> {
    if condition {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidData, message.into()))
    }
}

fn check_probes(probes: &Probes) -> io::Result<()> {
    require(
        probes
            .iter()
            .all(|&[x, y, _]| (-DOMAIN..=DOMAIN).contains(&x) && (-DOMAIN..=DOMAIN).contains(&y)),
        "public observation outside the finite domain",
    )
}

fn validate(train: &[Train], dev: &[Root]) -> io::Result<()> {
    let mut ids = BTreeSet::new();
    for row in train {
        require(ids.insert(row.id.as_str()), "duplicate train ID")?;
        check_probes(&row.probes)?;
        require(
            row.slots[0] < 4 && row.slots[1..].iter().all(|&slot| slot < 2),
            "training slots outside the grammar",
        )?;
        require(
            public_fit(row.p, row.slots, &row.probes),
            "training slots violate a public observation",
        )?;
    }
    for root in dev {
        require(ids.insert(root.id.as_str()), "duplicate development ID")?;
        check_probes(&root.probes)?;
    }
    Ok(())
}

fn compatible_behaviors(root: &Root, prior: &Prior) -> io::Result<Vec<Behavior>> {
    let all: [Behavior; PATCHES] = std::array::from_fn(|index| behavior(root.p, slots(index)));
    let distinct: BTreeSet<_> = all.iter().collect();
    require(
        distinct.len() == PATCHES,
        format!("root {} has equivalent grammar patches", root.id),
    )?;
    let mut compatible: Vec<_> = (0..PATCHES)
        .filter(|&index| public_fit(root.p, slots(index), &root.probes))
        .collect();
    require(
        !compatible.is_empty(),
        format!("root {} has no public-compatible patch", root.id),
    )?;
    compatible.sort_unstable_by_key(|&index| (Reverse(prior.weight(root.p, slots(index))), index));
    Ok(compatible.into_iter().map(|index| all[index]).collect())
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Reply {
    Proof,
    Witness { x: i32, y: i32, expected: i32 },
}

fn first_reply(proposal: &Behavior, truth: &Behavior) -> Reply {
    for (index, (&actual, &expected)) in proposal.iter().zip(truth).enumerate() {
        if actual != expected {
            let (x, y) = coordinate(index);
            return Reply::Witness { x, y, expected };
        }
    }
    Reply::Proof
}

#[derive(Clone, Copy)]
enum Strategy {
    FixedPrior,
    PriorWitness,
    MinimaxWitness,
    MinimaxVerdictOnly,
}

const STRATEGIES: [Strategy; 4] = [
    Strategy::FixedPrior,
    Strategy::PriorWitness,
    Strategy::MinimaxWitness,
    Strategy::MinimaxVerdictOnly,
];

impl Strategy {
    fn name(self) -> &'static str {
        match self {
            Self::FixedPrior => "fixed_prior",
            Self::PriorWitness => "prior_witness",
            Self::MinimaxWitness => "minimax_witness",
            Self::MinimaxVerdictOnly => "minimax_verdict_only",
        }
    }
}

struct Oracle {
    replies: Vec<Vec<Reply>>,
}

#[derive(Debug, Eq, PartialEq)]
struct Completion {
    selected: usize,
    certified: bool,
    calls: usize,
}

impl Oracle {
    fn new(roster: &[Behavior]) -> Self {
        Self {
            replies: roster
                .iter()
                .map(|proposal| {
                    roster
                        .iter()
                        .map(|truth| first_reply(proposal, truth))
                        .collect()
                })
                .collect(),
        }
    }

    fn minimax(&self, live: &[usize]) -> usize {
        live.iter()
            .copied()
            .min_by_key(|&proposal| {
                let mut groups = BTreeMap::new();
                for &possible_truth in live {
                    *groups
                        .entry(self.replies[proposal][possible_truth])
                        .or_insert(0) += 1;
                }
                (
                    groups.values().copied().max().expect("nonempty roster"),
                    proposal,
                )
            })
            .expect("true patch remains in the roster")
    }

    fn replay(&self, truth: usize, strategy: Strategy) -> Completion {
        if matches!(strategy, Strategy::FixedPrior) {
            return Completion {
                selected: 0,
                certified: false,
                calls: 0,
            };
        }
        let mut live: Vec<_> = (0..self.replies.len()).collect();
        for calls in 1..=CALL_LIMIT {
            let proposal = match strategy {
                Strategy::PriorWitness => live[0],
                Strategy::MinimaxWitness | Strategy::MinimaxVerdictOnly => self.minimax(&live),
                Strategy::FixedPrior => unreachable!("zero-call strategy already returned"),
            };
            let reply = self.replies[proposal][truth];
            if reply == Reply::Proof {
                return Completion {
                    selected: proposal,
                    certified: true,
                    calls,
                };
            }
            if matches!(strategy, Strategy::MinimaxVerdictOnly) {
                live.retain(|&candidate| candidate != proposal);
            } else {
                live.retain(|&candidate| self.replies[proposal][candidate] == reply);
            }
        }
        Completion {
            selected: live[0],
            certified: false,
            calls: CALL_LIMIT,
        }
    }
}

#[derive(Clone, Copy, Default, Serialize)]
struct Outcomes {
    hypotheses: usize,
    selected_truth: usize,
    certified: usize,
}

impl Outcomes {
    fn record(&mut self, choice: &Completion, truth: usize) {
        self.hypotheses += 1;
        self.selected_truth += usize::from(choice.selected == truth);
        self.certified += usize::from(choice.certified);
    }

    fn add(&mut self, other: &Self) {
        self.hypotheses += other.hypotheses;
        self.selected_truth += other.selected_truth;
        self.certified += other.certified;
    }
}

#[derive(Default, Serialize)]
struct Arm {
    totals: Outcomes,
    oracle_calls: usize,
    by_calls: [Outcomes; CALL_LIMIT + 1],
}

impl Arm {
    fn record(&mut self, choice: &Completion, truth: usize) {
        self.totals.record(choice, truth);
        self.oracle_calls += choice.calls;
        self.by_calls[choice.calls].record(choice, truth);
    }

    fn add(&mut self, other: &Self) {
        self.totals.add(&other.totals);
        self.oracle_calls += other.oracle_calls;
        for (totals, source) in self.by_calls.iter_mut().zip(&other.by_calls) {
            totals.add(source);
        }
    }
}

type Arms = BTreeMap<&'static str, Arm>;

#[derive(Serialize)]
struct RootCounts<'a> {
    id: &'a str,
    k: usize,
    arms: Arms,
}

#[derive(Default, Serialize)]
struct Summary {
    roots: usize,
    hypotheses: usize,
    arms: Arms,
}

impl Summary {
    fn add(&mut self, root: &RootCounts<'_>) {
        self.roots += 1;
        self.hypotheses += root.k;
        for (&name, counts) in &root.arms {
            self.arms.entry(name).or_default().add(counts);
        }
    }
}

#[derive(Serialize)]
struct Report<'a> {
    schema: &'static str,
    train_sha256: &'static str,
    dev_sha256: &'static str,
    training_rows: usize,
    development_roots: usize,
    identified_roots: usize,
    call_limit: usize,
    all_ambiguous: Summary,
    by_ambiguity: BTreeMap<usize, Summary>,
    roots: Vec<RootCounts<'a>>,
}

fn screen<'a>(training: &[Train], development: &'a [Root]) -> io::Result<Report<'a>> {
    validate(training, development)?;
    let prior = Prior::fit(training);
    let mut report = Report {
        schema: "x13_witness_headroom_v1",
        train_sha256: TRAIN_HASH,
        dev_sha256: DEV_HASH,
        training_rows: training.len(),
        development_roots: development.len(),
        identified_roots: 0,
        call_limit: CALL_LIMIT,
        all_ambiguous: Summary::default(),
        by_ambiguity: BTreeMap::new(),
        roots: Vec::new(),
    };
    for root in development {
        let roster = compatible_behaviors(root, &prior)?;
        let k = roster.len();
        if k == 1 {
            report.identified_roots += 1;
            continue;
        }
        let oracle = Oracle::new(&roster);
        let mut counts = RootCounts {
            id: &root.id,
            k,
            arms: BTreeMap::new(),
        };
        for strategy in STRATEGIES {
            let mut arm = Arm::default();
            for truth in 0..k {
                arm.record(&oracle.replay(truth, strategy), truth);
            }
            counts.arms.insert(strategy.name(), arm);
        }
        report.all_ambiguous.add(&counts);
        report.by_ambiguity.entry(k).or_default().add(&counts);
        report.roots.push(counts);
    }
    Ok(report)
}

fn load<T: DeserializeOwned>(
    path: &Path,
    label: &str,
    expected_hash: &str,
    expected_rows: usize,
) -> Result<Vec<T>, Box<dyn Error>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    require(
        bytes.len() as u64 <= MAX_INPUT_BYTES,
        format!("{label} input exceeds 1 MiB"),
    )?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    require(
        hash == expected_hash,
        format!("{label} SHA-256 does not match frozen X-18 custody member"),
    )?;
    let mut rows = Vec::new();
    for (index, line) in bytes.as_slice().lines().enumerate() {
        rows.push(serde_json::from_str(&line?).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{label} row {}: {error}", index + 1),
            )
        })?);
    }
    require(
        rows.len() == expected_rows,
        format!("{label} row count outside frozen contract"),
    )?;
    Ok(rows)
}

fn main() -> Result<(), Box<dyn Error>> {
    let paths: Vec<_> = std::env::args_os().skip(1).collect();
    let [train_path, dev_path] = paths.as_slice() else {
        return Err("usage: violet-x13-witness-headroom TRAIN.jsonl DEV.jsonl".into());
    };
    let training = load(Path::new(train_path), "train", TRAIN_HASH, TRAIN_ROWS)?;
    let development = load(Path::new(dev_path), "development", DEV_HASH, DEV_ROWS)?;
    let report = screen(&training, &development)?;
    let mut output = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer_pretty(&mut output, &report)?;
    writeln!(output)?;
    output.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexical_witness_pruning_and_minimax_ties_are_exact() {
        let mut roster = [[0; CELLS]; 4];
        roster[1][0] = 1;
        roster[2][1] = 1;
        roster[3][0] = 1;
        roster[3][1] = 1;
        let oracle = Oracle::new(&roster);
        let live = [0, 1, 2, 3];
        assert_eq!(oracle.minimax(&live), 0);
        assert_eq!(
            first_reply(&roster[0], &roster[3]),
            Reply::Witness {
                x: -4,
                y: -4,
                expected: 1
            },
        );
        assert_eq!(
            first_reply(&roster[0], &roster[2]),
            Reply::Witness {
                x: -4,
                y: -3,
                expected: 1
            },
        );
        assert_eq!(oracle.minimax(&[1, 2, 3]), 1);
        let proved = Completion {
            selected: 2,
            certified: true,
            calls: 2,
        };
        assert_eq!(oracle.replay(2, Strategy::PriorWitness), proved);
        assert_eq!(oracle.replay(2, Strategy::MinimaxWitness), proved);
        assert_eq!(
            oracle.replay(2, Strategy::MinimaxVerdictOnly),
            Completion {
                selected: 2,
                certified: false,
                calls: 2
            },
        );
        assert_eq!(
            oracle.replay(0, Strategy::FixedPrior),
            Completion {
                selected: 0,
                certified: false,
                calls: 0
            },
        );
    }
}
