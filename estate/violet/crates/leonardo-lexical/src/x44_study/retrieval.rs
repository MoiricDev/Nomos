//! Bounded persistent world session retrieval (`Lexical` via `PersistentLexicalIndex`
//! and `Hybrid` via `PersistentHybridIndex`), enforcing `<= 32,768 B` durable
//! and `<= 4,096 B` visible read caps.
#![forbid(unsafe_code)]

use anyhow::{Context, Result, bail};
use leonardo_verify::bitemporal::hybrid_index::PersistentHybridIndex;
use leonardo_verify::bitemporal::longmem_index::{RawTurn, SnippetMode};
use leonardo_verify::bitemporal::persistent_index::{
    PersistentLexicalIndex, PersistentQueryMetrics,
};
use leonardo_verify::bitemporal::types::{MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES};
use serde::{Deserialize, Serialize};

use super::worlds::X44World;

pub const X44_RETRIEVAL_TOP_SESSIONS: usize = 3;
pub const X44_RETRIEVAL_TOP_K: usize = 4;
pub const X44_HYBRID_ENCODER_SALT: &str = "violet-x44-hybrid-v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalMode {
    Lexical,
    Hybrid,
}

impl RetrievalMode {
    pub const ALL: [RetrievalMode; 2] = [Self::Lexical, Self::Hybrid];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lexical => "lexical",
            Self::Hybrid => "hybrid",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorldRetrievalSummary {
    pub cluster_id: String,
    pub mode: RetrievalMode,
    pub is_synonym_world: bool,
    pub target_session_hit: bool,
    pub candidate_session_ids: Vec<String>,
    pub durable_index_bytes: usize,
    pub visible_read_bytes: usize,
    pub packet_bytes: usize,
    pub archive_turns_touched: usize,
    pub total_world_turns: usize,
}

#[derive(Clone, Debug)]
pub struct WorldRetrievalOutput {
    pub packet: String,
    pub metrics: PersistentQueryMetrics,
    pub summary: WorldRetrievalSummary,
}

/// Canonical retrieval query issued over a world's persistent index (uses ONLY declared
/// frame variable names and neutral bitemporal keywords — never synonym hints).
pub fn world_retrieval_query(world: &X44World) -> String {
    let iv = world.domain.int_vars();
    let bv = world.domain.bool_vars();
    format!(
        "policy correction {} {} {} {} {} {} {} {}",
        iv[0], iv[1], iv[2], iv[3], bv[0], bv[1], bv[2], bv[3]
    )
}

/// Ingest `world.sessions` into a persistent index (`<= 32,768 B`), retrieve bounded
/// candidate snippets (`<= 4,096 B`), and render the evidence packet.
pub fn retrieve_world_sessions(
    world: &X44World,
    mode: RetrievalMode,
) -> Result<WorldRetrievalOutput> {
    let borrowed: Vec<(String, String, &[RawTurn])> = world
        .sessions
        .iter()
        .map(|(sid, dt, turns)| (sid.clone(), dt.clone(), turns.as_slice()))
        .collect();
    let query_text = world_retrieval_query(world);

    let (candidates, metrics) = match mode {
        RetrievalMode::Lexical => run_lexical_index(&borrowed, &query_text)?,
        RetrievalMode::Hybrid => run_hybrid_index(&borrowed, &query_text)?,
    };

    if metrics.durable_index_bytes > MAX_DURABLE_STATE_BYTES {
        bail!(
            "world {} durable index {} B exceeds cap {MAX_DURABLE_STATE_BYTES} B",
            world.cluster_id, metrics.durable_index_bytes
        );
    }
    if metrics.visible_read_bytes > MAX_VISIBLE_READ_BYTES {
        bail!(
            "world {} visible read {} B exceeds cap {MAX_VISIBLE_READ_BYTES} B",
            world.cluster_id, metrics.visible_read_bytes
        );
    }

    let mut lines = vec![format!(
        "Retrieved Evidence ({}, durable={}B, visible={}B):",
        mode.as_str(),
        metrics.durable_index_bytes,
        metrics.visible_read_bytes,
    )];
    let mut candidate_session_ids = Vec::with_capacity(candidates.len());
    for c in &candidates {
        candidate_session_ids.push(c.session_id.clone());
        lines.push(format!("[{}] {}", c.session_id, c.snippet));
    }
    let packet = lines.join("\n");
    if packet.len() > MAX_VISIBLE_READ_BYTES {
        bail!(
            "world {} rendered packet {} B exceeds cap {MAX_VISIBLE_READ_BYTES} B",
            world.cluster_id, packet.len()
        );
    }

    let target_session_hit = candidate_session_ids
        .iter()
        .any(|sid| sid == &world.target_session_id);
    let summary = WorldRetrievalSummary {
        cluster_id: world.cluster_id.clone(),
        mode,
        is_synonym_world: world.is_synonym_world,
        target_session_hit,
        candidate_session_ids,
        durable_index_bytes: metrics.durable_index_bytes,
        visible_read_bytes: metrics.visible_read_bytes,
        packet_bytes: packet.len(),
        archive_turns_touched: metrics.query_archive_turns_touched,
        total_world_turns: metrics.total_world_turns,
    };

    Ok(WorldRetrievalOutput { packet, metrics, summary })
}

fn run_lexical_index(
    sessions: &[(String, String, &[RawTurn])],
    query_text: &str,
) -> Result<(
    Vec<leonardo_verify::bitemporal::longmem_index::TurnCandidate>,
    PersistentQueryMetrics,
)> {
    let mut index = PersistentLexicalIndex::open_in_memory()
        .context("open in-memory PersistentLexicalIndex")?;
    let stats = index
        .ingest_sessions(sessions, MAX_DURABLE_STATE_BYTES)
        .context("ingest world sessions into PersistentLexicalIndex")?;
    if stats.durable_index_bytes > MAX_DURABLE_STATE_BYTES {
        bail!(
            "PersistentLexicalIndex durable {} B exceeds {MAX_DURABLE_STATE_BYTES} B",
            stats.durable_index_bytes
        );
    }
    let qres = index
        .query(
            query_text,
            None,
            true,
            X44_RETRIEVAL_TOP_SESSIONS,
            X44_RETRIEVAL_TOP_K,
            SnippetMode::QueryCenteredWindow,
        )
        .context("query PersistentLexicalIndex")?;
    Ok((qres.candidates, qres.metrics))
}

fn run_hybrid_index(
    sessions: &[(String, String, &[RawTurn])],
    query_text: &str,
) -> Result<(
    Vec<leonardo_verify::bitemporal::longmem_index::TurnCandidate>,
    PersistentQueryMetrics,
)> {
    let mut index = PersistentHybridIndex::open_in_memory()
        .context("open in-memory PersistentHybridIndex")?;
    let stats = index
        .ingest_sessions(sessions, MAX_DURABLE_STATE_BYTES, X44_HYBRID_ENCODER_SALT)
        .context("ingest world sessions into PersistentHybridIndex")?;
    if stats.durable_index_bytes > MAX_DURABLE_STATE_BYTES {
        bail!(
            "PersistentHybridIndex durable {} B exceeds {MAX_DURABLE_STATE_BYTES} B",
            stats.durable_index_bytes
        );
    }
    let qres = index
        .query(
            query_text,
            None,
            true,
            X44_RETRIEVAL_TOP_SESSIONS,
            X44_RETRIEVAL_TOP_K,
            SnippetMode::QueryCenteredWindow,
        )
        .context("query PersistentHybridIndex")?;
    Ok((qres.candidates, qres.metrics))
}
