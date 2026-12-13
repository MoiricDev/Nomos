use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::types::{Arm, Manifest};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Suite {
    Calibration,
    Diagnostics,
    Dev,
    SansIo,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TranscriptTurn {
    pub user: String,
    pub assistant: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Prompt {
    pub user: String,
    #[serde(default)]
    pub transcript: Vec<TranscriptTurn>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Episode {
    pub id: String,
    pub suite: Suite,
    pub stratum: String,
    pub domain: String,
    pub system: String,
    pub turns: Vec<Prompt>,
    #[serde(default)]
    pub wrong_episode: Option<WrongEpisode>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WrongEpisode {
    pub id: String,
    pub turns: Vec<Prompt>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cohort {
    pub episodes: Vec<Episode>,
}

impl Cohort {
    pub fn validate(&self, calibration: bool) -> Result<()> {
        let mut ids = BTreeSet::new();
        let mut counts = BTreeMap::new();
        let mut turns = BTreeMap::new();
        for ep in &self.episodes {
            ensure!(
                identifier(&ep.id) && identifier(&ep.stratum),
                "invalid episode metadata"
            );
            ensure!(ids.insert(&ep.id), "duplicate episode {}", ep.id);
            ensure!(
                matches!(
                    ep.domain.as_str(),
                    "conversation"
                        | "math"
                        | "rust"
                        | "infra"
                        | "debugging"
                        | "bitemporal"
                        | "formal_constraint"
                        | "state_machine"
                ),
                "invalid domain in {}",
                ep.id
            );
            ensure!(
                !ep.system.trim().is_empty() && ep.system.len() <= 8192,
                "invalid system"
            );
            ensure!(
                !ep.turns.is_empty() && ep.turns.len() <= 64,
                "invalid episode length"
            );
            if ep.suite == Suite::SansIo {
                ensure!(
                    ep.turns.len() == 1 && ep.domain == "rust",
                    "invalid SansIO unit"
                );
            }
            if ep.suite == Suite::Dev {
                ensure!(ep.turns.len() >= 2, "Dev requires multi-turn episodes");
            }
            if let Some(donor) = &ep.wrong_episode {
                ensure!(
                    identifier(&donor.id)
                        && donor.id != ep.id
                        && !donor.turns.is_empty()
                        && donor.turns.len() <= 64,
                    "invalid frozen wrong-episode donor"
                );
                validate_turns(&donor.turns)?;
            } else if ep.suite == Suite::Dev {
                anyhow::bail!(
                    "Dev episode {} needs a preregistered wrong-episode donor",
                    ep.id
                );
            }
            validate_turns(&ep.turns)?;
            *counts.entry(ep.suite).or_insert(0usize) += 1;
            *turns.entry(ep.suite).or_insert(0usize) += ep.turns.len();
        }
        if calibration {
            ensure!(
                counts.len() == 1 && turns.get(&Suite::Calibration) >= Some(&8),
                "warm calibration requires at least eight turns"
            );
        } else {
            ensure!(
                counts.get(&Suite::Diagnostics) == Some(&6)
                    && turns.get(&Suite::Diagnostics) == Some(&22)
                    && counts.get(&Suite::Dev) >= Some(&32)
                    && counts.get(&Suite::SansIo) == Some(&48)
                    && !counts.contains_key(&Suite::Calibration),
                "require six diagnostic episodes/22 turns, at least 32 Dev episodes, and 48 SansIO tasks"
            );
        }
        Ok(())
    }

    pub fn disjoint_from(&self, other: &Self) -> Result<()> {
        let ids: BTreeSet<_> = self.episodes.iter().map(|ep| &ep.id).collect();
        let prompts: BTreeSet<_> = self
            .episodes
            .iter()
            .flat_map(|ep| &ep.turns)
            .map(|turn| normalize_prompt(&turn.user))
            .collect();
        for ep in &other.episodes {
            ensure!(
                !ids.contains(&ep.id),
                "episode overlaps calibration: {}",
                ep.id
            );
            for turn in &ep.turns {
                ensure!(
                    !prompts.contains(&normalize_prompt(&turn.user)),
                    "prompt overlaps calibration: {}",
                    ep.id
                );
            }
        }
        Ok(())
    }
}

fn validate_turns(turns: &[Prompt]) -> Result<()> {
    for turn in turns {
        ensure!(
            !turn.user.trim().is_empty() && turn.user.len() <= 8192,
            "invalid prompt"
        );
        ensure!(
            serde_json::to_vec(&turn.transcript)?.len() <= 32768,
            "visible transcript exceeds envelope"
        );
    }
    Ok(())
}

fn normalize_prompt(prompt: &str) -> String {
    prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn turn_request(arm: Arm, ep: &Episode, index: usize, m: &Manifest, wall_ms: u64) -> Value {
    let turn = &ep.turns[index];
    request_for_prompt(arm, ep, turn, index, m, wall_ms)
}

pub fn request_for_prompt(
    arm: Arm,
    ep: &Episode,
    turn: &Prompt,
    index: usize,
    m: &Manifest,
    wall_ms: u64,
) -> Value {
    let mut request = json!({
        "type": "turn",
        "revision": index + 1,
        "domain": ep.domain,
        "system": ep.system,
        "user": turn.user,
        "transcript": turn.transcript,
        "max_tokens": m.tokens,
        "steps": if arm == Arm::K1Search { 1 } else { 32 },
        "seed": m.seed,
        "wall_ms": wall_ms,
        "tool_calls": m.tool_calls,
        "search": arm == Arm::K1Search,
    });
    let component = match arm {
        Arm::Zero | Arm::T1Zero | Arm::T2Zero => Some("zero"),
        Arm::WrongEpisode | Arm::T1WrongEpisode | Arm::T2WrongEpisode => Some("both"),
        Arm::WrongWorkspace => Some("workspace"),
        Arm::WrongTitans => Some("titans"),
        _ => None,
    };
    if let Some(component) = component.filter(|_| index + 1 == ep.turns.len()) {
        request["ablation"] = if arm.wrong_episode() {
            json!({"component":component,"source":"wrong"})
        } else {
            json!({"component":component})
        };
    }
    request
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
