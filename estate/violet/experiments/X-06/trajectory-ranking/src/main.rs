use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufWriter};
use std::time::Instant;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mechanism {
    Reservoir,
    Escrow,
    Rotor,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct State {
    visible: i16,
    hidden: i16,
}

impl Mechanism {
    fn hidden_states(self) -> std::ops::Range<i16> {
        0..match self {
            Self::Reservoir => 2,
            Self::Escrow | Self::Rotor => 3,
        }
    }

    // Action indices are in the declared order in the X-02 worlds fixture.
    fn step(self, cap: i16, shifted: bool, state: State, action: u8) -> State {
        let State { visible, hidden } = state;
        let (visible, hidden) = match (self, action) {
            (Self::Reservoir, 0 | 1) => {
                let delta = if action == 0 {
                    1
                } else {
                    -1 - i16::from(shifted)
                };
                ((visible + delta * (1 - 2 * hidden)).clamp(0, cap), hidden)
            }
            (Self::Reservoir, 2) => (visible, 1 - hidden),
            (Self::Escrow, 0) => (visible, (hidden + 1).min(2)),
            (Self::Escrow, 1) if shifted && visible + hidden > cap => (visible, hidden),
            (Self::Escrow, 1) => ((visible + hidden).min(cap), 0),
            (Self::Escrow, 2) => (visible, 0),
            (Self::Rotor, 0) => {
                let speed = (hidden + 1) % 3;
                let travel = if shifted { hidden } else { speed };
                ((visible + travel) % (cap + 1), speed)
            }
            (Self::Rotor, 1) => (visible, 0),
            (Self::Rotor, 2) => ((visible + hidden) % (cap + 1), hidden),
            _ => unreachable!("actions were checked"),
        };
        State { visible, hidden }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Path {
    actions: [u8; 3],
    seen: [i16; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    id: String,
    mechanism: Mechanism,
    capacity: i16,
    prefix: Path,
    start: i16,
    goal: i16,
    proposals: Vec<Path>,
}

impl Query {
    fn valid(&self) -> bool {
        [3, 5, 7].contains(&self.capacity)
            && (0..=self.capacity).contains(&self.start)
            && (0..=self.capacity).contains(&self.goal)
            && (1..=32).contains(&self.proposals.len())
            && std::iter::once(&self.prefix)
                .chain(&self.proposals)
                .all(|path| {
                    path.actions.iter().all(|&action| action <= 2)
                        && path
                            .seen
                            .iter()
                            .all(|level| (0..=self.capacity).contains(level))
                })
    }

    fn trace(&self, shifted: bool, mut state: State, path: &Path) -> Option<State> {
        for (action, seen) in path.actions.into_iter().zip(path.seen) {
            state = self.mechanism.step(self.capacity, shifted, state, action);
            if state.visible != seen {
                return None;
            }
        }
        Some(state)
    }

    fn score(self) -> Grade {
        let start = Instant::now();
        let mut support = Vec::new();
        for shifted in [false, true] {
            for hidden in self.mechanism.hidden_states() {
                let initial = State {
                    visible: self.start,
                    hidden,
                };
                if let Some(state) = self.trace(shifted, initial, &self.prefix) {
                    support.push((shifted, state));
                }
            }
        }
        let counts: Vec<usize> = self
            .proposals
            .iter()
            .map(|path| {
                if path.seen[2] != self.goal {
                    return 0;
                }
                support
                    .iter()
                    .filter(|&&(shifted, start)| self.trace(shifted, start, path).is_some())
                    .count()
            })
            .collect();
        Grade {
            id: self.id,
            support: support.len(),
            counts,
            elapsed_ns: start.elapsed().as_nanos() as u64,
        }
    }
}

#[derive(Serialize)]
struct Grade {
    id: String,
    support: usize,
    counts: Vec<usize>,
    elapsed_ns: u64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.len() > 4096 {
            return Err("oversized trajectory fixture".into());
        }
        let proposal: Query = serde_json::from_str(&line)?;
        if !proposal.valid() {
            return Err("invalid trajectory fixture".into());
        }
        serde_json::to_writer(&mut out, &proposal.score())?;
        out.write_all(b"\n")?;
    }
    out.flush()?;
    Ok(())
}
