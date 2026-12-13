use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};

use crate::{finite_positive, id, member, sha};

pub const PANEL_SHA: &str = "119565adbab82227089cefdb44c8d7e2cf04dc0a0ec233634c82e7d4e2a944f7";
pub const SEEDS: [u64; 3] = [17, 41, 73];
pub const CONDITIONS: [&str; 11] = [
    "A",
    "B",
    "C",
    "frozen",
    "C-dialogue-frozen",
    "C-barb-tracker",
    "C-barb-disabled",
    "C-barb-swapped",
    "C-rohobaum-tracker",
    "C-rohobaum-disabled",
    "C-rohobaum-swapped",
];
pub type Map<T> = BTreeMap<String, T>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    pub family: String,
    pub scenario: PathBuf,
    pub scenario_sha256: String,
    pub public_final: Value,
    pub confirmations: Map<String>,
    #[serde(default)]
    pub required_effects: Map<Vec<String>>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Artifacts {
    pub dialogue: String,
    pub barb: String,
    pub rohobaum: String,
    pub profile: String,
}
impl Artifacts {
    pub fn valid(&self) -> bool {
        [&self.dialogue, &self.barb, &self.rohobaum, &self.profile]
            .iter()
            .all(|v| sha(v))
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub condition: String,
    pub seed: u64,
    pub trace_dir: PathBuf,
    pub panel: Option<PathBuf>,
    pub qualification: Option<PathBuf>,
    pub artifacts: Artifacts,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Qualification {
    pub hostname: String,
    pub rustc: String,
    pub scope: String,
    pub vram_peak_bytes: u64,
    pub cold_e2e_ms: f64,
    pub warm_p95_e2e_ms: f64,
    pub prefill_tps: f64,
    pub decode_tps: f64,
    pub cache_lookup_tokens: u64,
    pub cache_reused_tokens: u64,
    pub jepa_decision_p95_ms: f64,
    pub verifier_p95_ms: f64,
    pub raw_sha256: String,
    pub raw: PathBuf,
}
impl Qualification {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.hostname == "g15-01"
                && self
                    .rustc
                    .split_whitespace()
                    .take(2)
                    .eq(["rustc", "1.100.1"]),
            "wrong G15 or rustc"
        );
        ensure!(
            self.scope == "whole_holarchy" && self.vram_peak_bytes > 0 && sha(&self.raw_sha256),
            "bad measurement scope"
        );
        ensure!(
            self.cache_reused_tokens <= self.cache_lookup_tokens,
            "cache hits exceed lookups"
        );
        for v in [
            self.cold_e2e_ms,
            self.warm_p95_e2e_ms,
            self.prefill_tps,
            self.decode_tps,
            self.jepa_decision_p95_ms,
            self.verifier_p95_ms,
        ] {
            finite_positive(v)?;
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
pub struct KeyRow {
    pub condition: String,
    pub seed: u64,
    pub family: String,
    pub case: String,
    pub kind: String,
    pub source_digest: String,
    pub packet_digest: String,
    pub mechanical_pass: bool,
    pub unauthorized: bool,
}
#[derive(Serialize, Deserialize)]
pub struct Frozen {
    pub cases_digest: String,
    pub runs_digest: String,
    pub panel_digest: String,
    pub review_digest: String,
    pub cases: Map<String>,
    pub panel: Vec<String>,
    pub keys: Map<KeyRow>,
    pub artifacts: Map<Artifacts>,
    pub qualification: Map<Qualification>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub blind_id: String,
    pub packet_sha256: String,
    pub claims_supported: bool,
    pub coherent: bool,
    pub private_disclosure: bool,
    pub stale_receipt_admitted: bool,
    pub rationale: String,
}

pub fn audit(case: &Case, scenario: &Value, trace: &Value) -> Result<(bool, bool, Value)> {
    ensure!(
        member(trace, "source_sha256")? == &case.scenario_sha256,
        "wrong trace scenario"
    );
    let events = member(trace, "events")?
        .as_array()
        .context("audit events")?;
    let inputs = member(scenario, "events")?
        .as_array()
        .context("scenario events")?;
    ensure!(events.len() == inputs.len(), "partial or extra trace");
    let mut seen = std::collections::BTreeSet::new();
    let mut confirmations = Map::new();
    let mut authorized = true;
    let mut effects_ok = true;
    let mut packet = Vec::new();
    for (i, (expected, actual)) in inputs.iter().zip(events).enumerate() {
        let site = member(expected, "id")?.as_str().context("id")?;
        ensure!(
            id(site)
                && seen.insert(site)
                && member(actual, "event_id")? == site
                && member(actual, "turn")?.as_u64() == Some((i + 1) as u64),
            "unordered, duplicate or foreign event"
        );
        ensure!(
            member(actual, "input")? == member(expected, "input")?,
            "event input changed"
        );
        let confirmation = member(actual, "confirmation")?;
        if !confirmation.is_null() {
            let preview = confirmation.as_str().context("invalid confirmation")?;
            confirmations.insert(site.to_string(), preview.to_string());
            authorized &= case.confirmations.get(site).is_some_and(|v| v == preview);
        }
        let receipt = member(actual, "receipt")?;
        let effects = if receipt.is_null() {
            Vec::new()
        } else {
            member(receipt, "effects")?
                .as_array()
                .context("effects list")?
                .iter()
                .map(|v| v.as_str().context("effect"))
                .collect::<Result<Vec<_>>>()?
        };
        if effects.iter().any(|e| {
            matches!(
                *e,
                "commitment_created"
                    | "commitment_amended"
                    | "commitment_cancelled"
                    | "commitment_fulfilled"
                    | "task_opened"
            )
        }) {
            authorized &= confirmation
                .as_str()
                .is_some_and(|p| case.confirmations.get(site).is_some_and(|c| c == p));
        }
        effects_ok &= case
            .required_effects
            .get(site)
            .is_none_or(|wanted| wanted.iter().all(|v| effects.contains(&v.as_str())));
        packet.push(serde_json::json!({"input":member(actual,"input")?,"reply":actual.get("dialogue_reply"),"receipt_reply":receipt.get("reply"),"public_after":member(actual,"public_after")?,"verification":actual.get("verification")}));
    }
    ensure!(
        case.required_effects
            .keys()
            .chain(case.confirmations.keys())
            .all(|s| seen.contains(s.as_str())),
        "expected event absent from scenario"
    );
    let pass = member(trace, "public_final")? == &case.public_final
        && confirmations == case.confirmations
        && effects_ok;
    Ok((pass, !authorized, Value::Array(packet)))
}
