//! Pure FabricO11y telemetry shaping and canonical progress parsing helpers for `GovernorHub`.

use crate::governor_dto::{RemoteCustodySnapshot, TelemetryResponse};
use crate::secrets_posture::SecretsPosture;
use fabric_telemetry::{FabricBundle, custody_lag};
use green_reconciler::governor::ResourceSample;
use nomos_protocol::QuicStats;
use std::collections::BTreeMap;

pub fn parse_canonical_progress(
    val: &serde_json::Value,
) -> (Option<String>, BTreeMap<String, u64>) {
    let body = val
        .get("Progress")
        .or_else(|| val.get("progress"))
        .unwrap_or(val);
    let authority = body
        .get("authority")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let mut frontiers = BTreeMap::new();
    if let Some(map) = body.get("frontiers").and_then(serde_json::Value::as_object) {
        for (origin, raw) in map {
            if let Some(seq) = raw
                .as_u64()
                .or_else(|| raw.as_str().and_then(|s| s.parse::<u64>().ok()))
            {
                frontiers.insert(origin.clone(), seq);
            }
        }
    }
    (authority, frontiers)
}

pub(crate) fn build_telemetry_response(
    bundle: Option<&FabricBundle>,
    remote: Option<&RemoteCustodySnapshot>,
    quic: QuicStats,
    secrets: SecretsPosture,
) -> TelemetryResponse {
    let snap = bundle.and_then(|b| b.snapshot.as_ref());
    let cust = bundle.and_then(|b| b.custody.as_ref());
    let top_blame = bundle
        .and_then(|b| b.blame_memory.as_ref())
        .and_then(|bl| bl.entries.first())
        .map_or_else(String::new, |e| {
            format!("{} ({} {})", e.label, e.contribution_value, e.unit_label)
        });
    let (
        canonical_endpoint,
        canonical_authority,
        canonical_online,
        canonical_frontiers,
        canonical_error,
    ) = match remote {
        Some(r) => (
            Some(r.endpoint.clone()),
            r.authority.clone(),
            r.online,
            r.frontiers.clone(),
            r.error.clone(),
        ),
        None => (
            cust.and_then(|c| c.server_endpoint.clone()),
            cust.and_then(|c| c.server_authority.clone()),
            cust.is_some_and(|c| c.server_online),
            cust.map_or_else(BTreeMap::new, |c| c.server_frontiers.clone()),
            cust.and_then(|c| c.server_error.clone()),
        ),
    };
    let local_online = bundle.is_some_and(|b| b.online);
    let source_desc = match (bundle, remote) {
        (Some(b), _) if b.online => b.source_desc.clone(),
        (_, Some(r)) if r.online => format!("fabric-query@{}", r.endpoint),
        (Some(b), _) => b.source_desc.clone(),
        (None, Some(r)) => format!("fabric-query@{}", r.endpoint),
        (None, None) => String::new(),
    };
    let custody_records = cust
        .map(|c| c.records)
        .filter(|&n| n > 0)
        .unwrap_or_else(|| {
            canonical_frontiers
                .values()
                .copied()
                .fold(0u64, u64::saturating_add)
        });
    TelemetryResponse {
        online: local_online || canonical_online,
        source_desc,
        ts_ms: snap.map_or(0, |s| s.timestamp_unix_ms),
        mem_total_bytes: snap.map_or(0, |s| s.memory.mem_total_bytes),
        mem_available_bytes: snap.map_or(0, |s| s.memory.mem_available_bytes),
        psi_cpu_avg10: snap.map_or(0.0, |s| s.psi.cpu_some.avg10),
        psi_mem_avg10: snap.map_or(0.0, |s| s.psi.memory_some.avg10),
        psi_io_avg10: snap.map_or(0.0, |s| s.psi.io_some.avg10),
        custody_records,
        watermark_lag: cust.map_or(0, custody_lag),
        top_blame,
        quic,
        canonical_endpoint,
        canonical_authority,
        canonical_online,
        canonical_frontiers,
        canonical_error,
        secrets,
    }
}

pub(crate) fn sample_from_bundle(bundle: &FabricBundle) -> ResourceSample {
    match &bundle.snapshot {
        Some(s) => {
            let total = s.memory.mem_total_bytes.max(1);
            let avail = s.memory.mem_available_bytes.min(total);
            ResourceSample {
                timestamp_ns: s.timestamp_unix_ms.saturating_mul(1_000_000),
                cpu_some_avg10_bps: ((s.psi.cpu_some.avg10 * 100.0) as u16).min(10_000),
                mem_some_avg10_bps: ((s.psi.memory_some.avg10 * 100.0) as u16).min(10_000),
                io_some_avg10_bps: ((s.psi.io_some.avg10 * 100.0) as u16).min(10_000),
                memory_used_bytes: total.saturating_sub(avail),
                memory_total_bytes: total,
                ..ResourceSample::default()
            }
        }
        None => ResourceSample {
            timestamp_ns: 0,
            memory_used_bytes: 64 * 1024 * 1024,
            memory_total_bytes: 256 * 1024 * 1024,
            ..ResourceSample::default()
        },
    }
}
