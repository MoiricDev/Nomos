#![forbid(unsafe_code)]
//! Persistent pure-Rust hybrid index (lexical postings + fact-keys + 64-bit concept signatures)
//! backed by SQLite WAL inside `<= 32,768 B` durable state and `<= 4,096 B` visible reads.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::hybrid_proj::{
    concept_aliases, encoder_hash, extract_concept_ids, extract_fact_keys, hamming_similarity,
    project_concept_bits,
};
use super::longmem_index::{
    MAX_SNIPPET_BYTES, RawTurn, SnippetMode, TurnCandidate, content_tokens,
    extract_relative_shift_mins, extract_snippet, parse_longmem_datetime,
};
use super::persistent_index::PersistentQueryMetrics;
use super::types::{MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES};
use crate::{VerifyError, VerifyResult};

/// Default postings bucket cap for hybrid index inside `<= 32,768 B` durable budget.
pub const DEFAULT_HYBRID_BUCKETS: usize = 2_048;
/// Minimum 64-bit Hamming similarity (`36 / 64` bits) required for concept-signature candidacy.
pub const CONCEPT_SIM_THRESHOLD: f64 = 0.5625;
const RRF_K: f64 = 60.0;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct HybridIndexStats {
    pub encoder_hash: String,
    pub bucket_count: usize,
    pub fact_key_count: usize,
    pub session_count: usize,
    pub turn_count: usize,
    pub ingestion_bytes: usize,
    pub durable_index_bytes: usize,
    pub vector_bytes: usize,
    pub fact_key_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct HybridQueryResult {
    pub candidates: Vec<TurnCandidate>,
    pub metrics: PersistentQueryMetrics,
    pub encoder_hash: String,
    pub concept_hits: usize,
    pub fact_key_hits: usize,
}

type SessionRow = (usize, String, i64, u64);
type EligibleSession = (f64, usize, String, i64);

/// Pure-Rust SQLite-WAL hybrid index combining BM25/IDF postings, fact-keys, and 8 B concept vectors.
pub struct PersistentHybridIndex {
    conn: Connection,
}

impl PersistentHybridIndex {
    pub fn open(path: &Path) -> VerifyResult<Self> { Self::init_conn(Connection::open(path)?) }
    pub fn open_in_memory() -> VerifyResult<Self> { Self::init_conn(Connection::open_in_memory()?) }

    fn init_conn(conn: Connection) -> VerifyResult<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;
             CREATE TABLE IF NOT EXISTS hi_meta(key TEXT PRIMARY KEY, val TEXT NOT NULL) STRICT;
             CREATE TABLE IF NOT EXISTS hi_sessions(sid_idx INTEGER PRIMARY KEY, session_id TEXT NOT NULL UNIQUE, sess_min INTEGER NOT NULL, turn_count INTEGER NOT NULL, concept_sig INTEGER NOT NULL) STRICT;
             CREATE TABLE IF NOT EXISTS hi_postings(bucket INTEGER PRIMARY KEY, doc_mask BLOB NOT NULL) STRICT;
             CREATE TABLE IF NOT EXISTS hi_fact_keys(fact_key TEXT PRIMARY KEY, doc_mask BLOB NOT NULL) STRICT;
             CREATE TABLE IF NOT EXISTS hi_archive_turns(sid_idx INTEGER NOT NULL, turn_idx INTEGER NOT NULL, role TEXT NOT NULL, content TEXT NOT NULL, PRIMARY KEY(sid_idx, turn_idx)) STRICT;",
        )?;
        Ok(Self { conn })
    }

    /// Ingest sessions into durable hybrid tables strictly bounded to `durable_budget.min(32_768)`.
    pub fn ingest_sessions(
        &mut self, sessions: &[(String, String, &[RawTurn])], durable_budget: usize, encoder_salt: &str,
    ) -> VerifyResult<HybridIndexStats> {
        let (budget, enc_hash) = (durable_budget.min(MAX_DURABLE_STATE_BYTES), encoder_hash(encoder_salt));
        let (session_count, vector_bytes) = (sessions.len(), sessions.len() * 8);
        let (mut seen_ids, mut parsed) = (BTreeSet::new(), Vec::with_capacity(session_count));
        let mut meta_bytes = 40 + enc_hash.len() + encoder_salt.len() + vector_bytes;
        let (mut ingestion_bytes, mut turn_count) = (0usize, 0usize);

        for (sid, dt, turns) in sessions {
            if sid.is_empty() || !seen_ids.insert(sid.as_str()) {
                return Err(VerifyError::InvalidInput(format!("invalid or duplicate session_id: {sid:?}")));
            }
            let sess_min = parse_longmem_datetime(dt)?;
            meta_bytes += sid.len() + 20;
            ingestion_bytes += sid.len() + dt.len();
            let mut joined = String::new();
            for turn in *turns {
                turn_count += 1;
                ingestion_bytes += turn.role.len() + turn.content.len();
                joined.push_str(&turn.content);
                joined.push('\n');
            }
            parsed.push((sid.as_str(), sess_min, *turns, project_concept_bits(&joined, encoder_salt)));
        }
        let mask_bytes = session_count.div_ceil(8).max(1);
        let row_bytes = 2 + mask_bytes;
        if meta_bytes + 64 * row_bytes > budget {
            return Err(VerifyError::InvalidInput(format!("durable hybrid index budget exceeded: need {} B > limit {} B", meta_bytes + 64 * row_bytes, budget)));
        }
        let (fact_keys, fact_key_bytes) = build_fact_keys(&parsed, mask_bytes, budget.saturating_sub(meta_bytes), row_bytes);
        let bucket_count = (budget.saturating_sub(meta_bytes + fact_key_bytes) / row_bytes).min(DEFAULT_HYBRID_BUCKETS);
        let mut postings: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
        for (s_idx, &(_, _, turns, _)) in parsed.iter().enumerate() {
            let mut s_toks = BTreeSet::new();
            for turn in turns { s_toks.extend(content_tokens(&turn.content)); }
            for tok in s_toks {
                let m = postings.entry(token_bucket(&tok, bucket_count)).or_insert_with(|| vec![0u8; mask_bytes]);
                m[s_idx / 8] |= 1u8 << (s_idx % 8);
            }
        }
        let durable_index_bytes = meta_bytes + fact_key_bytes + postings.len() * row_bytes;
        if durable_index_bytes > budget {
            return Err(VerifyError::InvalidInput(format!("durable hybrid index budget exceeded: {durable_index_bytes} B > {budget} B")));
        }
        let fact_key_count = fact_keys.len();
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch("DELETE FROM hi_meta; DELETE FROM hi_sessions; DELETE FROM hi_postings; DELETE FROM hi_fact_keys; DELETE FROM hi_archive_turns;")?;
        for (s_idx, &(sid, sess_min, turns, sig)) in parsed.iter().enumerate() {
            tx.execute("INSERT INTO hi_sessions(sid_idx, session_id, sess_min, turn_count, concept_sig) VALUES(?1, ?2, ?3, ?4, ?5)",
                params![s_idx as i64, sid, sess_min, turns.len() as i64, sig as i64])?;
            for (t_idx, turn) in turns.iter().enumerate() {
                tx.execute("INSERT INTO hi_archive_turns(sid_idx, turn_idx, role, content) VALUES(?1, ?2, ?3, ?4)",
                    params![s_idx as i64, t_idx as i64, turn.role, turn.content])?;
            }
        }
        for (&b, m) in &postings { tx.execute("INSERT INTO hi_postings(bucket, doc_mask) VALUES(?1, ?2)", params![b as i64, m.as_slice()])?; }
        for (fk, m) in &fact_keys { tx.execute("INSERT INTO hi_fact_keys(fact_key, doc_mask) VALUES(?1, ?2)", params![fk, m.as_slice()])?; }
        for (k, v) in [
            ("encoder_hash", enc_hash.clone()), ("encoder_salt", encoder_salt.to_string()), ("bucket_count", bucket_count.to_string()),
            ("fact_key_count", fact_key_count.to_string()), ("session_count", session_count.to_string()), ("turn_count", turn_count.to_string()),
            ("ingestion_bytes", ingestion_bytes.to_string()), ("durable_index_bytes", durable_index_bytes.to_string()),
            ("vector_bytes", vector_bytes.to_string()), ("fact_key_bytes", fact_key_bytes.to_string()),
        ] { tx.execute("INSERT INTO hi_meta(key, val) VALUES(?1, ?2)", params![k, v])?; }
        tx.commit()?;
        Ok(HybridIndexStats {
            encoder_hash: enc_hash, bucket_count, fact_key_count, session_count, turn_count,
            ingestion_bytes, durable_index_bytes, vector_bytes, fact_key_bytes,
        })
    }

    pub fn stats(&self) -> VerifyResult<HybridIndexStats> {
        Ok(HybridIndexStats {
            encoder_hash: self.read_meta_str("encoder_hash")?, bucket_count: self.read_meta_usize("bucket_count")?,
            fact_key_count: self.read_meta_usize("fact_key_count")?, session_count: self.read_meta_usize("session_count")?,
            turn_count: self.read_meta_usize("turn_count")?, ingestion_bytes: self.read_meta_usize("ingestion_bytes")?,
            durable_index_bytes: self.read_meta_usize("durable_index_bytes")?, vector_bytes: self.read_meta_usize("vector_bytes")?,
            fact_key_bytes: self.read_meta_usize("fact_key_bytes")?,
        })
    }

    /// Check whether the persisted index matches the expected `encoder_salt` projection hash.
    pub fn verify_encoder_hash(&self, expected_salt: &str) -> VerifyResult<bool> {
        Ok(self.read_meta_str("encoder_hash")? == encoder_hash(expected_salt))
    }

    /// Execute RRF-fused hybrid retrieval touching only postings, fact-keys, 8 B vectors, and top-K archive sessions.
    pub fn query(
        &self, question: &str, question_date_end: Option<i64>, use_dates: bool,
        top_sessions: usize, top_k: usize, snippet_mode: SnippetMode,
    ) -> VerifyResult<HybridQueryResult> {
        let (stats, salt) = (self.stats()?, self.read_meta_str("encoder_salt")?);
        let (q_toks, q_concepts, q_facts) = (content_tokens(question), extract_concept_ids(question), extract_fact_keys(question));
        let (eligible, q_index_bytes, concept_hits, fact_key_hits) = self.select_candidate_sessions(
            &stats, &q_toks, &q_facts, project_concept_bits(question, &salt), question_date_end, use_dates, top_sessions.max(1),
        )?;

        let (mut fetched, mut df) = (Vec::new(), BTreeMap::<String, usize>::new());
        let (mut archive_turns_touched, mut archive_bytes_touched) = (0usize, 0usize);
        for &(_, s_idx, ref sid, sess_min) in &eligible {
            let mut stmt = self.conn.prepare("SELECT turn_idx, role, content FROM hi_archive_turns WHERE sid_idx = ?1 ORDER BY turn_idx")?;
            let rows = stmt.query_map([s_idx as i64], |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
            for row in rows {
                let (t_idx, role, content) = row?;
                archive_turns_touched += 1;
                archive_bytes_touched += content.len();
                let t_toks = content_tokens(&content);
                for qt in &q_toks { if t_toks.contains(qt) { *df.entry(qt.clone()).or_insert(0) += 1; } }
                fetched.push((s_idx, t_idx, sid.clone(), sess_min, role, content, t_toks));
            }
        }

        let n_docs = (fetched.len() + 1) as f64;
        let q_weights: BTreeMap<String, f64> = q_toks
            .iter().map(|qt| (qt.clone(), (n_docs / ((*df.get(qt).unwrap_or(&0) + 1) as f64)).ln() + 1.0)).collect();
        let mut snippet_weights = q_weights.clone();
        for &cid in &q_concepts {
            for &alias in concept_aliases(cid) {
                for part in alias.split('_') { snippet_weights.entry(part.to_string()).or_insert(1.5); }
            }
        }

        let mut scored: Vec<TurnCandidate> = fetched.into_iter().filter_map(|(s_idx, t_idx, sid, sess_min, role, content, t_toks)| {
            let tx = if use_dates { sess_min + (t_idx as i64) } else { (s_idx as i64) * 100 + (t_idx as i64) };
            if use_dates && let Some(q_end) = question_date_end && tx > q_end { return None; }
            let lex: f64 = q_weights.iter().filter(|(qt, _)| t_toks.contains(*qt)).map(|(_, &w)| w).sum();
            let c_ov = extract_concept_ids(&content).intersection(&q_concepts).count() as f64;
            let f_ov = extract_fact_keys(&content).intersection(&q_facts).count() as f64;
            let score = lex + 2.5 * c_ov + 4.0 * f_ov;
            if score <= 0.0 { return None; }
            let shift = if use_dates { extract_relative_shift_mins(&content.to_lowercase(), sess_min / 1440) } else { 0 };
            let snippet = extract_snippet(&content, &snippet_weights, snippet_mode, MAX_SNIPPET_BYTES);
            Some(TurnCandidate { subject: format!("t_{s_idx:02}_{t_idx:02}"), session_id: sid, valid_from: tx + shift, tx_time: tx, role, snippet, score })
        }).collect();
        scored.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.valid_from.cmp(&b.valid_from)));
        scored.truncate(top_k);
        scored.sort_by_key(|c| (c.valid_from, c.tx_time));

        let (mut bounded, mut visible_read_bytes) = (Vec::with_capacity(scored.len()), 2usize);
        for c in scored {
            let add = c.snippet.len() + c.session_id.len() + 24;
            if visible_read_bytes + add > MAX_VISIBLE_READ_BYTES { break; }
            visible_read_bytes += add;
            bounded.push(c);
        }
        Ok(HybridQueryResult {
            candidates: bounded,
            metrics: PersistentQueryMetrics {
                ingestion_bytes: stats.ingestion_bytes, durable_index_bytes: stats.durable_index_bytes,
                query_index_bytes_touched: q_index_bytes, query_archive_turns_touched: archive_turns_touched,
                query_archive_bytes_touched: archive_bytes_touched, total_world_turns: stats.turn_count,
                candidate_sessions_touched: eligible.len(), total_world_sessions: stats.session_count, visible_read_bytes,
            },
            encoder_hash: stats.encoder_hash, concept_hits, fact_key_hits,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn select_candidate_sessions(
        &self, stats: &HybridIndexStats, q_toks: &BTreeSet<String>, q_facts: &BTreeSet<String>,
        q_sig: u64, question_date_end: Option<i64>, use_dates: bool, top_sessions: usize,
    ) -> VerifyResult<(Vec<EligibleSession>, usize, usize, usize)> {
        let mut q_index_bytes = 40 + stats.encoder_hash.len();
        let mut stmt = self.conn.prepare("SELECT sid_idx, session_id, sess_min, concept_sig FROM hi_sessions ORDER BY sid_idx")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)? as u64)))?;
        let mut sessions: BTreeMap<usize, SessionRow> = BTreeMap::new();
        for row in rows {
            let (s_idx, sid, sess_min, sig) = row?;
            q_index_bytes += sid.len() + 28;
            if use_dates && let Some(q_end) = question_date_end && sess_min > q_end { continue; }
            sessions.insert(s_idx, (s_idx, sid, sess_min, sig));
        }

        let n_sess_f = (stats.session_count + 1) as f64;
        let (mut lex_scores, mut fact_scores, mut concept_scores) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let mut seen_buckets = BTreeSet::new();
        for qt in q_toks {
            let b = token_bucket(qt, stats.bucket_count);
            if !seen_buckets.insert(b) { continue; }
            if let Some(mask) = self.conn.query_row("SELECT doc_mask FROM hi_postings WHERE bucket = ?1", [b as i64], |r| r.get::<_, Vec<u8>>(0)).optional()? {
                q_index_bytes += 2 + mask.len();
                accumulate_mask_idf(&mask, &sessions, n_sess_f, &mut lex_scores);
            }
        }
        for fk in q_facts {
            if let Some(mask) = self.conn.query_row("SELECT doc_mask FROM hi_fact_keys WHERE fact_key = ?1", [fk], |r| r.get::<_, Vec<u8>>(0)).optional()? {
                q_index_bytes += fk.len() + 2 + mask.len();
                accumulate_mask_idf(&mask, &sessions, n_sess_f, &mut fact_scores);
            }
        }
        for (&s_idx, &(_, _, _, sig)) in &sessions {
            let sim = hamming_similarity(q_sig, sig);
            if sim >= CONCEPT_SIM_THRESHOLD { concept_scores.insert(s_idx, sim); }
        }

        let mut rrf = BTreeMap::new();
        for ch in [&lex_scores, &fact_scores, &concept_scores] { add_rrf_channel(ch, &mut rrf); }
        let mut ranked: Vec<_> = rrf.into_iter().filter_map(|(s_idx, rrf_s)| {
            let (_, sid, sess_min, _) = sessions.get(&s_idx)?;
            Some((rrf_s, *fact_scores.get(&s_idx).unwrap_or(&0.0), *concept_scores.get(&s_idx).unwrap_or(&0.0),
                  *lex_scores.get(&s_idx).unwrap_or(&0.0), s_idx, sid.clone(), *sess_min))
        }).collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)).then_with(|| b.2.total_cmp(&a.2))
            .then_with(|| b.3.total_cmp(&a.3)).then_with(|| a.6.cmp(&b.6)).then_with(|| a.4.cmp(&b.4)));
        ranked.truncate(top_sessions);
        let eligible = ranked.into_iter().map(|(s, _, _, _, idx, sid, sm)| (s, idx, sid, sm)).collect();
        Ok((eligible, q_index_bytes, concept_scores.len(), fact_scores.len()))
    }

    fn read_meta_str(&self, key: &str) -> VerifyResult<String> {
        self.conn.query_row("SELECT val FROM hi_meta WHERE key = ?1", [key], |r| r.get(0))
            .map_err(|e| VerifyError::InvalidInput(format!("missing hi_meta {key}: {e}")))
    }

    fn read_meta_usize(&self, key: &str) -> VerifyResult<usize> {
        let raw = self.read_meta_str(key)?;
        raw.parse::<usize>().map_err(|_| VerifyError::InvalidInput(format!("invalid hi_meta {key}: {raw}")))
    }
}

fn build_fact_keys(parsed: &[(&str, i64, &[RawTurn], u64)], mask_bytes: usize, avail: usize, row_bytes: usize) -> (BTreeMap<String, Vec<u8>>, usize) {
    let mut raw: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (s_idx, &(_, _, turns, _)) in parsed.iter().enumerate() {
        let mut s_facts = BTreeSet::new();
        for turn in turns { s_facts.extend(extract_fact_keys(&turn.content)); }
        for fk in s_facts {
            let mask = raw.entry(fk).or_insert_with(|| vec![0u8; mask_bytes]);
            mask[s_idx / 8] |= 1u8 << (s_idx % 8);
        }
    }
    let cap = avail.saturating_sub(64 * row_bytes).min(avail / 2);
    let mut ranked: Vec<_> = raw.into_iter().map(|(k, m)| (mask_popcount(&m), k, m)).collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let (mut kept, mut bytes) = (BTreeMap::new(), 0usize);
    for (_, fk, mask) in ranked {
        let cost = fk.len() + 2 + mask.len();
        if bytes + cost <= cap { bytes += cost; kept.insert(fk, mask); }
    }
    (kept, bytes)
}

fn mask_popcount(mask: &[u8]) -> usize { mask.iter().map(|b| b.count_ones() as usize).sum() }

fn accumulate_mask_idf(mask: &[u8], sessions: &BTreeMap<usize, SessionRow>, n_sess_f: f64, out: &mut BTreeMap<usize, f64>) {
    let sf = mask_popcount(mask);
    if sf == 0 { return; }
    let idf = (n_sess_f / ((sf + 1) as f64)).ln() + 1.0;
    for &s_idx in sessions.keys() {
        if let Some(&byte) = mask.get(s_idx / 8) && (byte >> (s_idx % 8)) & 1 == 1 { *out.entry(s_idx).or_insert(0.0) += idf; }
    }
}

fn add_rrf_channel(scores: &BTreeMap<usize, f64>, rrf: &mut BTreeMap<usize, f64>) {
    let mut items: Vec<(usize, f64)> = scores.iter().map(|(&k, &v)| (k, v)).collect();
    items.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (rank, (s_idx, _)) in items.into_iter().enumerate() { *rrf.entry(s_idx).or_insert(0.0) += 1.0 / (RRF_K + (rank + 1) as f64); }
}

fn token_bucket(token: &str, bucket_count: usize) -> usize {
    let d = Sha256::digest(token.as_bytes());
    (u32::from_le_bytes([d[0], d[1], d[2], d[3]]) as usize) % bucket_count
}
