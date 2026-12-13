use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{self, BufRead, Write};
use violet_h3_memory::{Arm, Event, State as Bindings};

const STATE_CAP: usize = 32 * 1024;
const EVIDENCE_CAP: usize = 4 * 1024;

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    session: usize,
    turn: usize,
    timestamp: String,
    role: String,
    source_id: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Structured(Turn),
    Flat((usize, usize, String, String, String, String)),
}

impl Entry {
    fn unpack(self) -> Turn {
        match self {
            Self::Structured(turn) => turn,
            Self::Flat((session, turn, timestamp, role, source_id, content)) => Turn {
                session,
                turn,
                timestamp,
                role,
                source_id,
                content,
            },
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct State {
    next_page: usize,
    turns: Vec<Turn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bindings: Option<Bindings>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Ingest { page: usize, records: Vec<Entry> },
    Snapshot,
    Restore { state: State },
    Query { question: String },
}

fn words(text: &str) -> BTreeSet<String> {
    const STOP: [&str; 24] = [
        "about", "after", "also", "been", "could", "did", "does", "from", "have", "into", "just",
        "last", "like", "many", "more", "most", "said", "that", "them", "then", "they", "this",
        "what", "when",
    ];
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter_map(|word| {
            let word = word.to_lowercase();
            (word.len() >= 3 && !STOP.contains(&word.as_str())).then_some(word)
        })
        .collect()
}

fn state_size(state: &State) -> usize {
    serde_json::to_vec(state).unwrap().len()
}

fn proposition(text: &str) -> Option<(&'static str, &str)> {
    let lower = text.to_ascii_lowercase();
    for (phrase, slot) in [
        ("i now live in ", "residence"),
        ("i moved to ", "residence"),
        ("i live in ", "residence"),
        ("my favorite color is ", "favorite-color"),
        ("my favorite food is ", "favorite-food"),
        ("my name is ", "name"),
    ] {
        let normalized = lower.strip_prefix("actually, ").unwrap_or(&lower);
        if let Some(rest) = normalized.strip_prefix(phrase) {
            let raw = &text[text.len() - rest.len()..];
            if !raw.is_empty()
                && raw.len() <= 96
                && !rest.contains(" but ")
                && !rest.contains(" and ")
                && raw
                    .chars()
                    .all(|c| c.is_alphanumeric() || " -'".contains(c))
            {
                return Some((slot, raw));
            }
        }
    }
    None
}

fn update_bindings(bindings: &mut Bindings, turn: &Turn) -> usize {
    if turn.role != "user" {
        return 0;
    }
    let at = (turn.session as u64) * 1_000_000 + (turn.turn as u64) * 1_000;
    let mut accepted = 0;
    for (ordinal, sentence) in turn.content.split(['.', '!', '\n']).enumerate() {
        let time = at + ordinal as u64;
        let sentence = sentence.trim();
        let lower = sentence.to_ascii_lowercase();
        let binding = proposition(sentence).or_else(|| {
            let old = lower.strip_prefix("i no longer live in ")?;
            let prior = bindings.selected("user", "residence", time)?;
            prior
                .object
                .eq_ignore_ascii_case(old)
                .then_some(("residence", "[unknown]"))
        });
        if let Some((slot, value)) = binding {
            let prior = bindings.selected("user", slot, time);
            if prior.as_ref().is_some_and(|event| event.object == value) {
                continue;
            }
            let update = Event {
                id: format!("{}:{ordinal}", turn.source_id),
                observed: time,
                effective: time,
                source: "user-conversation".to_owned(),
                entity: "user".to_owned(),
                relation: slot.to_owned(),
                object: value.to_owned(),
                supersedes: prior.map(|event| event.id),
            };
            if bindings.observe(update).is_ok() {
                accepted += 1;
            }
        }
    }
    accepted
}

fn slot(question: &str) -> Option<&'static str> {
    let question = question.trim().trim_end_matches('?').to_ascii_lowercase();
    match question.as_str() {
        "where do i live" | "where do i currently live" | "where do i live now" => {
            Some("residence")
        }
        "what is my favorite color" | "what's my favorite color" => Some("favorite-color"),
        "what is my favorite food" | "what's my favorite food" => Some("favorite-food"),
        "what is my name" | "what's my name" => Some("name"),
        _ => None,
    }
}

fn ingest(state: &mut State, page: usize, records: Vec<Entry>, state_cap: usize) -> Value {
    if page != state.next_page || records.is_empty() {
        return json!({"status":"invalid_page"});
    }
    let mut proposed = state.clone();
    let mut binding_updates = 0;
    for record in records {
        let turn = record.unpack();
        if let Some(previous) = proposed.turns.last()
            && (turn.session, turn.turn) <= (previous.session, previous.turn)
        {
            return json!({"status":"invalid_order"});
        }
        if let Some(memory) = proposed.bindings.as_mut() {
            binding_updates += update_bindings(memory, &turn);
        }
        proposed.turns.push(turn);
    }
    proposed.next_page += 1;
    while state_size(&proposed) > state_cap && !proposed.turns.is_empty() {
        proposed.turns.remove(0);
    }
    if state_size(&proposed) > state_cap {
        return json!({"status":"state_cap"});
    }
    *state = proposed;
    json!({"status":"ingested","next_page":state.next_page,"retained_turns":state.turns.len(),
           "binding_updates":binding_updates})
}

fn answer(state: &State, question: &str, lexical: bool) -> Value {
    if let Some(bindings) = &state.bindings
        && let Some(relation) = slot(question)
        && let Some(grounded) = bindings.selected("user", relation, u64::MAX)
    {
        let answer = if grounded.object == "[unknown]" {
            "I do not know."
        } else {
            &grounded.object
        };
        let source = grounded.id.split(':').next().unwrap_or(&grounded.id);
        return json!({"status":"answered","hypothesis":answer,"evidence_ids":[source],"grounded_slot":relation});
    }
    let keywords = words(question);
    let best = state
        .turns
        .iter()
        .filter(|turn| !turn.content.is_empty())
        .filter_map(|turn| {
            let best_line = turn
                .content
                .split_inclusive(['.', '?', '!', '\n'])
                .map(str::trim)
                .filter(|line| {
                    !line.is_empty()
                        && serde_json::to_vec(line).unwrap().len() <= EVIDENCE_CAP - 128
                })
                .map(|line| (keywords.intersection(&words(line)).count(), line))
                .max_by_key(|(overlap, _)| *overlap)?;
            (best_line.0 > 0 || !lexical).then_some((turn, best_line))
        })
        .max_by_key(|(turn, (overlap, _))| {
            (if lexical { *overlap } else { 0 }, turn.session, turn.turn)
        });
    if let Some((turn, (_, excerpt))) = best {
        json!({"status":"answered","hypothesis":excerpt,"evidence_ids":[turn.source_id]})
    } else {
        json!({"status":"answered","hypothesis":"I do not know.","evidence_ids":[]})
    }
}

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    let state_cap = match args.next().as_deref() {
        None => STATE_CAP,
        Some("inline-state-4096") if args.next().is_none() => 4096,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid state cap",
            ));
        }
    };
    let arm = match mode.as_str() {
        "recent" | "lexical" => None,
        _ => Some(
            serde_json::from_value::<Arm>(json!(mode))
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?,
        ),
    };
    let lexical = mode != "recent";
    let mut state = State {
        next_page: 0,
        turns: Vec::new(),
        bindings: arm.map(Bindings::new),
    };
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line?;
        let request = serde_json::from_str(&line)?;
        let response = match request {
            Request::Ingest { page, records } => ingest(&mut state, page, records, state_cap),
            Request::Snapshot => json!({"status":"ok","state":state}),
            Request::Restore { state: saved }
                if state_size(&saved) <= state_cap
                    && saved.bindings.as_ref().map(Bindings::arm) == arm =>
            {
                state = saved;
                json!({"status":"restored"})
            }
            Request::Restore { .. } => json!({"status":"state_cap"}),
            Request::Query { question } => answer(&state, &question, lexical),
        };
        writeln!(stdout, "{response}")?;
        stdout.flush()?;
    }
    Ok(())
}
