//! Persistent pre-query date-aware inverted index backed by SQLite WAL inside `<= 32,768 B` durable state.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::longmem_index::{
    MAX_SNIPPET_BYTES, NormItem, RawTurn, SnippetMode, SourceItem, TurnCandidate,
    align_session_ids, content_tokens, extract_relative_shift_mins, extract_snippet,
    parse_longmem_datetime,
};
use super::types::{MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES};
use crate::{VerifyError, VerifyResult};

/// Default postings bucket cap ensuring index + bitemporal store stay well under `32,768 B`.
pub const DEFAULT_INDEX_BUCKETS: usize = 2_048;

/// Default maximum candidate sessions fetched from cold archive per query (zero whole-history scan).
pub const DEFAULT_CANDIDATE_SESSIONS: usize = 6;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PersistentIndexStats {
    pub bucket_count: usize,
    pub session_count: usize,
    pub turn_count: usize,
    pub ingestion_bytes: usize,
    pub durable_index_bytes: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct PersistentQueryMetrics {
    pub ingestion_bytes: usize,
    pub durable_index_bytes: usize,
    pub query_index_bytes_touched: usize,
    pub query_archive_turns_touched: usize,
    pub query_archive_bytes_touched: usize,
    pub total_world_turns: usize,
    pub candidate_sessions_touched: usize,
    pub total_world_sessions: usize,
    pub visible_read_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct PersistentQueryResult {
    pub candidates: Vec<TurnCandidate>,
    pub metrics: PersistentQueryMetrics,
}

type CandidateSession = (f64, usize, String, i64);

/// Pre-query SQLite-WAL-backed date-aware postings index bounded to `<= MAX_DURABLE_STATE_BYTES`.
pub struct PersistentLexicalIndex {
    conn: Connection,
}

impl PersistentLexicalIndex {
    pub fn open(path: &Path) -> VerifyResult<Self> { Self::init_conn(Connection::open(path)?) }
    pub fn open_in_memory() -> VerifyResult<Self> { Self::init_conn(Connection::open_in_memory()?) }

    fn init_conn(conn: Connection) -> VerifyResult<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             CREATE TABLE IF NOT EXISTS pi_meta(key TEXT PRIMARY KEY, val INTEGER NOT NULL) STRICT;
             CREATE TABLE IF NOT EXISTS pi_sessions(
                 sid_idx INTEGER PRIMARY KEY, session_id TEXT NOT NULL UNIQUE,
                 sess_min INTEGER NOT NULL, turn_count INTEGER NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS pi_postings(bucket INTEGER PRIMARY KEY, doc_mask BLOB NOT NULL) STRICT;
             CREATE TABLE IF NOT EXISTS pi_archive_turns(
                 sid_idx INTEGER NOT NULL, turn_idx INTEGER NOT NULL, role TEXT NOT NULL,
                 content TEXT NOT NULL, PRIMARY KEY(sid_idx, turn_idx)
             ) STRICT;",
        )?;
        Ok(Self { conn })
    }

    /// Ingest a LongMemEval world using verified session alignment before any question arrives.
    pub fn ingest_longmem_world(
        &mut self,
        item: &NormItem,
        src: &SourceItem,
        durable_budget: usize,
    ) -> VerifyResult<PersistentIndexStats> {
        let aligned_sids = align_session_ids(item, src)?;
        let sessions: Vec<(String, String, &[RawTurn])> = aligned_sids
            .into_iter()
            .zip(&item.haystack_dates)
            .zip(&item.haystack_sessions)
            .map(|((sid, dt), turns)| (sid, dt.clone(), turns.as_slice()))
            .collect();
        self.ingest_sessions(&sessions, durable_budget)
    }

    /// Build and persist the pre-query postings index inside `<= durable_budget <= MAX_DURABLE_STATE_BYTES`.
    pub fn ingest_sessions(
        &mut self,
        sessions: &[(String, String, &[RawTurn])],
        durable_budget: usize,
    ) -> VerifyResult<PersistentIndexStats> {
        let budget = durable_budget.min(MAX_DURABLE_STATE_BYTES);
        let session_count = sessions.len();
        let mut seen_ids = BTreeSet::new();
        let mut parsed = Vec::with_capacity(session_count);
        let (mut meta_bytes, mut ingestion_bytes, mut turn_count) = (40usize, 0usize, 0usize);

        for (sid, dt, turns) in sessions {
            if sid.is_empty() || !seen_ids.insert(sid.as_str()) {
                return Err(VerifyError::InvalidInput(format!("invalid or duplicate session_id: {sid:?}")));
            }
            let sess_min = parse_longmem_datetime(dt)?;
            meta_bytes += sid.len() + 20;
            ingestion_bytes += sid.len() + dt.len();
            for turn in *turns {
                turn_count += 1;
                ingestion_bytes += turn.role.len() + turn.content.len();
            }
            parsed.push((sid.as_str(), sess_min, *turns));
        }

        let mask_bytes = session_count.div_ceil(8).max(1);
        let row_bytes = 2 + mask_bytes;
        let max_buckets = budget.saturating_sub(meta_bytes) / row_bytes;
        if max_buckets < 64 {
            return Err(VerifyError::InvalidInput(format!(
                "durable index budget exceeded: need {} B > limit {} B",
                meta_bytes + 64 * row_bytes,
                budget
            )));
        }
        let bucket_count = max_buckets.min(DEFAULT_INDEX_BUCKETS);

        let mut postings: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
        for (s_idx, &(_, _, turns)) in parsed.iter().enumerate() {
            let mut session_tokens = BTreeSet::new();
            for turn in turns {
                session_tokens.extend(content_tokens(&turn.content));
            }
            for tok in session_tokens {
                let mask = postings.entry(token_bucket(&tok, bucket_count)).or_insert_with(|| vec![0u8; mask_bytes]);
                mask[s_idx / 8] |= 1u8 << (s_idx % 8);
            }
        }

        let durable_index_bytes = meta_bytes + postings.len() * row_bytes;
        if durable_index_bytes > budget {
            return Err(VerifyError::InvalidInput(format!(
                "durable index budget exceeded: {durable_index_bytes} B > {budget} B"
            )));
        }

        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch("DELETE FROM pi_meta; DELETE FROM pi_sessions; DELETE FROM pi_postings; DELETE FROM pi_archive_turns;")?;
        for (s_idx, &(sid, sess_min, turns)) in parsed.iter().enumerate() {
            tx.execute(
                "INSERT INTO pi_sessions(sid_idx, session_id, sess_min, turn_count) VALUES(?1, ?2, ?3, ?4)",
                params![s_idx as i64, sid, sess_min, turns.len() as i64],
            )?;
            for (t_idx, turn) in turns.iter().enumerate() {
                tx.execute(
                    "INSERT INTO pi_archive_turns(sid_idx, turn_idx, role, content) VALUES(?1, ?2, ?3, ?4)",
                    params![s_idx as i64, t_idx as i64, turn.role, turn.content],
                )?;
            }
        }
        for (&bucket, mask) in &postings {
            tx.execute("INSERT INTO pi_postings(bucket, doc_mask) VALUES(?1, ?2)", params![bucket as i64, mask.as_slice()])?;
        }
        for (k, v) in [
            ("bucket_count", bucket_count as i64),
            ("session_count", session_count as i64),
            ("turn_count", turn_count as i64),
            ("ingestion_bytes", ingestion_bytes as i64),
            ("durable_index_bytes", durable_index_bytes as i64),
        ] {
            tx.execute("INSERT INTO pi_meta(key, val) VALUES(?1, ?2)", params![k, v])?;
        }
        tx.commit()?;

        Ok(PersistentIndexStats { bucket_count, session_count, turn_count, ingestion_bytes, durable_index_bytes })
    }

    pub fn stats(&self) -> VerifyResult<PersistentIndexStats> {
        Ok(PersistentIndexStats {
            bucket_count: self.read_meta("bucket_count")?,
            session_count: self.read_meta("session_count")?,
            turn_count: self.read_meta("turn_count")?,
            ingestion_bytes: self.read_meta("ingestion_bytes")?,
            durable_index_bytes: self.read_meta("durable_index_bytes")?,
        })
    }

    /// Execute a date-aware indexed query touching ONLY matching posting buckets and top-K candidate sessions.
    pub fn query(
        &self,
        question: &str,
        question_date_end: Option<i64>,
        use_dates: bool,
        top_sessions: usize,
        top_k: usize,
        snippet_mode: SnippetMode,
    ) -> VerifyResult<PersistentQueryResult> {
        let stats = self.stats()?;
        let q_toks = content_tokens(question);
        let (eligible, q_index_bytes) = self.select_candidate_sessions(
            &stats, &q_toks, question_date_end, use_dates, top_sessions.max(1),
        )?;

        let mut fetched = Vec::new();
        let mut df: BTreeMap<String, usize> = BTreeMap::new();
        let (mut archive_turns_touched, mut archive_bytes_touched) = (0usize, 0usize);

        for &(_, s_idx, ref sid, sess_min) in &eligible {
            let mut stmt = self.conn.prepare(
                "SELECT turn_idx, role, content FROM pi_archive_turns WHERE sid_idx = ?1 ORDER BY turn_idx",
            )?;
            let rows = stmt.query_map([s_idx as i64], |r| {
                Ok((r.get::<_, i64>(0)? as usize, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?;
            for row in rows {
                let (t_idx, role, content) = row?;
                archive_turns_touched += 1;
                archive_bytes_touched += content.len();
                let t_toks = content_tokens(&content);
                for qt in &q_toks {
                    if t_toks.contains(qt) { *df.entry(qt.clone()).or_insert(0) += 1; }
                }
                fetched.push((s_idx, t_idx, sid.clone(), sess_min, role, content, t_toks));
            }
        }

        let n_docs = (fetched.len() + 1) as f64;
        let q_weights: BTreeMap<String, f64> = q_toks
            .iter()
            .map(|qt| (qt.clone(), (n_docs / ((*df.get(qt).unwrap_or(&0) + 1) as f64)).ln() + 1.0))
            .collect();
        let mut scored: Vec<TurnCandidate> = fetched
            .into_iter()
            .filter_map(|(s_idx, t_idx, sid, sess_min, role, content, t_toks)| {
                let score: f64 = q_weights.iter().filter(|(qt, _)| t_toks.contains(*qt)).map(|(_, &w)| w).sum();
                if score <= 0.0 { return None; }
                let tx = if use_dates { sess_min + (t_idx as i64) } else { (s_idx as i64) * 100 + (t_idx as i64) };
                if use_dates && let Some(q_end) = question_date_end && tx > q_end { return None; }
                let shift = if use_dates { extract_relative_shift_mins(&content.to_lowercase(), sess_min / 1440) } else { 0 };
                let snippet = extract_snippet(&content, &q_weights, snippet_mode, MAX_SNIPPET_BYTES);
                Some(TurnCandidate {
                    subject: format!("t_{s_idx:02}_{t_idx:02}"), session_id: sid, valid_from: tx + shift,
                    tx_time: tx, role, snippet, score,
                })
            })
            .collect();
        scored.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.valid_from.cmp(&b.valid_from)));
        scored.truncate(top_k);
        scored.sort_by_key(|c| (c.valid_from, c.tx_time));

        let mut bounded = Vec::with_capacity(scored.len());
        let mut visible_read_bytes = 2usize;
        for c in scored {
            let add = c.snippet.len() + c.session_id.len() + 24;
            if visible_read_bytes + add > MAX_VISIBLE_READ_BYTES { break; }
            visible_read_bytes += add;
            bounded.push(c);
        }

        Ok(PersistentQueryResult {
            candidates: bounded,
            metrics: PersistentQueryMetrics {
                ingestion_bytes: stats.ingestion_bytes,
                durable_index_bytes: stats.durable_index_bytes,
                query_index_bytes_touched: q_index_bytes,
                query_archive_turns_touched: archive_turns_touched,
                query_archive_bytes_touched: archive_bytes_touched,
                total_world_turns: stats.turn_count,
                candidate_sessions_touched: eligible.len(),
                total_world_sessions: stats.session_count,
                visible_read_bytes,
            },
        })
    }

    fn select_candidate_sessions(
        &self,
        stats: &PersistentIndexStats,
        q_toks: &BTreeSet<String>,
        question_date_end: Option<i64>,
        use_dates: bool,
        top_sessions: usize,
    ) -> VerifyResult<(Vec<CandidateSession>, usize)> {
        let mut q_index_bytes = 40usize;
        let mut session_scores: BTreeMap<usize, f64> = BTreeMap::new();
        let n_sess_f = (stats.session_count + 1) as f64;
        let mut queried_buckets = BTreeSet::new();

        for qt in q_toks {
            let b = token_bucket(qt, stats.bucket_count);
            if !queried_buckets.insert(b) { continue; }
            let mask_opt: Option<Vec<u8>> = self
                .conn
                .query_row("SELECT doc_mask FROM pi_postings WHERE bucket = ?1", [b as i64], |r| r.get(0))
                .optional()?;
            let Some(mask) = mask_opt else { continue };
            q_index_bytes += 2 + mask.len();
            let sf: usize = mask.iter().map(|byte| byte.count_ones() as usize).sum();
            if sf == 0 { continue; }
            let idf = (n_sess_f / ((sf + 1) as f64)).ln() + 1.0;
            for s_idx in 0..stats.session_count {
                if (mask[s_idx / 8] >> (s_idx % 8)) & 1 == 1 {
                    *session_scores.entry(s_idx).or_insert(0.0) += idf;
                }
            }
        }

        let mut eligible = Vec::new();
        for (s_idx, score) in session_scores {
            let (sid, sess_min): (String, i64) = self.conn.query_row(
                "SELECT session_id, sess_min FROM pi_sessions WHERE sid_idx = ?1",
                [s_idx as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            q_index_bytes += sid.len() + 20;
            if use_dates && let Some(q_end) = question_date_end && sess_min > q_end { continue; }
            eligible.push((score, s_idx, sid, sess_min));
        }
        eligible.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.3.cmp(&b.3)).then_with(|| a.1.cmp(&b.1)));
        eligible.truncate(top_sessions);
        Ok((eligible, q_index_bytes))
    }

    fn read_meta(&self, key: &str) -> VerifyResult<usize> {
        let val: i64 = self
            .conn
            .query_row("SELECT val FROM pi_meta WHERE key = ?1", [key], |r| r.get(0))
            .map_err(|e| VerifyError::InvalidInput(format!("missing pi_meta {key}: {e}")))?;
        usize::try_from(val).map_err(|_| VerifyError::InvalidInput(format!("negative pi_meta {key}: {val}")))
    }
}

fn token_bucket(token: &str, bucket_count: usize) -> usize {
    let digest = Sha256::digest(token.as_bytes());
    (u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]) as usize) % bucket_count
}
