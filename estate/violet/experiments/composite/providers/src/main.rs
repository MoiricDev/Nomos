#[allow(dead_code)]
#[path = "../../../X-16/src/case.rs"]
mod case;
mod evidence;
mod ledger;
mod packet;
mod transport;
mod xsum;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

const ARCHIVE: &str = "/data/violet/composite-v1/providers";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error(&'static str);

type ProviderResult<T> = Result<T, Error>;

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn read(path: &Path, limit: u64) -> ProviderResult<Vec<u8>> {
    let file = std::fs::File::open(path).map_err(|_| Error("input_unavailable"))?;
    if !file
        .metadata()
        .map_err(|_| Error("input_unavailable"))?
        .is_file()
    {
        return Err(Error("invalid_input_type"));
    }
    let mut data = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|_| Error("input_unavailable"))?;
    if data.len() as u64 > limit {
        return Err(Error("input_too_large"));
    }
    Ok(data)
}

fn json_bytes(value: &Value) -> Vec<u8> {
    let mut bytes = value.to_string().into_bytes();
    bytes.push(b'\n');
    bytes
}

fn invoke(packet: packet::Packet, cache_only: bool) -> ProviderResult<Value> {
    let mut identity = packet.identity();
    let frozen = matches!(
        packet.stage.as_str(),
        "qualification" | "development" | "bounded"
    );
    let ledger = ledger::CaseLedger::open(Path::new(ARCHIVE), &packet.stage, &packet.id)?;
    if let Some(prior) = ledger.existing(&identity)? {
        if frozen
            && !prior["behavior_sha256"].is_null()
            && prior["behavior_sha256"] != evidence::behavior()["behavior_sha256"]
        {
            return Err(Error("ledger_behavior_conflict"));
        }
        return Ok(prior);
    }
    if cache_only {
        return Err(Error("output_conflict"));
    }
    if frozen {
        transport::check_frozen_cli_version()?;
        identity["behavior_sha256"] = evidence::behavior()["behavior_sha256"].clone();
    }
    let request = transport::Prepared::new(&packet.schema, packet.model, packet.effort)?;
    let mut receipt = ledger.reserve(identity, packet.cap)?;
    let start = Instant::now();
    let response = request.call(&packet.prompt);
    receipt["elapsed_ms"] = json!(start.elapsed().as_millis());
    match response {
        Ok(response) => {
            receipt["thread_id"] = json!(response.id);
            receipt["usage"] = response.usage;
            if packet.validate_result(&response.result) {
                receipt["status"] = json!("completed");
                receipt["result"] = response.result;
            } else {
                receipt["status"] = json!("failed");
                receipt["error"] = json!("result_schema_mismatch");
            }
        }
        Err(Error(code)) => {
            receipt["status"] = json!("failed");
            receipt["error"] = json!(code);
        }
    }
    ledger.complete(&mut receipt)?;
    Ok(receipt)
}

fn one(stage: &str, input: &Path, output: &Path) -> ProviderResult<()> {
    let data = read(input, 96 * 1024)?;
    let value = serde_json::from_slice(&data).map_err(|_| Error("input_invalid_json"))?;
    let packet = packet::Packet::new(stage, value)?;
    let output_lock = ledger::OutputLock::acquire(Path::new(ARCHIVE), output)?;
    let mut receipt = invoke(packet, output_lock.existing)?;
    if stage == "review" {
        receipt["file_sha256"] = json!(digest(&data));
    }
    ledger::output(output, &json_bytes(&receipt))
}

fn manifest_rows(input: &Path) -> ProviderResult<Vec<Value>> {
    jsonl(&read(input, 1024 * 1024)?)
}

fn jsonl(data: &[u8]) -> ProviderResult<Vec<Value>> {
    let data = std::str::from_utf8(data).map_err(|_| Error("input_invalid_jsonl"))?;
    data.lines()
        .map(|line| serde_json::from_str(line).map_err(|_| Error("input_invalid_jsonl")))
        .collect()
}

fn unique_packets(packets: &[packet::Packet]) -> ProviderResult<()> {
    let mut ids = HashSet::new();
    if packets.iter().all(|packet| ids.insert(&packet.id)) {
        Ok(())
    } else {
        Err(Error("duplicate_batch_id"))
    }
}

fn transfer_packets(stage: &str, manifest: &Path) -> ProviderResult<Vec<(packet::Packet, String)>> {
    let cap = match stage {
        "humanevalfix" => 164,
        "swe" => 32,
        _ => return Err(Error("invalid_transfer_stage")),
    };
    let rows = manifest_rows(manifest)?;
    if rows.is_empty() || rows.len() > cap {
        return Err(Error("batch_cardinality_mismatch"));
    }
    let parent = manifest
        .canonicalize()
        .map_err(|_| Error("input_unavailable"))?;
    let parent = parent.parent().ok_or(Error("input_unavailable"))?;
    let allowed = parent.join(stage);
    if allowed
        .canonicalize()
        .map_err(|_| Error("input_unavailable"))?
        != allowed
    {
        return Err(Error("transfer_public_directory_invalid"));
    }
    let mut packets = Vec::new();
    let mut ids = HashSet::new();
    for row in rows {
        let path = row["packet"]
            .as_str()
            .ok_or(Error("transfer_manifest_invalid"))?;
        let path = parent
            .join(path)
            .canonicalize()
            .map_err(|_| Error("input_unavailable"))?;
        if path.parent() != Some(allowed.as_path()) {
            return Err(Error("transfer_packet_outside_public_directory"));
        }
        let data = read(&path, 64 * 1024)?;
        let file_sha256 = digest(&data);
        if row["packet_sha256"] != file_sha256 {
            return Err(Error("transfer_packet_digest_mismatch"));
        }
        let value = serde_json::from_slice(&data).map_err(|_| Error("input_invalid_json"))?;
        let packet = packet::Packet::new(stage, value)?;
        if row["id"] != packet.id {
            return Err(Error("transfer_packet_id_mismatch"));
        }
        if !ids.insert(packet.id.clone()) {
            return Err(Error("duplicate_batch_id"));
        }
        packets.push((packet, file_sha256));
    }
    Ok(packets)
}

fn x16_batch(stage: &str, input: &Path, output: &Path) -> ProviderResult<()> {
    let packets = x16_packets(stage, manifest_rows(input)?)?;
    let output_lock = ledger::OutputLock::acquire(Path::new(ARCHIVE), output)?;
    let rows = execute_batch(packets, output_lock.existing, |receipt| {
        prediction_row(&receipt)
    })?;
    ledger::output(output, &rows)
}

fn x16_packets(stage: &str, requests: Vec<Value>) -> ProviderResult<Vec<packet::Packet>> {
    let count = requests.len();
    match stage {
        "development" if count == 16 => (),
        "bounded" if (1..=88).contains(&count) => (),
        _ => return Err(Error("batch_cardinality_mismatch")),
    }
    let packets = requests
        .into_iter()
        .map(|value| packet::Packet::new(stage, value))
        .collect::<ProviderResult<Vec<_>>>()?;
    unique_packets(&packets)?;
    Ok(packets)
}

fn prediction_row(receipt: &Value) -> Value {
    let pool = match receipt["result"]["mask"].as_str() {
        Some(mask) if receipt["status"] == "completed" => vec![mask],
        _ => Vec::new(),
    };
    json!({"id": receipt["id"], "arm": "luna-low", "pool": pool,
        "elapsed_ms": receipt["elapsed_ms"].as_u64().unwrap_or(0)})
}

fn transfer_batch(stage: &str, manifest: &Path, output: Option<&Path>) -> ProviderResult<()> {
    let items = transfer_packets(stage, manifest)?;
    let Some(output) = output else {
        println!("Validated {} {stage} public packets", items.len());
        return Ok(());
    };
    let (packets, digests): (Vec<_>, Vec<_>) = items.into_iter().unzip();
    let mut digests = digests.into_iter();
    let output_lock = ledger::OutputLock::acquire(Path::new(ARCHIVE), output)?;
    let rows = execute_batch(packets, output_lock.existing, |mut receipt| {
        receipt["file_sha256"] = json!(digests.next().expect("one source digest per receipt"));
        receipt
    })?;
    ledger::output(output, &rows)
}

fn execute_batch(
    packets: Vec<packet::Packet>,
    cache_only: bool,
    mut row: impl FnMut(Value) -> Value,
) -> ProviderResult<Vec<u8>> {
    // Provider jobs have separate ephemeral sessions. Limit each batch to four active sessions.
    let mut rows = Vec::new();
    let mut packets = packets.into_iter();
    loop {
        let group: Vec<_> = packets.by_ref().take(4).collect();
        if group.is_empty() {
            break;
        }
        let receipts = std::thread::scope(|threads| {
            group
                .into_iter()
                .map(|packet| threads.spawn(move || invoke(packet, cache_only)))
                .collect::<Vec<_>>()
                .into_iter()
                .map(|worker| worker.join().expect("provider call panicked"))
                .collect::<ProviderResult<Vec<_>>>()
        })?;
        for receipt in receipts {
            rows.extend(json_bytes(&row(receipt)));
        }
    }
    Ok(rows)
}

fn run() -> ProviderResult<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let path = |i: usize| PathBuf::from(&args[i]);
    match args.first().and_then(|arg| arg.to_str()) {
        Some("review") if args.len() == 3 => one("review", &path(1), &path(2)),
        Some("luna") if args.len() == 4 => {
            let stage = args[1].to_str().ok_or(Error("invalid_stage"))?;
            if stage == "review" {
                return Err(Error("invalid_stage"));
            }
            one(stage, &path(2), &path(3))
        }
        Some("luna-development-block") if args.len() == 3 => {
            x16_batch("development", &path(1), &path(2))
        }
        Some("luna-bounded-block") if args.len() == 3 => x16_batch("bounded", &path(1), &path(2)),
        Some("luna-transfer-manifest") if args.len() == 4 => transfer_batch(
            args[1].to_str().ok_or(Error("invalid_stage"))?,
            &path(2),
            Some(&path(3)),
        ),
        Some("luna-validate-transfer-manifest") if args.len() == 3 => transfer_batch(
            args[1].to_str().ok_or(Error("invalid_stage"))?,
            &path(2),
            None,
        ),
        Some("luna-behavior") if args.len() == 1 => {
            println!("{}", evidence::behavior());
            Ok(())
        }
        Some("luna-xsum-behavior") if args.len() == 1 => {
            println!("{}", xsum::behavior());
            Ok(())
        }
        Some("luna-xsum-validate") if args.len() == 2 => xsum::validate(&path(1)),
        Some("luna-xsum") if args.len() == 2 => xsum::run(&path(1)),
        Some("luna-manifest") if matches!(args.len(), 8 | 9) => {
            let attempts = args
                .get(8)
                .map(PathBuf::from)
                .unwrap_or_else(|| Path::new(ARCHIVE).join("attempts"));
            let text = |index: usize| {
                args[index]
                    .to_str()
                    .ok_or(Error("invalid_manifest_argument"))
            };
            evidence::luna_manifest(evidence::ManifestRequest {
                mode: text(1)?,
                stage: text(2)?,
                block: text(3)?,
                input: &path(4),
                predictions: &path(5),
                provenance: &path(6),
                manifest: &path(7),
                attempts: &attempts,
            })
        }
        _ => Err(Error(
            "usage: runner luna STAGE INPUT OUTPUT | review INPUT OUTPUT | luna-{development,bounded}-block INPUT OUTPUT | luna-transfer-manifest STAGE INPUT OUTPUT | luna-validate-transfer-manifest STAGE INPUT | luna-behavior | luna-manifest {create,verify} {development,bounded} BLOCK PUBLIC PREDICTIONS PROVENANCE MANIFEST [ATTEMPTS_DIR] | luna-xsum-behavior | luna-xsum-validate INPUT | luna-xsum INPUT",
        )),
    }
}

fn main() {
    if let Err(Error(code)) = run() {
        eprintln!("violet provider: {code}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_manifest_checks_file_digest_and_projection_directory() {
        let root = tempfile::tempdir().unwrap();
        let stage_dir = root.path().join("humanevalfix");
        std::fs::create_dir(&stage_dir).unwrap();
        let packet = stage_dir.join("task.json");
        let manifest = root.path().join("manifest.jsonl");
        let input = b"{\"id\":\"task\",\"prompt\":\"Return the sum of x and y.\"}\n";
        std::fs::write(&packet, input).unwrap();
        let write_manifest = |sha: &str| {
            std::fs::write(
                &manifest,
                json_bytes(&json!({"id":"task","family":"fixture",
                "packet":"humanevalfix/task.json", "packet_sha256":sha})),
            )
            .unwrap();
        };
        let sha = digest(input);
        write_manifest(&sha);
        assert_eq!(
            transfer_packets("humanevalfix", &manifest).unwrap()[0].1,
            sha
        );
        write_manifest("wrong");
        assert_eq!(
            transfer_packets("humanevalfix", &manifest).err(),
            Some(Error("transfer_packet_digest_mismatch"))
        );
        let private = root.path().join("hidden.json");
        std::fs::rename(&packet, &private).unwrap();
        std::os::unix::fs::symlink(private, packet).unwrap();
        write_manifest(&sha);
        assert_eq!(
            transfer_packets("humanevalfix", &manifest).err(),
            Some(Error("transfer_packet_outside_public_directory"))
        );
    }
}
