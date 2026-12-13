use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use violet_h3_memory::{Arm, Event, STATE_CAP, State};

#[derive(Deserialize)]
#[serde(untagged)]
enum View {
    Flat((u64, String, String, Option<String>, f64)),
    Structured {
        step: u64,
        task: String,
        observation: String,
        previous_action: Option<String>,
        reward: f64,
    },
}

impl View {
    fn unpack(self) -> (u64, String, String, Option<String>, f64) {
        match self {
            Self::Flat(tuple) => tuple,
            Self::Structured {
                step,
                task,
                observation,
                previous_action,
                reward,
            } => (step, task, observation, previous_action, reward),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Request {
    Observe { view: View },
    Snapshot,
    Restore { state: Controller },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Controller {
    memory: State,
    room: Option<String>,
    target_door: Option<String>,
    focused: Option<String>,
    round_trip: bool,
    next_expected: u64,
}

impl Controller {
    fn new(arm: Arm, round_trip: bool) -> Self {
        Self {
            memory: State::new(arm),
            room: None,
            target_door: None,
            focused: None,
            round_trip,
            next_expected: 1,
        }
    }

    fn record(&mut self, step: u64, entity: &str, relation: &str, object: &str) {
        let prior = self.memory.selected(entity, relation, step);
        if prior.as_ref().is_some_and(|event| event.object == object) {
            return;
        }
        let mut proposed = self.memory.clone();
        if proposed
            .observe(Event {
                id: format!("{step}:{entity}:{relation}"),
                observed: step,
                effective: step,
                source: "scienceworld-public-observation".to_owned(),
                entity: entity.to_owned(),
                relation: relation.to_owned(),
                object: object.to_owned(),
                supersedes: prior.map(|event| event.id),
            })
            .is_ok()
        {
            let previous = std::mem::replace(&mut self.memory, proposed);
            if serde_json::to_vec(self).unwrap().len() > STATE_CAP {
                self.memory = previous;
            }
        }
    }

    fn perceive(&mut self, step: u64, text: &str, previous: Option<&str>) {
        let lower = text.to_lowercase();
        if let Some(name) = observed_room(&lower) {
            self.room = Some(name.to_owned());
            self.record(step, name, "location-visited", "yes");
        }
        let Some(room) = self.room.clone() else {
            return;
        };
        for (door, state) in doors(&lower) {
            self.record(step, &room, &format!("door:{door}"), state);
        }
        // The simulator's success string names only "the door". Its
        // referent is uniquely determined only with the previous public command.
        for (command, expected, value) in [
            ("open door to ", "the door is now open.", "open"),
            ("close door to ", "the door is now closed.", "closed"),
        ] {
            if lower.trim().starts_with(expected)
                && let Some(destination) = previous.and_then(|action| action.strip_prefix(command))
            {
                self.record(step, &room, &format!("door:{destination}"), value);
            }
        }
    }

    fn decide(&mut self, view: View) -> Value {
        let (step, task, observation, previous, reward) = view.unpack();
        if step != self.next_expected || step > 50 {
            return json!({"status":"invalid_step"});
        }
        self.next_expected += 1;
        self.perceive(step, &observation, previous.as_deref());
        let action = if self.round_trip {
            self.door_round_trip(step, &observation)
        } else {
            self.task_action(step, &task, &observation, reward)
        };
        json!({"action":action})
    }

    fn door_round_trip(&mut self, step: u64, observation: &str) -> Option<String> {
        let room = self.room.as_deref()?;
        if self.target_door.is_none() {
            self.target_door = doors(&observation.to_lowercase())
                .into_iter()
                .find_map(|(door, state)| (state == "closed").then_some(door));
        }
        let door = self.target_door.as_deref()?;
        let known = self.memory.selected(room, &format!("door:{door}"), step)?;
        match (step, known.object.as_str()) {
            (1, "closed") => Some(format!("open door to {door}")),
            (2, "open") => Some(format!("close door to {door}")),
            (3, "closed") => Some("look around".to_owned()),
            _ => None,
        }
    }

    fn task_action(
        &mut self,
        step: u64,
        task: &str,
        observation: &str,
        reward: f64,
    ) -> Option<String> {
        let lower = observation.to_lowercase();
        let task = task.to_lowercase();
        if task.contains("focus on")
            && let Some(target) = lower.lines().find_map(|line| {
                let label = line
                    .trim()
                    .trim_start_matches("a ")
                    .trim_start_matches("an ");
                let (label, _) = label.split_once(',').unwrap_or((label, ""));
                let wanted_plant = task.contains("a plant")
                    || task.contains("living thing") && !task.contains("non-living");
                (valid_label(label)
                    && label != "air"
                    && ((label.len() >= 4 && task.contains(label))
                        || wanted_plant
                            && ["plant", " tree", " flower"]
                                .iter()
                                .any(|suffix| label.ends_with(suffix))))
                .then(|| label.to_owned())
            })
            && self.focused.as_ref() != Some(&target)
        {
            self.focused = Some(target.clone());
            return Some(format!("focus on {target}"));
        }

        let room = self.room.clone()?;
        let visible = doors(&lower);
        for (destination, _) in visible {
            self.record(step, &room, &format!("route:{destination}"), "known");
        }
        let current_routes = self.memory.events_for(&room, "route:", step);
        for route in current_routes {
            let destination = route.relation.trim_start_matches("route:");
            if self
                .memory
                .selected(destination, "location-visited", step)
                .is_some()
            {
                continue;
            }
            if let Some(door) = self
                .memory
                .selected(&room, &format!("door:{destination}"), step)
            {
                return Some(match door.object.as_str() {
                    "open" => format!("go to {destination}"),
                    _ => format!("open door to {destination}"),
                });
            }
        }
        (!lower.is_empty()).then(|| {
            if reward > 0.0 {
                "inventory".to_owned()
            } else {
                "look around".to_owned()
            }
        })
    }
}

fn observed_room(observation: &str) -> Option<&str> {
    let first = observation.trim().lines().next()?;
    [
        "this room is called the ",
        "this outside location is called the ",
        "you move to the ",
    ]
    .iter()
    .find_map(|prefix| {
        let (name, _) = first.strip_prefix(prefix)?.split_once('.')?;
        valid_label(name).then_some(name)
    })
}

fn valid_label(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 72
        && text
            .chars()
            .all(|ch| ch.is_alphanumeric() || " -'".contains(ch))
}

fn doors(observation: &str) -> Vec<(String, &'static str)> {
    observation
        .lines()
        .filter_map(|line| {
            let line = line.trim().trim_start_matches(['-', '*']).trim();
            let door = line.strip_prefix("a door to the ")?;
            let (label, state) = door.split_once(" (that is ")?;
            if !valid_label(label) {
                return None;
            }
            let state = match state.trim_end_matches('.') {
                "open)" => "open",
                "closed)" => "closed",
                _ => return None,
            };
            Some((label.to_owned(), state))
        })
        .collect()
}

fn main() -> io::Result<()> {
    let arm = serde_json::from_value::<Arm>(json!(std::env::args().nth(1)))
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let round_trip = std::env::args().nth(2).as_deref() == Some("door-round-trip");
    let mut controller = Controller::new(arm, round_trip);
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let request = serde_json::from_str::<Request>(&line?)?;
        let response = match request {
            Request::Observe { view } => controller.decide(view),
            Request::Snapshot => json!({"status":"ok","state":controller}),
            Request::Restore { state } => {
                let mut validated = State::new(arm);
                if state.memory.arm() != arm
                    || state.round_trip != round_trip
                    || serde_json::to_vec(&state)?.len() > STATE_CAP
                    || validated.restore(state.memory.clone()).is_err()
                {
                    json!({"status":"rejected"})
                } else {
                    controller = state;
                    json!({"status":"restored"})
                }
            }
        };
        writeln!(stdout, "{response}")?;
        stdout.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::observed_room;

    #[test]
    fn records_reported_destination_without_a_second_look() {
        assert_eq!(observed_room("you move to the hallway."), Some("hallway"));
        assert_eq!(
            observed_room("this room is called the kitchen. in it, you see:"),
            Some("kitchen")
        );
        assert_eq!(
            observed_room("it's not clear how to get there from here."),
            None
        );
    }
}
