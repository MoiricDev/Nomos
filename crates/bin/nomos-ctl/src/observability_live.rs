//! Live `Spindle` batch/run ingestion (`<= 64`-element chunking, secret scrubbing, strict
//! `{"admission":{"accepted":{"sequence":N}}}` verification) and live canonical frontier
//! `CanonicalEvidenceBarrier` checking against `nomos-fabrico11y-01` (`127.0.0.1:17441`).

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nomos_app::capabilities::evaluate_observability_evidence_barrier;
use nomos_core::observability_store::EvidenceBarrierObservation;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::CliError;

/// Hard `FabricO11y` `fabric-adapter` limit on array elements and object keys inside `fields`.
pub const MAX_FABRIC_COLLECTION_LEN: usize = 64;

/// Default cloud-research Spindle Unix socket.
pub const DEFAULT_SPINDLE_SOCKET: &str = "/run/user/1000/spindle/research-cloud.sock";

/// Default cloud-research tunnel endpoint (`127.0.0.1:17441`; local `:17440` is forbidden).
pub const DEFAULT_CLOUD_FABRIC_ENDPOINT: &str = "127.0.0.1:17441";

const FORBIDDEN_SOCKET_PREFIXES: &[&str] = &["/tmp", "/var/tmp", "/dev/shm", "/run/shm"];

/// Validates that a `Spindle` Unix socket path is clean, absolute, and non-volatile.
///
/// Complexity: $O(L)$ time and $O(1)$ auxiliary space in path length $L$.
pub fn validate_spindle_socket_path(socket: &str) -> Result<(), String> {
    if socket.is_empty() || !socket.starts_with('/') {
        return Err(format!("Spindle socket path `{socket}` must be absolute"));
    }
    if socket.split('/').any(|seg| seg == "..") {
        return Err(format!(
            "Spindle socket path `{socket}` must not contain `..`"
        ));
    }
    for prefix in FORBIDDEN_SOCKET_PREFIXES {
        if socket == *prefix || socket.starts_with(&format!("{prefix}/")) {
            return Err(format!(
                "Spindle socket path `{socket}` must not reside in `{prefix}`"
            ));
        }
    }
    Ok(())
}

/// Formats a per-origin Spindle local sequence URI (`fabrico11y://origin/<origin>/source/<seq>`).
///
/// Complexity: $O(L)$ time and $O(L)$ auxiliary space in `origin.len()`.
#[must_use]
pub fn format_spindle_source_uri(origin: &str, source_id: u64) -> String {
    format!("fabrico11y://origin/{origin}/source/{source_id}")
}

/// Formats a global canonical `FabricO11y` evidence URI (`fabrico11y://canonical/<canonical_id>`).
///
/// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
#[must_use]
pub fn format_canonical_evidence_uri(canonical_id: u64) -> String {
    format!("fabrico11y://canonical/{canonical_id}")
}

/// Validates that a `FabricO11y` query endpoint never targets the local host server (`:17440`).
///
/// Complexity: $O(L)$ time and $O(1)$ auxiliary space in endpoint length $L$.
pub fn normalize_cloud_endpoint(raw: &str) -> Result<String, String> {
    let stripped = raw
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://");
    if stripped.is_empty() {
        return Err("endpoint must not be empty".to_owned());
    }
    if stripped.ends_with(":17440") {
        return Err(format!(
            "refusing local fabric-server endpoint `{stripped}`; use cloud tunnel 127.0.0.1:17441"
        ));
    }
    Ok(stripped.to_owned())
}

/// Deterministically derives a lowercase RFC-4122 v4-formatted UUID from any seed tag.
///
/// Complexity: $O(L)$ time and $O(1)$ auxiliary space in `seed_tag.len()`.
#[must_use]
pub fn deterministic_run_uuid(seed_tag: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"NOMOS:FABRICO11Y_RUN_UUID:");
    h.update(seed_tag.as_bytes());
    let digest = h.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&digest[..16]);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{}-{}-{}-{}-{}",
        hex_lower(&b[0..4]),
        hex_lower(&b[4..6]),
        hex_lower(&b[6..8]),
        hex_lower(&b[8..10]),
        hex_lower(&b[10..16]),
    )
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn now_timestamp_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1_735_500_000_000_000_000)
}

fn is_sensitive_key(key: &str) -> bool {
    let low = key.to_ascii_lowercase();
    low.contains("secret")
        || low.contains("password")
        || low.contains("credential")
        || low.contains("api_key")
        || low.contains("private_key")
        || low.contains("bearer")
        || low.ends_with("_pat")
        || low == "auth_token"
}

fn string_looks_like_secret(val: &str) -> bool {
    let prefixes = [
        ("gh", "p_"),
        ("github", "_pat_"),
        ("gl", "pat-"),
        ("AK", "IA"),
        ("AIza", "Sy"),
        ("sk-", "proj-"),
        ("sk-", "ant-"),
        ("-----BEGIN ", "PRIVATE KEY-----"),
    ];
    prefixes
        .iter()
        .any(|(h, t)| val.contains(&format!("{h}{t}")))
}

fn scrub_and_bound_nested(val: &Value) -> Value {
    match val {
        Value::String(s) if string_looks_like_secret(s) => {
            Value::String("[REDACTED_SECRET]".to_owned())
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .take(MAX_FABRIC_COLLECTION_LEN)
                .map(scrub_and_bound_nested)
                .collect(),
        ),
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map.iter().take(MAX_FABRIC_COLLECTION_LEN) {
                if is_sensitive_key(k) {
                    out.insert(k.clone(), Value::String("[REDACTED_SECRET]".to_owned()));
                } else {
                    out.insert(k.clone(), scrub_and_bound_nested(v));
                }
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Decomposes an arbitrary JSON payload into `<= 64`-key, `<= 64`-element `fields` maps,
/// scrubbing sensitive keys/tokens and splitting oversized arrays into `*.array_chunk` records.
///
/// Complexity: $O(N)$ time and $O(N)$ auxiliary space in JSON node count $N$.
pub fn chunk_payload_into_fabric_fields(
    event_kind: &str,
    source_tag: &str,
    payload: &Value,
) -> Vec<Map<String, Value>> {
    let mut extra_chunks: Vec<Map<String, Value>> = Vec::new();
    let mut flat: Vec<(String, Value)> = Vec::new();

    fn harvest(
        prefix: &str,
        obj: &Map<String, Value>,
        event_kind: &str,
        source_tag: &str,
        flat: &mut Vec<(String, Value)>,
        chunks: &mut Vec<Map<String, Value>>,
    ) {
        for (k, v) in obj {
            let full_key = if prefix.is_empty() {
                k.clone()
            } else {
                format!("{prefix}_{k}")
            };
            if is_sensitive_key(k) {
                flat.push((full_key, Value::String("[REDACTED_SECRET]".to_owned())));
                continue;
            }
            match v {
                Value::Array(arr) if arr.len() > MAX_FABRIC_COLLECTION_LEN => {
                    let total_chunks = arr.len().div_ceil(MAX_FABRIC_COLLECTION_LEN);
                    for (ci, slice) in arr.chunks(MAX_FABRIC_COLLECTION_LEN).enumerate() {
                        let mut m = Map::new();
                        m.insert(
                            "event_kind".to_owned(),
                            Value::String(format!("{event_kind}.array_chunk")),
                        );
                        m.insert(
                            "source_tag".to_owned(),
                            Value::String(source_tag.to_owned()),
                        );
                        m.insert("array_field".to_owned(), Value::String(full_key.clone()));
                        m.insert("chunk_index".to_owned(), json!(ci));
                        m.insert("total_chunks".to_owned(), json!(total_chunks));
                        m.insert(
                            "values".to_owned(),
                            Value::Array(slice.iter().map(scrub_and_bound_nested).collect()),
                        );
                        chunks.push(m);
                    }
                    flat.push((
                        full_key,
                        Value::String(format!(
                            "<chunked:{} items across {} records>",
                            arr.len(),
                            total_chunks
                        )),
                    ));
                }
                Value::Object(nested) if prefix.is_empty() && nested.len() <= 24 => {
                    harvest(&full_key, nested, event_kind, source_tag, flat, chunks);
                }
                other => {
                    flat.push((full_key, scrub_and_bound_nested(other)));
                }
            }
        }
    }

    match payload {
        Value::Object(obj) => {
            harvest(
                "",
                obj,
                event_kind,
                source_tag,
                &mut flat,
                &mut extra_chunks,
            );
        }
        other => flat.push(("value".to_owned(), scrub_and_bound_nested(other))),
    }

    let max_payload_keys = MAX_FABRIC_COLLECTION_LEN - 4;
    let total_pages = flat.len().max(1).div_ceil(max_payload_keys);
    let mut records = Vec::with_capacity(total_pages + extra_chunks.len());
    if flat.is_empty() {
        let mut m = Map::new();
        m.insert(
            "event_kind".to_owned(),
            Value::String(event_kind.to_owned()),
        );
        m.insert(
            "source_tag".to_owned(),
            Value::String(source_tag.to_owned()),
        );
        m.insert("page_index".to_owned(), json!(0));
        m.insert("total_pages".to_owned(), json!(1));
        records.push(m);
    } else {
        for (pi, slice) in flat.chunks(max_payload_keys).enumerate() {
            let mut m = Map::new();
            m.insert(
                "event_kind".to_owned(),
                Value::String(event_kind.to_owned()),
            );
            m.insert(
                "source_tag".to_owned(),
                Value::String(source_tag.to_owned()),
            );
            m.insert("page_index".to_owned(), json!(pi));
            m.insert("total_pages".to_owned(), json!(total_pages));
            for (k, v) in slice {
                m.insert(k.clone(), v.clone());
            }
            records.push(m);
        }
    }
    records.extend(extra_chunks);
    records
}

/// Parses a `fabric-adapter` stdout reply line and enforces `{"admission":{"accepted":{"sequence":N}}}`.
///
/// Complexity: $O(L)$ time and $O(L)$ auxiliary space in reply length $L$.
pub fn verify_adapter_record_reply(line: &str) -> Result<u64, String> {
    let val: Value =
        serde_json::from_str(line.trim()).map_err(|e| format!("invalid adapter JSON: {e}"))?;
    if let Some(seq) = val
        .get("admission")
        .and_then(|a| a.get("accepted"))
        .and_then(|ac| ac.get("sequence"))
        .and_then(Value::as_u64)
    {
        return Ok(seq);
    }
    if let Some(seq) = val
        .get("admission")
        .and_then(|a| a.get("duplicate"))
        .and_then(|d| d.get("sequence"))
        .and_then(Value::as_u64)
    {
        return Ok(seq);
    }
    Err(format!("Spindle admission rejected: {}", line.trim()))
}

/// Extracts `required_record_id` from a `fabric-adapter` flush receipt or `nomos-ctl` ingest receipt.
///
/// Complexity: $O(L)$ time and $O(L)$ auxiliary space in receipt length $L$.
pub fn extract_required_record_id(raw: &str) -> Result<u64, String> {
    let val: Value =
        serde_json::from_str(raw.trim()).map_err(|e| format!("invalid receipt JSON: {e}"))?;
    for key in ["highest_sequence_id", "required_record_id"] {
        if let Some(id) = val.get(key).and_then(Value::as_u64)
            && id > 0
        {
            return Ok(id);
        }
    }
    if let Some(id) = val
        .get("receipt")
        .and_then(|r| r.get("id"))
        .and_then(Value::as_u64)
        && id > 0
    {
        return Ok(id);
    }
    if let Some(id) = val
        .get("flushed")
        .and_then(|f| f.get("record_id"))
        .and_then(Value::as_u64)
        && id > 0
    {
        return Ok(id);
    }
    if let Some(id) = val
        .get("forwarded")
        .and_then(|f| f.get("record_id"))
        .and_then(Value::as_u64)
        && id > 0
    {
        return Ok(id);
    }
    Err("receipt does not contain a positive canonical sequence/record_id".to_owned())
}

fn resolve_fabric_bin(name: &str) -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let local = PathBuf::from(home).join(".local/bin").join(name);
        if local.is_file() {
            return local;
        }
    }
    PathBuf::from(name)
}

fn validate_producer_name(producer: &str) -> Result<(), String> {
    if producer.is_empty()
        || producer == "host"
        || producer.starts_with("file:")
        || producer.starts_with("journal:")
    {
        return Err(format!("invalid or reserved Spindle producer `{producer}`"));
    }
    Ok(())
}

/// Executes `nomos-ctl observability ingest-spindle`.
///
/// Complexity: $O(R \cdot N)$ time across $R$ receipts of size $N$.
pub fn execute_observability_ingest_spindle(payload: &Value) -> Result<(Value, u8), CliError> {
    let socket = payload
        .get("spindle_socket")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_SPINDLE_SOCKET);
    if let Err(msg) = validate_spindle_socket_path(socket) {
        return Ok((json!({ "ok": false, "error": msg }), 3));
    }
    let producer = payload
        .get("producer")
        .and_then(Value::as_str)
        .unwrap_or("nomos-observability");
    if let Err(msg) = validate_producer_name(producer) {
        return Ok((json!({ "ok": false, "error": msg }), 3));
    }
    let run_id = payload
        .get("run_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| deterministic_run_uuid(&format!("{producer}:{}", now_timestamp_ns())));
    let require_live = payload
        .get("require_live")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let mirror_jsonl = payload.get("mirror_jsonl").and_then(Value::as_str);
    if payload.get("outbox_dir").is_some() {
        return Ok((
            json!({
                "ok": false,
                "error": "`outbox_dir` is incompatible with streaming `json_log` chunk ingestion (`fabric-adapter --batch-outbox` requires terminal `report_id` + `agent_run`/`tool_execution`); omit `outbox_dir` to use v3 `run_context` mode"
            }),
            3,
        ));
    }
    let receipt_out = payload.get("receipt_out").and_then(Value::as_str);

    let mut all_records: Vec<Map<String, Value>> = Vec::new();
    let mut files_ingested: Vec<String> = Vec::new();

    if let Some(files) = payload.get("receipt_files").and_then(Value::as_array) {
        for fval in files {
            let Some(fp) = fval.as_str() else {
                return Err(CliError::Usage(
                    "`receipt_files` entries must be strings".to_owned(),
                ));
            };
            let raw = fs::read_to_string(fp)
                .map_err(|e| CliError::Io(format!("read receipt `{fp}`: {e}")))?;
            let parsed: Value = serde_json::from_str(&raw)
                .map_err(|e| CliError::Usage(format!("parse receipt `{fp}`: {e}")))?;
            let kind = parsed
                .get("schema")
                .and_then(Value::as_str)
                .unwrap_or("nomos.receipt.json");
            let tag = Path::new(fp)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(fp);
            all_records.extend(chunk_payload_into_fabric_fields(kind, tag, &parsed));
            files_ingested.push(fp.to_owned());
        }
    }
    if let Some(inline) = payload.get("payload") {
        let kind = payload
            .get("event_kind")
            .and_then(Value::as_str)
            .unwrap_or("nomos.inline");
        let tag = payload
            .get("source_tag")
            .and_then(Value::as_str)
            .unwrap_or("inline");
        all_records.extend(chunk_payload_into_fabric_fields(kind, tag, inline));
    }
    if all_records.is_empty() {
        return Err(CliError::Usage(
            "ingest-spindle requires non-empty `receipt_files` or `payload`".to_owned(),
        ));
    }

    if let Some(mp) = mirror_jsonl {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(mp)
            .map_err(|e| CliError::Io(format!("open mirror `{mp}`: {e}")))?;
        for rec in &all_records {
            let line = serde_json::to_string(&json!({
                "timestamp_ns": now_timestamp_ns(),
                "run_id": run_id,
                "producer": producer,
                "fields": rec,
            }))
            .map_err(|e| CliError::Io(e.to_string()))?;
            writeln!(f, "{line}").map_err(|e| CliError::Io(e.to_string()))?;
        }
    }

    let socket_live = Path::new(socket).exists();
    if !socket_live {
        if require_live {
            return Ok((
                json!({
                    "ok": false,
                    "error": format!("Spindle socket `{socket}` does not exist"),
                    "live_spindle_admitted": false,
                }),
                3,
            ));
        }
        return Ok((
            json!({
                "ok": true,
                "live_spindle_admitted": false,
                "records_emitted": all_records.len(),
                "highest_sequence_id": 0,
                "run_id": run_id,
                "producer": producer,
                "files_ingested": files_ingested,
            }),
            0,
        ));
    }

    let adapter_bin = resolve_fabric_bin("fabric-adapter");
    let mut cmd = Command::new(&adapter_bin);
    cmd.arg(socket).arg(producer);
    let run_ctx = json!({ "run_id": run_id }).to_string();
    cmd.args(["--run-context", &run_ctx]);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| CliError::Io(format!("spawn {}: {e}", adapter_bin.display())))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| CliError::Io("fabric-adapter stdin unavailable".to_owned()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| CliError::Io("fabric-adapter stdout unavailable".to_owned()))?;
    let mut reader = BufReader::new(stdout);
    let mut reply = String::new();
    let mut highest_seq = 0u64;

    for rec in &all_records {
        let frame = json!({
            "command": "record",
            "timestamp_ns": now_timestamp_ns(),
            "data": {
                "kind": "json_log",
                "fields": rec,
            },
        });
        let encoded = serde_json::to_string(&frame).map_err(|e| CliError::Io(e.to_string()))?;
        writeln!(stdin, "{encoded}").map_err(|e| CliError::Io(e.to_string()))?;
        stdin.flush().map_err(|e| CliError::Io(e.to_string()))?;
        reply.clear();
        reader
            .read_line(&mut reply)
            .map_err(|e| CliError::Io(e.to_string()))?;
        let seq = match verify_adapter_record_reply(&reply) {
            Ok(s) => s,
            Err(msg) => {
                drop(stdin);
                let _ = child.wait();
                return Ok((json!({ "ok": false, "error": msg }), 3));
            }
        };
        highest_seq = highest_seq.max(seq);
    }

    writeln!(stdin, "{{\"command\":\"flush\",\"timeout_ms\":5000}}")
        .map_err(|e| CliError::Io(e.to_string()))?;
    stdin.flush().map_err(|e| CliError::Io(e.to_string()))?;
    reply.clear();
    reader
        .read_line(&mut reply)
        .map_err(|e| CliError::Io(e.to_string()))?;
    drop(stdin);
    let status = child.wait().map_err(|e| CliError::Io(e.to_string()))?;
    if !status.success() {
        return Ok((
            json!({
                "ok": false,
                "error": format!("fabric-adapter exited with {status}"),
            }),
            3,
        ));
    }

    let inner_receipt: Value = serde_json::from_str(reply.trim()).unwrap_or(Value::Null);
    if let Some(rp) = receipt_out {
        fs::write(rp, reply.trim().as_bytes())
            .map_err(|e| CliError::Io(format!("write receipt_out `{rp}`: {e}")))?;
    }

    Ok((
        json!({
            "ok": true,
            "live_spindle_admitted": true,
            "records_emitted": all_records.len(),
            "highest_sequence_id": highest_seq,
            "run_id": run_id,
            "producer": producer,
            "files_ingested": files_ingested,
            "flush_receipt": inner_receipt,
        }),
        0,
    ))
}

/// Executes `nomos-ctl observability verify-live` against a live cloud `FabricO11y` endpoint
/// (refusing local `:17440`) and gates on `CanonicalEvidenceBarrier`.
///
/// Complexity: $O(1)$ per check plus bounded RPC latency (`timeout_secs`).
pub fn execute_observability_verify_live(payload: &Value) -> Result<(Value, u8), CliError> {
    let raw_ep = payload
        .get("endpoint")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_CLOUD_FABRIC_ENDPOINT);
    let endpoint = match normalize_cloud_endpoint(raw_ep) {
        Ok(e) => e,
        Err(msg) => return Ok((json!({ "ok": false, "error": msg }), 3)),
    };
    let cred_file = payload
        .get("credential_file")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::Usage("verify-live requires `credential_file`".to_owned()))?;
    let origin = payload
        .get("origin")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::Usage("verify-live requires `origin`".to_owned()))?;
    let authority = payload
        .get("authority")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::Usage("verify-live requires `authority`".to_owned()))?;
    let timeout_secs = payload
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(30)
        .clamp(5, 300);

    let required_record_id =
        if let Some(id) = payload.get("required_record_id").and_then(Value::as_u64) {
            id
        } else if let Some(rp) = payload.get("receipt_file").and_then(Value::as_str) {
            let raw = fs::read_to_string(rp)
                .map_err(|e| CliError::Io(format!("read receipt_file `{rp}`: {e}")))?;
            match extract_required_record_id(&raw) {
                Ok(id) => id,
                Err(msg) => return Ok((json!({ "ok": false, "error": msg }), 3)),
            }
        } else {
            return Err(CliError::Usage(
                "verify-live requires `required_record_id` or `receipt_file`".to_owned(),
            ));
        };

    let fq_bin = resolve_fabric_bin("fabric-query");
    let fabric_bin = resolve_fabric_bin("fabric");
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);

    let mut authority_match = false;
    let mut origin_enrolled = false;
    let mut canonical_frontier = 0u64;

    loop {
        let out = Command::new(&fq_bin)
            .arg("progress")
            .env("FABRIC_ENDPOINT", &endpoint)
            .env("FABRIC_CREDENTIAL_FILE", cred_file)
            .output()
            .map_err(|e| CliError::Io(format!("exec {}: {e}", fq_bin.display())))?;
        if out.status.success()
            && let Ok(prog) = serde_json::from_slice::<Value>(&out.stdout)
        {
            authority_match = prog.get("authority").and_then(Value::as_str) == Some(authority);
            if let Some(f_val) = prog
                .get("frontiers")
                .and_then(Value::as_object)
                .and_then(|m| m.get(origin))
            {
                origin_enrolled = true;
                canonical_frontier = f_val
                    .as_u64()
                    .or_else(|| f_val.as_str().and_then(|s| s.parse::<u64>().ok()))
                    .unwrap_or(0);
            }
            if authority_match && origin_enrolled && canonical_frontier >= required_record_id {
                break;
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(500));
    }

    let projection_frontier = if let Some(rp) = payload.get("receipt_file").and_then(Value::as_str)
    {
        let wait_arg = format!("{timeout_secs}s");
        let p_out = Command::new(&fabric_bin)
            .args([
                "projection-ready",
                "--target",
                "canonical",
                "--json",
                "--wait",
                &wait_arg,
                "--server-endpoint",
                &endpoint,
                "--reader-credential-file",
                cred_file,
                "--origin",
                origin,
                "--authority",
                authority,
                "--receipt",
                rp,
            ])
            .output()
            .map_err(|e| CliError::Io(format!("exec {}: {e}", fabric_bin.display())))?;
        if p_out.status.success()
            && let Ok(pj) = serde_json::from_slice::<Value>(&p_out.stdout)
        {
            let data = pj.get("data").unwrap_or(&pj);
            if data.get("status").and_then(Value::as_str) == Some("visible") {
                data.get("projection_frontier")
                    .and_then(|pf| {
                        pf.get("record_id")
                            .and_then(Value::as_u64)
                            .or_else(|| pf.as_u64())
                    })
                    .unwrap_or(canonical_frontier)
            } else {
                0
            }
        } else {
            0
        }
    } else {
        canonical_frontier
    };

    let q_req = json!({
        "version": 1,
        "query_id": deterministic_run_uuid(&format!("verify-{origin}-{required_record_id}")),
        "authority": authority,
        "scope": [origin],
        "snapshot": { origin: canonical_frontier.to_string() },
        "filter": {},
        "operation": { "operation": "list_runs" },
        "budgets": {
            "rows": 256,
            "output_bytes": 262_144,
            "scan_rows": 100_000,
            "timeout_ms": 15_000
        },
        "cursor": null
    });
    let mut q_child = Command::new(&fq_bin)
        .arg("query")
        .env("FABRIC_ENDPOINT", &endpoint)
        .env("FABRIC_CREDENTIAL_FILE", cred_file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| CliError::Io(format!("spawn {}: {e}", fq_bin.display())))?;
    if let Some(mut qin) = q_child.stdin.take() {
        let line = serde_json::to_string(&q_req).map_err(|e| CliError::Io(e.to_string()))?;
        writeln!(qin, "{line}").map_err(|e| CliError::Io(e.to_string()))?;
    }
    let q_out = q_child
        .wait_with_output()
        .map_err(|e| CliError::Io(e.to_string()))?;
    let (observed_gaps, truncated) = if q_out.status.success()
        && let Ok(qj) = serde_json::from_slice::<Value>(&q_out.stdout)
    {
        let cov = qj
            .get("response")
            .and_then(|r| r.get("coverage"))
            .or_else(|| qj.get("coverage"));
        let gaps = cov
            .and_then(|c| c.get("observed_gaps"))
            .and_then(Value::as_array)
            .map_or(1u64, |a| a.len() as u64);
        let trunc = cov
            .and_then(|c| c.get("truncated"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        (gaps, trunc)
    } else {
        (1u64, true)
    };

    let obs = EvidenceBarrierObservation {
        authority_match,
        origin_enrolled,
        observed_gaps,
        truncated,
        required_record_id,
        canonical_frontier,
        projection_frontier,
    };
    let verdict = evaluate_observability_evidence_barrier(&obs);
    let summary = json!({
        "ok": verdict.checkable,
        "endpoint": endpoint,
        "origin": origin,
        "authority": authority,
        "authority_match": authority_match,
        "origin_enrolled": origin_enrolled,
        "observed_gaps": observed_gaps,
        "truncated": truncated,
        "required_record_id": verdict.required_record_id,
        "canonical_frontier": verdict.canonical_frontier,
        "projection_frontier": verdict.projection_frontier,
        "spindle_source_uri": format_spindle_source_uri(origin, verdict.required_record_id),
        "canonical_evidence_uri": format_canonical_evidence_uri(verdict.projection_frontier),
        "checkable": verdict.checkable,
        "reject_reason": verdict.reject_reason.map(|r| r.as_str()),
    });
    Ok((summary, if verdict.checkable { 0 } else { 3 }))
}
