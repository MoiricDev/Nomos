use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

use crate::{
    Error, ProviderResult, digest, json_bytes, jsonl, ledger, packet, prediction_row, read,
    transport, x16_packets,
};

pub fn behavior() -> Value {
    let contract = json!({"version": 1, "provider": "openai-chatgpt-via-codex", "model": packet::LUNA_MODEL,
        "effort": packet::LUNA_EFFORT, "x16": packet::x16_contract(),
        "isolation": transport::isolation_contract(packet::LUNA_MODEL, packet::LUNA_EFFORT)});
    json!({"behavior_sha256": digest(contract.to_string().as_bytes()), "contract": contract})
}

pub struct ManifestRequest<'a> {
    pub mode: &'a str,
    pub stage: &'a str,
    pub block: &'a str,
    pub input: &'a Path,
    pub predictions: &'a Path,
    pub provenance: &'a Path,
    pub manifest: &'a Path,
    pub attempts: &'a Path,
}

fn valid_hex(value: &Value, len: usize) -> bool {
    value.as_str().is_some_and(|value| {
        value.len() == len
            && value
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    })
}

fn validate_provenance(value: &Value, behavior_sha256: &Value) -> ProviderResult<()> {
    let valid_binary_evidence = match value["adapter_binary_hash_evidence"].as_str() {
        Some("recorded_at_execution") => valid_hex(&value["adapter_binary_sha256"], 64),
        Some("unavailable") => value["adapter_binary_sha256"].is_null(),
        _ => false,
    };
    if !valid_hex(&value["adapter_source_revision"], 40)
        || !valid_binary_evidence
        || !valid_hex(&value["build_receipt_sha256"], 64)
        || value["behavior_sha256"] != *behavior_sha256
        || value["codex_cli_version"] != transport::FROZEN_CLI_VERSION
    {
        return Err(Error("invalid_adapter_provenance"));
    }
    Ok(())
}

pub fn luna_manifest(request: ManifestRequest<'_>) -> ProviderResult<()> {
    if !matches!(request.mode, "create" | "verify") {
        return Err(Error("invalid_manifest_mode"));
    }
    packet::identifier(&json!(request.block))?;
    let payload = build_manifest(&request)?;
    let data = json_bytes(&payload);
    if request.mode == "verify" {
        let actual = read(request.manifest, 1024 * 1024)?;
        if actual != data {
            return Err(Error("provider_manifest_mismatch"));
        }
    } else {
        ledger::output(request.manifest, &data)?;
    }
    println!("{}", digest(&data));
    Ok(())
}

fn build_manifest(request: &ManifestRequest<'_>) -> ProviderResult<Value> {
    let behavior_sha256 = behavior()["behavior_sha256"].clone();
    let provenance_bytes = read(request.provenance, 64 * 1024)?;
    let provenance: Value = serde_json::from_slice(&provenance_bytes)
        .map_err(|_| Error("invalid_adapter_provenance"))?;
    validate_provenance(&provenance, &behavior_sha256)?;
    let inputs = read(request.input, 1024 * 1024)?;
    let predictions = read(request.predictions, 1024 * 1024)?;
    let packets = x16_packets(request.stage, jsonl(&inputs)?)?;
    let predictions_rows = jsonl(&predictions)?;
    if packets.len() != predictions_rows.len() {
        return Err(Error("provider_prediction_count_mismatch"));
    }

    let mut seen_attempts = HashSet::new();
    let mut seen_stage_attempts = HashSet::new();
    let mut seen_threads = HashSet::new();
    let mut completed = 0;
    let mut tool_trace_rejections = 0;
    let mut receipts = Vec::new();
    let stage = request.attempts.join(request.stage);
    for (packet, prediction) in packets.into_iter().zip(predictions_rows) {
        let filename = format!("{}.json", digest(packet.id.as_bytes()));
        let receipt_bytes = read(&stage.join(filename), 64 * 1024)?;
        let receipt: Value = serde_json::from_slice(&receipt_bytes)
            .map_err(|_| Error("provider_attempt_invalid"))?;
        let expected = packet.identity();
        if expected
            .as_object()
            .unwrap()
            .iter()
            .any(|(key, expected)| receipt[key] != *expected)
            || (!receipt["behavior_sha256"].is_null()
                && receipt["behavior_sha256"] != behavior_sha256)
        {
            return Err(Error("provider_attempt_identity_mismatch"));
        }
        let status = receipt["status"]
            .as_str()
            .ok_or(Error("provider_attempt_invalid"))?;
        let stage_attempt = receipt["stage_attempt"]
            .as_u64()
            .ok_or(Error("provider_attempt_invalid"))?;
        let luna_attempt = receipt["luna_attempt"]
            .as_u64()
            .ok_or(Error("provider_attempt_invalid"))?;
        if !(1..=packet.cap.expect("bounded X-16 stage") as u64).contains(&stage_attempt)
            || !(stage_attempt..=320).contains(&luna_attempt)
            || !seen_attempts.insert(luna_attempt)
            || !seen_stage_attempts.insert(stage_attempt)
            || receipt["finished_at_unix"].as_u64().is_none()
        {
            return Err(Error("provider_attempt_invalid"));
        }
        if let Some(thread) = receipt["thread_id"].as_str() {
            if thread.is_empty() || !seen_threads.insert(thread.to_string()) {
                return Err(Error("provider_attempt_invalid"));
            }
        }
        match status {
            "completed"
                if receipt["thread_id"].is_string()
                    && receipt["usage"]["total_tokens"].as_u64().is_some()
                    && receipt["elapsed_ms"].as_u64().is_some()
                    && packet.validate_result(&receipt["result"]) =>
            {
                completed += 1
            }
            "failed" | "interrupted"
                if receipt["error"].is_string() && receipt["result"].is_null() =>
            {
                ()
            }
            _ => return Err(Error("provider_attempt_invalid")),
        }
        if prediction != prediction_row(&receipt) {
            return Err(Error("provider_prediction_receipt_mismatch"));
        }
        tool_trace_rejections += usize::from(receipt["error"] == "codex_tool_or_extra_trace_item");
        receipts.push(json!({"id": packet.id, "input_sha256": receipt["input_sha256"],
            "prompt_sha256": receipt["prompt_sha256"], "output_schema_sha256": receipt["output_schema_sha256"],
            "receipt_sha256": digest(&receipt_bytes), "stage_attempt": stage_attempt, "luna_attempt": luna_attempt,
            "status": status, "error": receipt["error"], "thread_id": receipt["thread_id"],
            "elapsed_ms": prediction["elapsed_ms"], "usage": receipt["usage"]}));
    }
    Ok(
        json!({"manifest_version": 1, "arm": "luna-low", "block": request.block, "stage": request.stage,
        "model": packet::LUNA_MODEL, "effort": packet::LUNA_EFFORT, "behavior_sha256": behavior_sha256,
        "input_sha256": digest(&inputs), "predictions_sha256": digest(&predictions),
        "adapter_provenance_sha256": digest(&provenance_bytes),
        "adapter_source_revision": provenance["adapter_source_revision"],
        "adapter_binary_sha256": provenance["adapter_binary_sha256"],
        "adapter_binary_hash_evidence": provenance["adapter_binary_hash_evidence"],
        "build_receipt_sha256": provenance["build_receipt_sha256"],
        "charged": receipts.len(), "completed": completed, "tool_trace_rejections": tool_trace_rejections,
        "receipts": receipts}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_matches_the_qualified_luna_prompt_and_isolation() {
        assert_eq!(
            behavior()["behavior_sha256"],
            "6ff27ab6b507e11975c900a009b6ad8d70edc384cb05045fde0a58c1b3b529c2"
        );
    }
}
