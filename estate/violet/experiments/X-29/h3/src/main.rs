use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

use violet_h3_memory::{ActionSpec, Event, Query, STATE_CAP, State};
const REQUEST_CAP: usize = 32 * 1024;
const RETRIEVAL_CAP: usize = 4 * 1024;
const ANSWER_CAP: usize = 8 * 1024;
const RESTORE_ENVELOPE: usize = 512;

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Observe {
        event: Event,
    },
    Query {
        query: Query,
        action: Option<ActionSpec>,
        evidence: Option<Vec<Event>>,
    },
    Snapshot,
    Restore {
        state: State,
    },
}

fn result(value: Result<&str, &str>) -> Value {
    match value {
        Ok(status) => json!({"status":status}),
        Err(reason) => json!({"status":"rejected","reason":reason}),
    }
}

fn respond(state: &mut State, request: Request) -> Value {
    match request {
        Request::Observe { event } => result(state.observe(event)),
        Request::Query {
            query,
            action,
            evidence,
        } => {
            if let Some(evidence) = evidence {
                if serde_json::to_vec(&evidence).unwrap().len() > RETRIEVAL_CAP {
                    return result(Err("retrieval_cap"));
                }
                let mut clamp = State::new(state.arm());
                for event in evidence {
                    match clamp.observe(event) {
                        Ok(_) | Err("invalid_correction") => {}
                        Err(reason) => return result(Err(reason)),
                    }
                }
                clamp.query(query, action)
            } else {
                state.query(query, action)
            }
        }
        Request::Snapshot => json!({"status":"ok","state":state}),
        Request::Restore { state: saved } => result(state.restore(saved)),
    }
}

fn read_request(input: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<Option<bool>> {
    line.clear();
    let mut oversized = false;
    loop {
        let buffer = input.fill_buf()?;
        if buffer.is_empty() {
            return Ok((oversized || !line.is_empty()).then_some(oversized));
        }
        let end = buffer.iter().position(|byte| *byte == b'\n');
        let count = end.unwrap_or(buffer.len());
        if line.len() + count > STATE_CAP + RESTORE_ENVELOPE {
            oversized = true;
        }
        if !oversized {
            line.extend_from_slice(&buffer[..count]);
        }
        input.consume(count + usize::from(end.is_some()));
        if end.is_some() {
            return Ok(Some(oversized));
        }
    }
}

fn main() -> io::Result<()> {
    let argument = std::env::args()
        .nth(1)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected a study arm"))?;
    let arm = serde_json::from_value(json!(argument))
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let mut state = State::new(arm);
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let mut input = io::stdin().lock();
    let mut line = Vec::with_capacity(REQUEST_CAP);
    while let Some(oversized) = read_request(&mut input, &mut line)? {
        let (response, administrative) = if oversized {
            (result(Err("request_cap")), false)
        } else if let Ok(request) = serde_json::from_slice::<Request>(&line) {
            let restore = matches!(request, Request::Restore { .. });
            let administrative = matches!(request, Request::Snapshot | Request::Restore { .. });
            let response = if !restore && line.len() > REQUEST_CAP {
                result(Err("request_cap"))
            } else {
                respond(&mut state, request)
            };
            (response, administrative)
        } else {
            (result(Err("malformed_request")), false)
        };
        let mut encoded = serde_json::to_vec(&response)?;
        if !administrative && encoded.len() > ANSWER_CAP {
            encoded = serde_json::to_vec(&result(Err("answer_cap")))?;
        }
        stdout.write_all(&encoded)?;
        stdout.write_all(b"\n")?;
        stdout.flush()?;
    }
    Ok(())
}
