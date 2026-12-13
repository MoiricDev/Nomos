use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct State {
    visible: bool,
    latch: bool,
}

impl State {
    const INITIAL: Self = Self {
        visible: false,
        latch: false,
    };

    fn all() -> impl Iterator<Item = Self> {
        [false, true].into_iter().flat_map(|visible| {
            [false, true]
                .into_iter()
                .map(move |latch| Self { visible, latch })
        })
    }

    fn step(self, action: Action) -> Self {
        match action {
            Action::Arm => Self {
                latch: true,
                ..self
            },
            Action::Clear => Self {
                latch: false,
                ..self
            },
            Action::Pulse => Self {
                visible: self.visible ^ self.latch,
                latch: false,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Action {
    Arm,
    Clear,
    Pulse,
}

impl Action {
    const ALL: [Self; 3] = [Self::Arm, Self::Clear, Self::Pulse];

    fn name(self) -> &'static str {
        match self {
            Self::Arm => "arm",
            Self::Clear => "clear",
            Self::Pulse => "pulse",
        }
    }

    fn from_fixture(word: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|action| action.name() == word)
            .expect("fixture action")
    }
}

fn parse_bit(word: &str) -> bool {
    match word {
        "0" => false,
        "1" => true,
        _ => panic!("invalid fixture bit: {word}"),
    }
}

fn fixture_state(visible: &str, latch: &str) -> State {
    State {
        visible: parse_bit(visible),
        latch: parse_bit(latch),
    }
}

fn fixture_table() -> BTreeMap<(State, Action), (State, bool)> {
    let mut table = BTreeMap::new();
    for row in include_str!("../fixtures/transitions.tsv").lines() {
        let fields: Vec<_> = row.split('\t').collect();
        let [
            visible,
            latch,
            action,
            next_visible,
            next_latch,
            observation,
        ] = fields.as_slice()
        else {
            panic!("invalid transition fixture: {row}");
        };
        let key = (fixture_state(visible, latch), Action::from_fixture(action));
        let expected = (
            fixture_state(next_visible, next_latch),
            parse_bit(observation),
        );
        assert!(
            table.insert(key, expected).is_none(),
            "duplicate fixture {key:?}"
        );
    }
    assert_eq!(table.len(), State::all().count() * Action::ALL.len());
    table
}

fn replay(initial: State, program: &[Action]) -> Vec<State> {
    std::iter::once(initial)
        .chain(program.iter().scan(initial, |state, action| {
            *state = state.step(*action);
            Some(*state)
        }))
        .collect()
}

fn verify_worked_replay(fixture: &str) {
    let mut state = State::INITIAL;
    for row in fixture.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        let [action, visible, latch, observation] = fields.as_slice() else {
            panic!("invalid replay fixture: {row}");
        };
        state = state.step(Action::from_fixture(action));
        assert_eq!(
            (state, state.visible),
            (fixture_state(visible, latch), parse_bit(observation))
        );
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Split {
    Train,
    Development,
    Test,
}

impl Split {
    const ALL: [Self; 3] = [Self::Train, Self::Development, Self::Test];

    fn name(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Development => "development",
            Self::Test => "test",
        }
    }

    fn from_signature(signature: &[bool]) -> Self {
        match signature
            .iter()
            .fold(0, |acc, bit| (acc * 2 + u8::from(*bit)) % 7)
        {
            0 => Self::Test,
            1 => Self::Development,
            _ => Self::Train,
        }
    }
}

fn verify_partition<K: Ord + std::fmt::Debug>(
    keys: impl IntoIterator<Item = (K, Split)>,
) -> Result<usize, String> {
    let mut seen = BTreeMap::new();
    for (key, split) in keys {
        let entry = seen.entry(key);
        if let std::collections::btree_map::Entry::Occupied(previous) = &entry
            && *previous.get() != split
        {
            return Err(format!("key {:?} spans multiple splits", previous.key()));
        }
        entry.or_insert(split);
    }
    Ok(seen.len())
}

fn observation_text(trace: &[State]) -> String {
    trace
        .iter()
        .map(|state| if state.visible { '1' } else { '0' })
        .collect()
}

struct Trace {
    split: Split,
    actions: String,
    states: Vec<State>,
}

struct Audit {
    traces: Vec<Trace>,
    programs: usize,
    groups: usize,
    transitions: usize,
}

fn audit() -> Audit {
    let table = fixture_table();
    verify_worked_replay(include_str!("../fixtures/replay.tsv"));
    verify_worked_replay(include_str!("../terra/replay.tsv"));

    let mut level = vec![Vec::new()];
    let mut traces = Vec::new();
    let mut exact = BTreeSet::new();
    let mut assignments = Vec::new();
    let mut transitions = 0;
    for _ in 1..=3 {
        level = level
            .iter()
            .flat_map(|prefix| {
                Action::ALL.into_iter().map(move |action| {
                    let mut program = prefix.clone();
                    program.push(action);
                    program
                })
            })
            .collect();
        for program in &level {
            let mut worlds = Vec::new();
            let mut signature = Vec::new();
            for initial in State::all() {
                assert!(
                    exact.insert((initial, program.clone())),
                    "duplicate exact trace"
                );
                let replayed = replay(initial, program);
                let mut expected = initial;
                for (action, replayed_state) in program.iter().zip(&replayed[1..]) {
                    let (next, observation) = table[&(expected, *action)];
                    assert_eq!(
                        (*replayed_state, replayed_state.visible),
                        (next, observation)
                    );
                    expected = next;
                    transitions += 1;
                }
                signature.extend(replayed.iter().map(|state| state.visible));
                signature.push(expected.latch);
                worlds.push(replayed);
            }
            let split = Split::from_signature(&signature);
            assignments.push((signature, split));
            let actions = program
                .iter()
                .map(|action| action.name())
                .collect::<Vec<_>>()
                .join(",");
            traces.extend(worlds.into_iter().map(|states| Trace {
                split,
                actions: actions.clone(),
                states,
            }));
        }
    }
    let programs = assignments.len();
    let groups = verify_partition(assignments).expect("program group leakage");
    let payloads = traces.iter().map(|trace| {
        (
            (trace.actions.as_str(), observation_text(&trace.states)),
            trace.split,
        )
    });
    verify_partition(payloads).expect("candidate payload leakage");

    let latched = State {
        latch: true,
        ..State::INITIAL
    };
    assert_eq!(latched.visible, State::INITIAL.visible);
    assert_ne!(
        latched.step(Action::Pulse).visible,
        State::INITIAL.step(Action::Pulse).visible
    );

    Audit {
        traces,
        programs,
        groups,
        transitions,
    }
}

fn emit(directory: &Path, audit: &Audit) -> io::Result<()> {
    fs::create_dir(directory)?;
    let mut evaluator = BufWriter::new(File::create(directory.join("evaluator.tsv"))?);
    writeln!(evaluator, "split\tactions\tstates_visible_latch")?;
    for trace in &audit.traces {
        let states = trace
            .states
            .iter()
            .map(|state| format!("{}{}", u8::from(state.visible), u8::from(state.latch)))
            .collect::<Vec<_>>()
            .join(",");
        writeln!(
            evaluator,
            "{}\t{}\t{states}",
            trace.split.name(),
            trace.actions
        )?;
    }
    evaluator.flush()?;

    for split in Split::ALL {
        let rows = audit
            .traces
            .iter()
            .filter(|trace| trace.split == split)
            .count();
        assert!(rows > 0, "empty {} partition", split.name());
        let payloads: BTreeSet<_> = audit
            .traces
            .iter()
            .filter(|trace| trace.split == split)
            .map(|trace| (&trace.actions, observation_text(&trace.states)))
            .collect();
        let mut candidate = BufWriter::new(File::create(
            directory.join(format!("{}.tsv", split.name())),
        )?);
        writeln!(candidate, "actions\tobservations")?;
        for (actions, observations) in &payloads {
            writeln!(candidate, "{actions}\t{observations}")?;
        }
        candidate.flush()?;
        println!(
            "{}: evaluator_traces={rows} candidate_payloads={}",
            split.name(),
            payloads.len()
        );
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [directory] = args.as_slice() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: violet-latch-audit NEW_OUTPUT_DIR",
        ));
    };
    let audit = audit();
    println!(
        "programs={} equivalent_groups={} traces={} replayed_transitions={}",
        audit.programs,
        audit.groups,
        audit.traces.len(),
        audit.transitions
    );
    emit(Path::new(directory), &audit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustively_replays_all_fixtures_and_generated_cases() {
        let result = audit();
        assert_eq!(
            (result.programs, result.traces.len(), result.transitions),
            (39, 156, 408)
        );
    }

    #[test]
    fn rejects_equivalent_programs_across_splits() {
        let equivalent_programs = [[Action::Arm, Action::Clear], [Action::Clear, Action::Clear]];
        let signatures = equivalent_programs.map(|program| {
            State::all()
                .flat_map(|initial| {
                    let trace = replay(initial, &program);
                    let mut signature: Vec<_> = trace.iter().map(|state| state.visible).collect();
                    signature.push(trace.last().unwrap().latch);
                    signature
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(signatures[0], signatures[1]);
        let [first, second] = signatures;
        assert!(verify_partition([(first, Split::Train), (second, Split::Test)]).is_err());
    }
}
