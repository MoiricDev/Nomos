use std::collections::BTreeSet;

use anyhow::{Context, Result, ensure};
use leonardo_flywheel::sys_metrics::sha256_bytes;
use serde_json::Value;

use super::config::Config;
use super::run::identity_sha256;
use super::schema::{
    Candidates, DEPTHS, Episode, FROZEN_SCHEMA, Failure, FailureStage, Frozen, RunIdentity, WorkKey,
};

pub(super) fn check_turn(
    response: &Value,
    config: &Config,
    revision: u64,
    depth: u64,
    session_id: Option<&str>,
) -> Option<Failure> {
    let fail = |stage, detail: String| {
        Some(Failure {
            stage,
            revision,
            detail,
        })
    };
    let trace = &response["trace"];
    let rendering_failure = match trace["fidelity"].as_str() {
        Some("render_failed") => Some(FailureStage::RenderingFailure),
        Some("fidelity_failed") => Some(FailureStage::FidelityFailure),
        _ => None,
    };
    let published = response["type"] == "turn";
    let failure_after_plan = response["type"] == "error" && rendering_failure.is_some();
    if !published && !failure_after_plan {
        return fail(FailureStage::TurnResponse, response.to_string());
    }
    let stages = trace["stages"].as_array();
    let has_stage = |name: &str| stages.is_some_and(|list| list.iter().any(|s| s == name));
    let id_matches = trace["session_id"]
        .as_str()
        .is_some_and(|id| !id.is_empty() && session_id.is_none_or(|old| old == id));
    let telemetry_ok = if published {
        response["telemetry"]["recurrence_steps"] == depth
            && response["telemetry"]["accelerator"] == config.backend.telemetry_name()
    } else {
        response["recurrence_steps"] == depth
    };
    let fidelity_ok = if published {
        matches!(
            trace["fidelity"].as_str(),
            Some("exact" | "direct_validated" | "direct_fallback")
        ) && response["reply"]
            .as_str()
            .is_some_and(|reply| !reply.trim().is_empty())
    } else {
        response["error"].is_string()
    };
    if let Some((_, detail)) = [
        (
            response["revision"] == revision && trace["turn_revision"] == revision,
            "revision mismatch",
        ),
        (id_matches, "invalid or changed session identity"),
        (telemetry_ok, "accelerator or recurrence depth mismatch"),
        (
            trace["route"].is_string()
                && trace["decision"]["route"] == trace["route"]
                && matches!(
                    trace["proposal_coverage"].as_str(),
                    Some("none" | "invalid" | "available")
                ),
            "typed decision route or coverage mismatch",
        ),
        (
            trace["route"] != "verify"
                || (has_stage("submitted")
                    && has_stage("checked")
                    && has_stage("witness_injected")
                    && verified_trace(trace)),
            "verified decision differs from checked proposal or outcome",
        ),
        (
            has_stage("deliberated")
                && has_stage("plan_frozen")
                && has_stage("fidelity_checked") == published
                && has_stage("state_published") == published
                && fidelity_ok,
            "plan, fidelity, or publication stage mismatch",
        ),
    ]
    .into_iter()
    .find(|(valid, _)| !valid)
    {
        return fail(FailureStage::TurnContract, detail.into());
    }
    rendering_failure.and_then(|stage| fail(stage, response["error"].as_str().unwrap_or("").into()))
}

fn verified_trace(trace: &Value) -> bool {
    let outcome = &trace["decision"]["outcome"];
    let checked = &trace["checked_outcome"];
    let verified_outcome = match outcome["kind"].as_str() {
        Some("h46a") => ["kind", "verdict", "equivalent_to_spec"].as_slice(),
        Some("rust") => ["kind", "passed"].as_slice(),
        _ => return false,
    };
    if trace["proposal_coverage"] != "available"
        || trace["tool_calls"].as_u64().is_none_or(|count| count == 0)
        || trace["witness"] != checked["witness"]
        || !verified_outcome
            .iter()
            .all(|field| !outcome[*field].is_null() && outcome[*field] == checked[*field])
    {
        return false;
    }
    let Some(digest) = trace["checked_proposal_digest"].as_str() else {
        return false;
    };
    trace["candidates"].as_array().is_some_and(|candidates| {
        candidates.iter().any(|candidate| {
            candidate["proposal_digest"] == digest
                && candidate["proposal_json"].as_str().is_some_and(|proposal| {
                    sha256_bytes(proposal.as_bytes()) == digest
                        && serde_json::from_str::<Value>(proposal)
                            .is_ok_and(|value| value == trace["selected_proposal"])
                })
        })
    })
}

pub fn validate_frozen(frozen: &Frozen, candidates: &Candidates) -> Result<()> {
    ensure!(
        frozen.schema == FROZEN_SCHEMA
            && frozen.run.depths == DEPTHS
            && frozen.episodes.len() == candidates.work().count(),
        "incomplete frozen cohort or incompatible schema"
    );
    candidates.validate_fixture(&frozen.run.config.fixture, &frozen.run.candidates_sha256)?;
    let identity_sha256 = identity_sha256(&frozen.run)?;
    let mut sessions = BTreeSet::new();
    for ((key, _, variant), episode) in candidates.work().zip(&frozen.episodes) {
        validate_episode(
            episode,
            &key,
            &frozen.run,
            &identity_sha256,
            variant.turns.len(),
            &mut sessions,
        )?;
    }
    Ok(())
}

pub(super) fn validate_episode(
    episode: &Episode,
    key: &WorkKey,
    identity: &RunIdentity,
    identity_sha256: &str,
    expected_turns: usize,
    sessions: &mut BTreeSet<String>,
) -> Result<()> {
    ensure!(
        &episode.key == key
            && episode.run_sha256 == identity_sha256
            && episode.turns.len() <= expected_turns,
        "episode differs from the frozen run assignment"
    );
    let mut session_id = None;
    for (idx, turn) in episode.turns.iter().enumerate() {
        let revision = idx as u64 + 1;
        if let Some(failure) = check_turn(
            &turn.response,
            &identity.config,
            revision,
            key.depth,
            session_id,
        ) {
            ensure!(
                idx + 1 == episode.turns.len()
                    && episode.failure.as_ref().is_some_and(|actual| {
                        actual.stage == failure.stage
                            && actual.revision == revision
                            && actual.detail == failure.detail
                    }),
                "recorded turn contradicts its protocol failure"
            );
            if matches!(
                failure.stage,
                FailureStage::RenderingFailure | FailureStage::FidelityFailure
            ) && session_id.is_none()
            {
                let id = turn.response["trace"]["session_id"]
                    .as_str()
                    .context("no session id")?;
                ensure!(
                    sessions.insert(id.to_owned()),
                    "session reused across trajectories"
                );
            }
            return Ok(());
        }
        let id = turn.response["trace"]["session_id"]
            .as_str()
            .context("no session id")?;
        if session_id.is_none() {
            ensure!(
                sessions.insert(id.to_owned()),
                "session reused across trajectories"
            );
            session_id = Some(id);
        }
    }
    match &episode.failure {
        None => ensure!(
            episode.turns.len() == expected_turns,
            "trajectory lacks turns"
        ),
        Some(failure) => ensure!(
            match failure.stage {
                FailureStage::ResetResponse | FailureStage::ResetTransport =>
                    episode.turns.is_empty() && failure.revision == 0,
                FailureStage::TurnTransport =>
                    episode.turns.len() < expected_turns
                        && failure.revision == episode.turns.len() as u64 + 1,
                FailureStage::TurnResponse
                | FailureStage::TurnContract
                | FailureStage::RenderingFailure
                | FailureStage::FidelityFailure => false,
            },
            "failure does not match trajectory"
        ),
    }
    Ok(())
}
