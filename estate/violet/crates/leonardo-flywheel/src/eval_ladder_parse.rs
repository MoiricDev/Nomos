//! Burn-native reply & batch payload parsers for Study X-46 evaluation ladder (`run-eval-ladder`).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::x45_study::X45StudyPromptsDoc;
use serde_json::Value;

use crate::eval_ladder_backends::round3;

fn extract_conclusion_output(val: &Value, mode: &str) -> Option<String> {
    let concl = val.get("conclusion")?;
    if mode == "free"
        && let Some(code) = concl.get("code_artifact").and_then(Value::as_str)
    {
        return Some(code.to_string());
    }
    if let Some(ir) = concl.get("surface_ir")
        && !ir.is_null()
    {
        return ir
            .as_str()
            .map(str::to_string)
            .or_else(|| serde_json::to_string(ir).ok());
    }
    concl
        .get("code_artifact")
        .or_else(|| concl.get("summary"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub(crate) fn parse_burn_reply(
    cid: &str,
    arm_id: &str,
    mode: &str,
    line: &str,
    wall_ms: f64,
) -> FrozenDraft {
    let val = serde_json::from_str::<Value>(line).ok();
    let raw_output = val
        .as_ref()
        .and_then(|v| {
            v.get("raw_output")
                .or_else(|| v.get("gen1_h46a_json"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| extract_conclusion_output(v, mode))
        })
        .unwrap_or_else(|| line.to_string());
    let lat_ms = val
        .as_ref()
        .and_then(|v| v.get("latency_ms").or_else(|| v.get("decode_ms")))
        .and_then(Value::as_f64)
        .unwrap_or(wall_ms);
    let ptok = val
        .as_ref()
        .and_then(|v| v.get("prompt_tokens"))
        .and_then(Value::as_u64);
    let ctok = val
        .as_ref()
        .and_then(|v| {
            v.get("completion_tokens")
                .or_else(|| v.get("emitted_tokens"))
        })
        .and_then(Value::as_u64);
    let error = if line.is_empty() {
        Some("empty barb-infer stdio reply".into())
    } else {
        val.as_ref()
            .and_then(|v| v.get("error"))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    FrozenDraft {
        cluster_id: cid.into(),
        model_id: arm_id.into(),
        decoding_mode: mode.into(),
        raw_output,
        latency_ms: round3(lat_ms),
        prompt_tokens: ptok,
        completion_tokens: ctok,
        error,
        ticks: None,
    }
}

pub(crate) fn parse_burn_batch_payload(
    raw: &str,
    doc: &X45StudyPromptsDoc,
    arm_id: &str,
    mode: &str,
    total_wall_ms: f64,
) -> Result<Vec<FrozenDraft>> {
    let val: Value = serde_json::from_str(raw.trim()).context("parsing barb-infer batch JSON")?;
    let arr = val
        .get("drafts")
        .or_else(|| val.get("cases"))
        .or_else(|| val.get("records"))
        .and_then(Value::as_array)
        .or_else(|| val.as_array());
    if let Some(items) = arr {
        let by_id: BTreeMap<&str, &Value> = items
            .iter()
            .filter_map(|v| {
                v.get("cluster_id")
                    .or_else(|| v.get("id"))
                    .and_then(Value::as_str)
                    .map(|id| (id, v))
            })
            .collect();
        let per_ms = total_wall_ms / (doc.cases.len().max(1) as f64);
        return Ok(doc
            .cases
            .iter()
            .enumerate()
            .map(|(i, c)| {
                match by_id
                    .get(c.cluster_id.as_str())
                    .copied()
                    .or_else(|| items.get(i))
                {
                    Some(v) => {
                        parse_burn_reply(&c.cluster_id, arm_id, mode, &v.to_string(), per_ms)
                    }
                    None => FrozenDraft {
                        cluster_id: c.cluster_id.clone(),
                        model_id: arm_id.into(),
                        decoding_mode: mode.into(),
                        raw_output: String::new(),
                        latency_ms: round3(per_ms),
                        prompt_tokens: None,
                        completion_tokens: None,
                        error: Some("missing cluster_id in barb-infer output".into()),
                        ticks: None,
                    },
                }
            })
            .collect());
    }
    Ok(doc
        .cases
        .iter()
        .map(|c| parse_burn_reply(&c.cluster_id, arm_id, mode, raw.trim(), total_wall_ms))
        .collect())
}
