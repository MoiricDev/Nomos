use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use leonardo_flywheel::sys_metrics::{sha256_bytes, sha256_file};
use serde_json::json;

use super::config::{Config, cpu_affinity};
use super::process::JsonProcess;
use super::protocol::{check_turn, validate_episode, validate_frozen};
use super::schema::{
    Candidates, DEPTHS, Episode, FROZEN_SCHEMA, Failure, FailureStage, Frozen, RunIdentity, Turn,
    WorkKey, publish_json, read_json,
};

pub fn run(candidates_path: &Path, config_path: &Path, dir: &Path) -> Result<()> {
    let (candidates, candidates_sha256) = read_json::<Candidates>(candidates_path)?;
    candidates.validate()?;
    let (config, config_sha256) = read_json::<Config>(config_path)?;
    candidates.validate_fixture(&config.fixture, &candidates_sha256)?;
    config.validate()?;
    let identity = RunIdentity {
        runner_sha256: sha256_file(&std::env::current_exe()?)?,
        candidates_sha256,
        config_sha256,
        depths: DEPTHS,
        config,
        cpu_affinity: cpu_affinity()?,
        environment: [
            "TOKENIZERS_PARALLELISM",
            "RAYON_NUM_THREADS",
            "OMP_NUM_THREADS",
            "OPENBLAS_NUM_THREADS",
        ]
        .into_iter()
        .map(|name| (name.into(), std::env::var(name).ok()))
        .collect(),
    };
    fs::create_dir_all(dir)?;
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("run.lock"))?;
    lock.try_lock()
        .context("another semantic runner owns this output directory")?;
    let progress_dir = dir.join("progress");
    fs::create_dir_all(&progress_dir)?;
    let manifest_path = dir.join("run.json");
    if manifest_path.exists() {
        let (prior, _) = read_json::<RunIdentity>(&manifest_path)?;
        ensure!(
            prior == identity,
            "existing run has a different input or executable identity"
        );
    } else {
        write_durable(&manifest_path, &identity)?;
    }
    let frozen_path = dir.join("frozen.json");
    if frozen_path.exists() {
        let (frozen, _) = read_json::<Frozen>(&frozen_path)?;
        ensure!(frozen.run == identity, "frozen run identity mismatch");
        validate_frozen(&frozen, &candidates)?;
        eprintln!("Already frozen {}", frozen_path.display());
        return Ok(());
    }

    let identity_sha256 = identity_sha256(&identity)?;
    let mut engine = None;
    let mut episodes = Vec::new();
    let mut sessions = BTreeSet::new();
    let total = candidates.cases.len() * DEPTHS.len() * 3;
    let started = Instant::now();
    for (ordinal, (key, _, variant)) in candidates.work().enumerate() {
        let out = progress_dir.join(format!("{ordinal:06}.json"));
        let episode = if out.exists() {
            read_json::<Episode>(&out)?.0
        } else {
            let row = run_episode(
                &mut engine,
                &identity.config,
                key.clone(),
                &variant.turns,
                &identity_sha256,
            )?;
            if row.failure.is_some() {
                engine = None;
            }
            write_durable(&out, &row)?;
            eprintln!(
                "{}/{total} k={} {} {:?} turns={} failure={:?} elapsed={:.1}s",
                ordinal + 1,
                key.depth,
                key.id,
                key.kind,
                row.turns.len(),
                row.failure.as_ref().map(|failure| failure.stage),
                started.elapsed().as_secs_f64(),
            );
            row
        };
        validate_episode(
            &episode,
            &key,
            &identity,
            &identity_sha256,
            variant.turns.len(),
            &mut sessions,
        )?;
        episodes.push(episode);
    }
    if let Some(mut process) = engine {
        process.wait_success(Instant::now() + Duration::from_secs(15))?;
    }
    let frozen = Frozen {
        schema: FROZEN_SCHEMA.into(),
        run: identity,
        episodes,
    };
    write_durable(&frozen_path, &frozen)?;
    eprintln!("Frozen {total} trajectories at {}", frozen_path.display());
    Ok(())
}

pub(super) fn identity_sha256(identity: &RunIdentity) -> Result<String> {
    Ok(sha256_bytes(&serde_json::to_vec(identity)?))
}

fn write_durable(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    // Only the owner of run.lock can recover an interrupted publication.
    let pending = path.with_extension("pending");
    if pending.exists() {
        fs::remove_file(pending)?;
    }
    publish_json(path, value)
}

fn run_episode(
    engine: &mut Option<JsonProcess>,
    config: &Config,
    key: WorkKey,
    dialogue: &[String],
    run_sha256: &str,
) -> Result<Episode> {
    let mut episode = Episode {
        key,
        run_sha256: run_sha256.into(),
        turns: Vec::new(),
        failure: None,
    };
    if engine.is_none() {
        let started = Instant::now();
        *engine = Some(JsonProcess::start(
            &config.engine.path,
            &config.arguments()?,
            false,
        )?);
        eprintln!(
            "Started BARB worker for k={} {} {:?}",
            episode.key.depth, episode.key.id, episode.key.kind
        );
        let process = engine.as_mut().context("BARB worker was not started")?;
        if let Some(failure) = reset(process) {
            episode.failure = Some(failure);
            return Ok(episode);
        }
        eprintln!(
            "BARB worker ready after {:.1}s",
            started.elapsed().as_secs_f64()
        );
    } else if let Some(failure) = reset(engine.as_mut().context("BARB worker exited")?) {
        episode.failure = Some(failure);
        return Ok(episode);
    }
    let process = engine.as_mut().context("BARB worker was not started")?;
    let mut session_id = None;
    for (idx, user) in dialogue.iter().enumerate() {
        let revision = idx as u64 + 1;
        let started = Instant::now();
        let deadline = started + Duration::from_millis(config.wall_ms + 5_000);
        let request = json!({
            "type": "turn", "revision": revision, "user": user,
            "domain": "conversation", "steps": episode.key.depth,
            "max_tokens": config.max_tokens, "wall_ms": config.wall_ms,
            "seed": 0,
        });
        let response = match process.exchange(&request, deadline) {
            Ok(response) => response,
            Err(error) => {
                episode.failure = Some(Failure {
                    stage: FailureStage::TurnTransport,
                    revision,
                    detail: format!("{error:#}"),
                });
                break;
            }
        };
        episode.failure = check_turn(
            &response,
            config,
            revision,
            episode.key.depth,
            session_id.as_deref(),
        );
        let elapsed_ms = started.elapsed().as_millis() as u64;
        if episode.failure.is_none() {
            session_id = response["trace"]["session_id"].as_str().map(str::to_owned);
        }
        episode.turns.push(Turn {
            elapsed_ms,
            response,
        });
        eprintln!(
            "  k={} {} {:?} turn {revision}/{} {}ms",
            episode.key.depth,
            episode.key.id,
            episode.key.kind,
            dialogue.len(),
            elapsed_ms
        );
        if episode.failure.is_some() {
            break;
        }
    }
    Ok(episode)
}

fn reset(process: &mut JsonProcess) -> Option<Failure> {
    let deadline = Instant::now() + Duration::from_secs(600);
    let (stage, detail) = match process.exchange(&json!({"type": "reset"}), deadline) {
        Ok(response) if response == json!({"type": "reset"}) => return None,
        Ok(response) => (FailureStage::ResetResponse, response.to_string()),
        Err(error) => (FailureStage::ResetTransport, format!("{error:#}")),
    };
    Some(Failure {
        stage,
        revision: 0,
        detail,
    })
}
