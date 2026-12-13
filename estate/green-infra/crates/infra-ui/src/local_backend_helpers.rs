//! Pure WAL status/log mappers, endpoint metadata, and manifest rendering for `LocalSubstrateBackend`.

use crate::snapshot::{LogEntry, TargetStatus};
use green_reconciler::engine::{WalOutcome, WalRecord};
use green_reconciler::topology::ResourceMeta;

pub(crate) fn status_from_wal(rec: Option<&WalRecord>) -> (TargetStatus, u64) {
    match rec {
        None => (TargetStatus::Planned, 0),
        Some(WalRecord::Intent { generation, .. }) => (TargetStatus::InFlight, *generation),
        Some(WalRecord::Outcome {
            generation,
            outcome,
            ..
        }) => match outcome {
            WalOutcome::Converged { .. } => (TargetStatus::Converged, *generation),
            WalOutcome::Backoff { .. } | WalOutcome::Suspect { .. } => {
                (TargetStatus::Drifted, *generation)
            }
            WalOutcome::Poisoned { .. } => (TargetStatus::Poisoned, *generation),
        },
    }
}

pub(crate) fn log_from_wal(rec: &WalRecord) -> LogEntry {
    match rec {
        WalRecord::Intent {
            urn,
            generation,
            op,
            attempt,
            ..
        } => LogEntry {
            timestamp: format!("gen {generation}"),
            urn: urn.clone(),
            level: "INTENT".into(),
            message: format!("{op:?} attempt #{attempt}"),
        },
        WalRecord::Outcome {
            urn,
            generation,
            outcome,
            ..
        } => LogEntry {
            timestamp: format!("gen {generation}"),
            urn: urn.clone(),
            level: match outcome {
                WalOutcome::Converged { .. } => "OK",
                WalOutcome::Poisoned { .. } => "ERR",
                _ => "WARN",
            }
            .into(),
            message: format!("{outcome:?}"),
        },
    }
}

pub(crate) fn hex_prefix(hash: &[u8; 32]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}",
        hash[0], hash[1], hash[2], hash[3]
    )
}

pub(crate) fn known_endpoint(urn: &str) -> Option<String> {
    match urn {
        "gcp.vm/node-ctrl" | "wg.peer/node-ctrl" => Some("[fd10:100::1]:51820".into()),
        "gcp.vm/node-vcs" | "wg.peer/node-vcs" => Some("[fd10:100::2]:51820".into()),
        "gcp.vm/node-agent-harness" | "wg.peer/node-agent-harness" => {
            Some("[fd10:100::3]:51820".into())
        }
        "gcp.vm/node-observability" | "wg.peer/node-observability" => {
            Some("[fd10:100::4]:17440".into())
        }
        "wg.peer/node-cockpit" => Some("[fd10:100::20]:51820".into()),
        "gcp.subnet/us-central1-a/ipv6-only" => Some("us-central1-a · IPV6_ONLY".into()),
        _ => None,
    }
}

pub(crate) fn runbook_file_for(urn: &str) -> Option<&'static str> {
    if urn.starts_with("gcp.sa/") || urn.starts_with("gcp.api/") {
        Some("01b-iam-impersonation.md")
    } else if urn.contains("observability") {
        Some("04-infra-ui.md")
    } else if urn.starts_with("wg.peer/") {
        Some("03-modular-boundary-core-shell.md")
    } else if urn.starts_with("drive.store/") {
        Some("06-drive-packed-store.md")
    } else if urn.starts_with("gcp.vm/") || urn.starts_with("gcp.batch/") {
        Some("07-substrate-daemons.md")
    } else {
        Some("02-four-tier-reconciler-engine.md")
    }
}

pub(crate) fn render_manifest_json(meta: &ResourceMeta, effective_hash: &[u8; 32]) -> String {
    let val = serde_json::json!({
        "urn": meta.urn,
        "kind": meta.kind.label(),
        "monthly_cents": meta.monthly_cents,
        "external_ipv6": meta.external_ipv6,
        "allow_llm_secrets": meta.allow_llm_secrets,
        "iam_roles": meta.iam_roles,
        "description": meta.description,
        "effective_spec_hash": hex_prefix(effective_hash),
    });
    serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".into())
}
