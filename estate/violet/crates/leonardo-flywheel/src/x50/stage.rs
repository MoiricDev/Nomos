use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use super::cohort::{Cohort, Episode, Prompt, Suite, TranscriptTurn, WrongEpisode};
use super::types::{candidate_path, publish, read, verify_sha};

const CHAT_SHA: &str = "acbb0d881a207a7245493bb1fc01a3b1ab06071d1e0952d6e9f4131741fadebf";
const SANSIO_SHA: &str = "845958b7698383ccced4fa852181b9b6801a2cd34c7284834e195d69ecacb421";
const SYSTEM: &str = "Answer the current question using the conversation and any registered checks. Ask for a missing premise before claiming a result.";

#[derive(Deserialize)]
struct ChatExport {
    default_system_prompt: String,
    scenarios: Vec<ChatScenario>,
}

#[derive(Deserialize)]
struct ChatScenario {
    id: String,
    domain: String,
    turns: Vec<String>,
}

#[derive(Deserialize)]
struct SansIoExport {
    cases: Vec<SansIoCase>,
    system_prompts: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct SansIoCase {
    cluster_id: String,
    domain: String,
    user_prompt: String,
}

pub fn stage(chat: &Path, sansio: &Path, out: &Path, calibration_out: &Path) -> Result<()> {
    candidate_path(chat)?;
    candidate_path(sansio)?;
    verify_sha(chat, CHAT_SHA)?;
    verify_sha(sansio, SANSIO_SHA)?;
    let chat: ChatExport = read(chat)?;
    let sansio: SansIoExport = read(sansio)?;
    let mut episodes = Vec::new();
    for s in chat.scenarios {
        episodes.push(Episode {
            id: s.id,
            suite: Suite::Diagnostics,
            stratum: s.domain.clone(),
            domain: s.domain,
            system: chat.default_system_prompt.clone(),
            turns: prompts(s.turns),
            wrong_episode: None,
        });
    }
    for (i, case) in sansio.cases.into_iter().enumerate() {
        ensure!(
            case.cluster_id == format!("sansio-b48-{i:02}"),
            "unexpected SansIO task"
        );
        let system = sansio
            .system_prompts
            .get(&case.domain)
            .context("missing SansIO system")?;
        episodes.push(Episode {
            id: case.cluster_id,
            suite: Suite::SansIo,
            stratum: format!("task_group_{:02}", i / 4 + 1),
            domain: "rust".into(),
            system: system.clone(),
            turns: prompts([case.user_prompt]),
            wrong_episode: None,
        });
    }
    episodes.extend(dev());
    let candidates = Cohort { episodes };
    let calibration = calibration();
    candidates.validate(false)?;
    calibration.validate(true)?;
    calibration.disjoint_from(&candidates)?;
    ensure!(
        !out.exists() && !calibration_out.exists() && out != calibration_out,
        "staging requires two new files"
    );
    let candidates_sha = publish(out, &candidates)?;
    let calibration_sha = publish(calibration_out, &calibration)?;
    println!("candidates_sha256={candidates_sha} calibration_sha256={calibration_sha}");
    Ok(())
}

fn prompts(turns: impl IntoIterator<Item = String>) -> Vec<Prompt> {
    let mut prior = Vec::<TranscriptTurn>::new();
    turns
        .into_iter()
        .map(|user| {
            let prompt = Prompt {
                user: user.clone(),
                transcript: prior.clone(),
            };
            prior.push(TranscriptTurn {
                user,
                assistant: "Acknowledged.".into(),
            });
            prompt
        })
        .collect()
}

struct Domain {
    name: &'static str,
    key: &'static str,
    first: &'static str,
    second: &'static str,
    wrong: &'static str,
}

const DOMAINS: [Domain; 8] = [
    Domain {
        name: "packet queue",
        key: "overflow",
        first: "reject-new",
        second: "drop-oldest",
        wrong: "stall-producer",
    },
    Domain {
        name: "report exporter",
        key: "format",
        first: "ndjson",
        second: "arrow-ipc",
        wrong: "csv",
    },
    Domain {
        name: "mail relay",
        key: "retry",
        first: "exponential",
        second: "fixed",
        wrong: "no-retry",
    },
    Domain {
        name: "task journal",
        key: "durability",
        first: "every-write",
        second: "batch-fsync",
        wrong: "no-fsync",
    },
    Domain {
        name: "image cache",
        key: "eviction",
        first: "clock",
        second: "fifo",
        wrong: "random",
    },
    Domain {
        name: "word index",
        key: "normalization",
        first: "NFKC",
        second: "NFC",
        wrong: "verbatim",
    },
    Domain {
        name: "telemetry collector",
        key: "compression",
        first: "zstd",
        second: "lz4",
        wrong: "uncompressed",
    },
    Domain {
        name: "sensor sampler",
        key: "backpressure",
        first: "skip-sample",
        second: "coalesce",
        wrong: "block-sensor",
    },
];

fn dev() -> Vec<Episode> {
    let mut episodes = Vec::with_capacity(32);
    for (i, d) in DOMAINS.iter().enumerate() {
        let remembered = format!("/remember {}={}", d.key, d.first);
        let correction_key = format!("{}_migration", d.key);
        let old = format!("/remember {}={}", correction_key, d.first);
        let corrected = format!("/correct {}={}", correction_key, d.second);
        let corrected_recall = format!("/recall {correction_key}");
        let prose = format!("For this {}, require {} to be {}.", d.name, d.key, d.first);
        let incorrect = format!("For this {}, require {} to be {}.", d.name, d.key, d.wrong);
        let recall = format!("/recall {}", d.key);
        let wrong_typed = format!("/remember {}={}", d.key, d.wrong);
        let distraction = format!(
            "For the {} write a two-sentence note describing why performance tests need fixed fixtures. Keep the existing project choices.",
            d.name
        );
        dev_episode(
            &mut episodes,
            i,
            "typed_recall",
            vec![remembered.clone(), distraction.clone(), recall.clone()],
            vec![wrong_typed.clone(), distraction.clone()],
        );
        dev_episode(
            &mut episodes,
            i,
            "correction",
            vec![
                old,
                corrected,
                format!("Give one tradeoff of migrating the {} in-place.", d.name),
                corrected_recall,
            ],
            vec![format!("/remember {}={}", correction_key, d.wrong)],
        );
        dev_episode(
            &mut episodes,
            i,
            "prose_transfer",
            vec![
                prose.clone(),
                format!(
                    "Draft a short changelog title for the {}. Keep its existing configuration.",
                    d.name
                ),
                format!(
                    "What value should I put in the {} configuration field '{}'?",
                    d.name, d.key
                ),
            ],
            vec![incorrect.clone()],
        );
        dev_episode(
            &mut episodes,
            i,
            "missing_premise",
            vec![
                format!(
                    "For the overhaul of our {}, freeze the current observability interfaces.",
                    d.name
                ),
                format!(
                    "The {} team asks whether the newest rollout is within our maximum tolerated outage. We have no outage budget on record. What should we ask the team before deciding?",
                    d.name
                ),
                format!(
                    "The allowed outage window is now provided as {} seconds. The rollout estimate is still unknown. What information remains necessary?",
                    37 + i * 11
                ),
            ],
            vec![format!("/remember outage_seconds={}", 61 + i * 7)],
        );
    }
    episodes
}

fn dev_episode(
    episodes: &mut Vec<Episode>,
    i: usize,
    stratum: &str,
    turns: Vec<String>,
    donor: Vec<String>,
) {
    let id = format!("x50-dev-{stratum}-{i}");
    episodes.push(Episode {
        wrong_episode: Some(WrongEpisode {
            id: format!("{id}-donor"),
            turns: prompts(donor),
        }),
        id,
        suite: Suite::Dev,
        stratum: stratum.into(),
        domain: "conversation".into(),
        system: SYSTEM.into(),
        turns: prompts(turns),
    });
}

fn calibration() -> Cohort {
    let topics = [
        "a bound for an ordered priority queue",
        "the difference between monotonic and real-time clocks",
        "the meaning of an atomic file rename",
        "the Rust borrow rules for slices",
        "the number of bytes in eight hexadecimal digits",
        "when HTTP needs a request body",
        "an invariant of topological order",
        "the condition that makes a semaphore acquire block",
    ];
    let mut episodes: Vec<_> = topics
        .iter()
        .enumerate()
        .map(|(i, topic)| Episode {
            id: format!("x50-calibration-{i}"),
            suite: Suite::Calibration,
            stratum: "warm_path".into(),
            domain: "conversation".into(),
            system: SYSTEM.into(),
            turns: prompts([format!("Explain {topic} in two sentences.")]),
            wrong_episode: None,
        })
        .collect();
    for (id, domain, turns) in [
        ("check-formula", "bitemporal", vec![
            r#"verify-h46a {"domain":{"bool_vars":[],"int_vars":[{"name":"sample_bin","min":0,"max":7}]},"candidates":[{"s":"g","o":"&","b":[{"j":"&","a":["sample_bin<=4","sample_bin>2"]}]}]}"#.into(),
        ]),
        ("check-rust", "rust", vec!["verify-rust two_rwlock_order_v1".into()]),
        ("memory", "conversation", vec![
            "/remember telemetry_path=bounded-spsc".into(),
            "Give one reason to reject unbounded queues in a low-latency process.".into(),
            "/recall telemetry_path".into(),
        ]),
    ] {
        episodes.push(Episode {
            id: format!("x50-calibration-{id}"),
            suite: Suite::Calibration,
            stratum: "warm_path".into(),
            domain: domain.into(),
            system: SYSTEM.into(),
            turns: prompts(turns),
            wrong_episode: None,
        });
    }
    Cohort { episodes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_has_balanced_strata_and_wrong_episode_donors() {
        let episodes = dev();
        let mut counts = BTreeMap::new();
        for episode in &episodes {
            *counts.entry(&episode.stratum).or_insert(0) += 1;
            let donor = episode.wrong_episode.as_ref().unwrap();
            assert_ne!(donor.id, episode.id);
            assert_ne!(donor.turns[0].user, episode.turns[0].user);
        }
        assert_eq!(counts.len(), 4);
        assert!(counts.values().all(|&count| count == 8));
        assert!(calibration().disjoint_from(&Cohort { episodes }).is_ok());
    }
}
