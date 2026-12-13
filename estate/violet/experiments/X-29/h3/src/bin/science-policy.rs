use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeSet;
use std::io::{self, BufRead, Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    step: u32,
    task: String,
    observation: String,
    previous_action: Option<String>,
    reward: f64,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Input {
    Structured(Observation),
    Flat((u32, String, String, Option<String>, f64)),
}

impl Input {
    fn unpack(self) -> Observation {
        match self {
            Self::Structured(observation) => observation,
            Self::Flat((step, task, observation, previous_action, reward)) => Observation {
                step,
                task,
                observation,
                previous_action,
                reward,
            },
        }
    }
}

#[derive(Default)]
struct Policy {
    tried: BTreeSet<(String, String)>,
}

fn room(description: &str) -> Option<String> {
    for line in description.lines() {
        let lower = line.trim().to_lowercase();
        for prefix in [
            "this room is called the ",
            "you are in the ",
            "you are in a ",
        ] {
            if let Some(rest) = lower.strip_prefix(prefix) {
                let label = rest.trim_end_matches(['.', ':']).trim();
                if !label.is_empty() {
                    return Some(label.to_owned());
                }
            }
        }
    }
    None
}

fn clean_label(value: &str) -> Option<String> {
    let value = value.trim().trim_end_matches(['.', ':', ',']);
    (!value.is_empty()
        && value.len() <= 72
        && value
            .chars()
            .all(|ch| ch.is_alphanumeric() || " -'".contains(ch)))
    .then(|| value.to_owned())
}

fn visible_action(description: &str, task: &str) -> Vec<String> {
    let focus = task.to_lowercase().contains("focus on");
    let mut proposals = Vec::new();
    for line in description.lines() {
        let line = line
            .trim()
            .trim_start_matches(['-', '*'])
            .trim()
            .to_lowercase();
        if let Some((_, door)) = line.split_once("door to ") {
            let door = door.trim_start_matches("the ");
            for (suffix, prefix) in [(" is closed", "open door to "), (" is open", "go to ")] {
                if let Some(destination) = door.trim_end_matches('.').strip_suffix(suffix)
                    && let Some(destination) = clean_label(destination)
                {
                    proposals.push(format!("{prefix}{destination}"));
                }
            }
        }
        if focus {
            let target = line
                .trim_start_matches("a ")
                .trim_start_matches("an ")
                .trim_start_matches("the ");
            let target = target.split(',').next().unwrap_or(target);
            if let Some(label) = clean_label(target) {
                let matches_explicit_goal =
                    label.len() >= 4 && task.to_lowercase().contains(&label);
                let plant_goal = task.to_lowercase().contains("living thing")
                    && !task.to_lowercase().contains("non-living");
                let recognizable_plant = [" plant", " tree", " flower"]
                    .iter()
                    .any(|ending| label.ends_with(ending));
                if matches_explicit_goal || (plant_goal && recognizable_plant) {
                    proposals.insert(0, format!("focus on {label}"));
                }
            }
        }
    }
    proposals
}

fn next_actions(observation: &Observation) -> Vec<String> {
    let mut proposals = visible_action(&observation.observation, &observation.task);
    if observation.previous_action.as_deref() != Some("look around") {
        proposals.push("look around".to_owned());
    }
    if observation.step % 2 == 0 || observation.reward > 0.0 {
        proposals.push("inventory".to_owned());
    }
    proposals
}

impl Policy {
    fn choose(&mut self, observation: &Observation) -> String {
        let scene = room(&observation.observation).unwrap_or_default();
        for action in next_actions(observation) {
            if self.tried.insert((scene.clone(), action.clone())) {
                return action;
            }
        }
        "look around".to_owned()
    }
}

fn main() -> io::Result<()> {
    let mode = std::env::args().nth(1).unwrap_or_default();
    if !matches!(mode.as_str(), "direct" | "observation-policy" | "look-only") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unknown policy",
        ));
    }
    let mut policy = Policy::default();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line?;
        let input: Input = serde_json::from_str(&line)?;
        let observation = input.unpack();
        let action = match mode.as_str() {
            "observation-policy" => policy.choose(&observation),
            "direct" => next_actions(&observation)
                .into_iter()
                .next()
                .unwrap_or_else(|| "look around".to_owned()),
            _ => "look around".to_owned(),
        };
        writeln!(stdout, "{}", json!({"action":action}))?;
        stdout.flush()?;
    }
    Ok(())
}
