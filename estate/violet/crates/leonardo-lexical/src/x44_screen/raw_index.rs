//! Zero-stem alias `raw_world` session synthesis and `PersistentLexicalIndex` retrieval
//! bounded to `<= 32,768 B` durable / `<= 4,096 B` visible read.
#![forbid(unsafe_code)]

use anyhow::{Context, Result, bail};
use leonardo_verify::bitemporal::longmem_index::{RawTurn, SnippetMode};
use leonardo_verify::bitemporal::persistent_index::{
    DEFAULT_CANDIDATE_SESSIONS, PersistentLexicalIndex, PersistentQueryMetrics,
};
use leonardo_verify::bitemporal::types::{MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES};

use super::X44Panel;
use super::bitemporal::RootBitemporalSpec;
use super::roots::X44Root;

pub struct RawWorldValues {
    pub tier_val: i64,
    pub v_old: i64,
    pub v_new: i64,
    pub load_val: i64,
    pub quota_val: i64,
    pub b_mfa: bool,
    pub b_ver: bool,
    pub b_emg: bool,
    pub b_sbx: bool,
}

fn zero_stem_aliases(panel: X44Panel) -> [&'static str; 8] {
    match panel {
        X44Panel::PanelA => [
            "manifold notch",
            "boiler mercury",
            "head gauge",
            "loop fill",
            "latch seal",
            "probe ok",
            "hand shunt",
            "drop latch",
        ],
        X44Panel::PanelB => [
            "ward rank",
            "assay index",
            "nephron burden",
            "bag tally",
            "cosign stamp",
            "bench stamp",
            "chief waiver",
            "stat siren",
        ],
    }
}

pub fn build_raw_world_sessions(
    root: &X44Root,
    vals: &RawWorldValues,
) -> Vec<(String, String, Vec<RawTurn>)> {
    let aliases = zero_stem_aliases(root.panel);
    let cid = &root.cluster_id;
    vec![
        (
            format!("{cid}_s1"),
            "2026/05/01 (Fri) 09:00".into(),
            vec![RawTurn {
                role: "user".into(),
                content: format!(
                    "Case {cid} ({}): initial telemetry {}={}, {}={} (valid=10, tx=10), {}={}, {}={}, {}={}, {}={}, {}={}, {}={}.",
                    root.domain_context,
                    aliases[0], vals.tier_val,
                    aliases[1], vals.v_old,
                    aliases[2], vals.load_val,
                    aliases[3], vals.quota_val,
                    aliases[4], vals.b_mfa,
                    aliases[5], vals.b_ver,
                    aliases[6], vals.b_emg,
                    aliases[7], vals.b_sbx,
                ),
            }],
        ),
        (
            format!("{cid}_s2"),
            "2026/05/04 (Mon) 14:30".into(),
            vec![RawTurn {
                role: "user".into(),
                content: format!(
                    "Case {cid} ops_root backdated correction (valid=5, tx=25): {} superseded from {} to {}.",
                    aliases[1], vals.v_old, vals.v_new
                ),
            }],
        ),
        (
            format!("{cid}_s3"),
            "2026/05/05 (Tue) 11:00".into(),
            vec![RawTurn {
                role: "assistant".into(),
                content: format!(
                    "Case {cid} hypothetical drill (Imagined) and untrusted_relay rumor claimed {} reached 99; quarantined.",
                    aliases[1]
                ),
            }],
        ),
        (
            format!("{cid}_s4"),
            "2026/05/08 (Fri) 16:00".into(),
            vec![RawTurn {
                role: "user".into(),
                content: format!(
                    "Case {cid} audit log (tx=35): {} depends on {}; revoking {} withdraws support for {}.",
                    aliases[2], aliases[5], aliases[5], aliases[2]
                ),
            }],
        ),
    ]
}

/// Ingest a root's `raw_world` into `PersistentLexicalIndex` (`<= 32,768 B`), execute a bounded
/// query (`<= 4,096 B`), and render the retrieved evidence packet for `prompts_raw.json`.
pub fn retrieve_raw_evidence_packet(
    root: &X44Root,
    spec: &RootBitemporalSpec,
) -> Result<(String, PersistentQueryMetrics)> {
    let mut index = PersistentLexicalIndex::open_in_memory()
        .context("open in-memory PersistentLexicalIndex")?;
    let borrowed: Vec<(String, String, &[RawTurn])> = spec
        .raw_world_sessions
        .iter()
        .map(|(sid, dt, turns)| (sid.clone(), dt.clone(), turns.as_slice()))
        .collect();
    let stats = index
        .ingest_sessions(&borrowed, MAX_DURABLE_STATE_BYTES)
        .context("ingest raw_world sessions")?;
    if stats.durable_index_bytes > MAX_DURABLE_STATE_BYTES {
        bail!(
            "durable index {} B exceeds cap {MAX_DURABLE_STATE_BYTES} B",
            stats.durable_index_bytes
        );
    }
    let query_text = format!(
        "Case {} {} backdated correction ops_root telemetry audit",
        root.cluster_id, root.domain_context
    );
    let qres = index
        .query(
            &query_text,
            None,
            true,
            DEFAULT_CANDIDATE_SESSIONS,
            4,
            SnippetMode::QueryCenteredWindow,
        )
        .context("query PersistentLexicalIndex")?;
    if qres.metrics.visible_read_bytes > MAX_VISIBLE_READ_BYTES {
        bail!(
            "visible read {} B exceeds cap {MAX_VISIBLE_READ_BYTES} B",
            qres.metrics.visible_read_bytes
        );
    }
    if qres.candidates.is_empty() {
        bail!("PersistentLexicalIndex returned 0 candidates for {}", root.cluster_id);
    }
    let mut lines = vec![format!(
        "Retrieved Bitemporal Evidence Packet (PersistentLexicalIndex, visible={}B, durable={}B):",
        qres.metrics.visible_read_bytes, qres.metrics.durable_index_bytes
    )];
    for c in &qres.candidates {
        lines.push(format!("[{} valid={} tx={}] {}", c.session_id, c.valid_from, c.tx_time, c.snippet));
    }
    let packet = lines.join("\n");
    if packet.len() > MAX_VISIBLE_READ_BYTES {
        bail!(
            "rendered raw evidence packet {} B exceeds {MAX_VISIBLE_READ_BYTES} B",
            packet.len()
        );
    }
    Ok((packet, qres.metrics))
}
