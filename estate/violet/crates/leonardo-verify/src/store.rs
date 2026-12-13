//! SQLite `BEGIN IMMEDIATE` commit store enforcing expected heads, spec/lowering pins,
//! hypergraph support-group closure `Live_R(v)`, and DAG branch-merge double-spend protection.

use std::collections::BTreeSet;
use std::path::Path;

use leonardo_core::{ContentDigest, ViolationKind, ViolationReport};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::support::{assert_support_acyclic, compute_live_nodes, sum_ancestor_spend};
use crate::{VerifyError, VerifyResult};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommitResult {
    Committed { seq: u64 },
    Duplicate { seq: u64 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommitRequest {
    pub rev_id: String,
    pub expected_parents: Vec<String>,
    pub expected_spec_root: ContentDigest,
    pub expected_epoch: u64,
    pub lowering_digest: ContentDigest,
    pub proposal_digest: ContentDigest,
    pub required_supports: Vec<String>,
    pub outcome_json: String,
    pub spend_delta: u64,
}

pub struct CommitStore {
    conn: Connection,
}

impl CommitStore {
    pub fn open(path: &Path) -> VerifyResult<Self> {
        Self::init_conn(Connection::open(path)?)
    }

    pub fn open_in_memory() -> VerifyResult<Self> {
        Self::init_conn(Connection::open_in_memory()?)
    }

    fn init_conn(conn: Connection) -> VerifyResult<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             CREATE TABLE IF NOT EXISTS spec_authority(
                 singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
                 active_spec_root TEXT NOT NULL,
                 epoch INTEGER NOT NULL,
                 lowering_registry_digest TEXT NOT NULL,
                 budget_cap INTEGER NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS revisions(
                 rev_id TEXT PRIMARY KEY,
                 seq INTEGER UNIQUE NOT NULL,
                 epoch INTEGER NOT NULL,
                 spec_root TEXT NOT NULL,
                 lowering_digest TEXT NOT NULL,
                 proposal_digest TEXT NOT NULL,
                 outcome_json TEXT NOT NULL,
                 spend_delta INTEGER NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS revision_parents(
                 child_rev TEXT NOT NULL REFERENCES revisions(rev_id),
                 parent_rev TEXT NOT NULL REFERENCES revisions(rev_id),
                 role_idx INTEGER NOT NULL,
                 PRIMARY KEY(child_rev, role_idx)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS heads(
                 rev_id TEXT PRIMARY KEY REFERENCES revisions(rev_id)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS support_groups(
                 group_id TEXT PRIMARY KEY,
                 target_id TEXT NOT NULL,
                 rationale TEXT NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS support_group_members(
                 group_id TEXT NOT NULL REFERENCES support_groups(group_id),
                 premise_id TEXT NOT NULL,
                 PRIMARY KEY(group_id, premise_id)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS withdrawals(
                 node_id TEXT PRIMARY KEY,
                 reason TEXT NOT NULL,
                 withdrawn_at_seq INTEGER NOT NULL
             ) STRICT;",
        )?;
        Ok(Self { conn })
    }

    /// Initialize genesis authority and root revision if the store is empty.
    pub fn bootstrap_genesis(
        &mut self,
        spec_root: ContentDigest,
        epoch: u64,
        lowering_digest: ContentDigest,
        budget_cap: u64,
        genesis_rev: &str,
    ) -> VerifyResult<()> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<i64> = tx
            .query_row("SELECT 1 FROM spec_authority WHERE singleton = 1", [], |r| r.get(0))
            .optional()?;
        if existing.is_some() {
            return Err(VerifyError::Sqlite("genesis already initialized".into()));
        }
        tx.execute(
            "INSERT INTO spec_authority VALUES (1, ?, ?, ?, ?)",
            params![
                spec_root.to_hex(),
                i64::try_from(epoch).unwrap(),
                lowering_digest.to_hex(),
                i64::try_from(budget_cap).unwrap(),
            ],
        )?;
        tx.execute(
            "INSERT INTO revisions VALUES (?, 0, ?, ?, ?, ?, '\"genesis\"', 0)",
            params![
                genesis_rev,
                i64::try_from(epoch).unwrap(),
                spec_root.to_hex(),
                lowering_digest.to_hex(),
                ContentDigest::ZERO.to_hex(),
            ],
        )?;
        tx.execute("INSERT INTO heads VALUES (?)", params![genesis_rev])?;
        tx.commit()?;
        Ok(())
    }

    /// Register a conjunctive support group for `target_id` (empty `premises` = authorized foundation).
    pub fn register_support_group(
        &mut self,
        group_id: &str,
        target_id: &str,
        rationale: &str,
        premises: &[&str],
    ) -> VerifyResult<()> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("INSERT INTO support_groups VALUES (?, ?, ?)", params![group_id, target_id, rationale])?;
        for &p in premises {
            if p == target_id {
                return Err(VerifyError::InvalidInput("self-loop in support group".into()));
            }
            tx.execute("INSERT INTO support_group_members VALUES (?, ?)", params![group_id, p])?;
        }
        assert_support_acyclic(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn withdraw(&mut self, node_id: &str, reason: &str) -> VerifyResult<()> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let seq: i64 = tx.query_row("SELECT coalesce(max(seq), 0) FROM revisions", [], |r| r.get(0))?;
        tx.execute("INSERT OR IGNORE INTO withdrawals VALUES (?, ?, ?)", params![node_id, reason, seq])?;
        tx.commit()?;
        Ok(())
    }

    pub fn live_nodes(&mut self) -> VerifyResult<BTreeSet<String>> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        compute_live_nodes(&tx)
    }

    pub fn active_heads(&self) -> VerifyResult<BTreeSet<String>> {
        let mut stmt = self.conn.prepare("SELECT rev_id FROM heads ORDER BY rev_id")?;
        let mut out = BTreeSet::new();
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            out.insert(row?);
        }
        Ok(out)
    }

    /// Atomically validate fences, spec/lowering pins, live support closure, and DAG spend invariant.
    pub fn commit(&mut self, req: &CommitRequest) -> VerifyResult<CommitResult> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((seq, prop, spec, low)) = tx
            .query_row(
                "SELECT seq, proposal_digest, spec_root, lowering_digest FROM revisions WHERE rev_id = ?",
                params![req.rev_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)),
            )
            .optional()?
        {
            if prop == req.proposal_digest.to_hex()
                && spec == req.expected_spec_root.to_hex()
                && low == req.lowering_digest.to_hex()
            {
                return Ok(CommitResult::Duplicate { seq: u64::try_from(seq).unwrap() });
            }
            return Err(fence_err("conflicting retry with existing rev_id", Some(&req.rev_id)));
        }

        let (active_spec, active_epoch, active_lowering, budget_cap): (String, i64, String, i64) = tx.query_row(
            "SELECT active_spec_root, epoch, lowering_registry_digest, budget_cap FROM spec_authority WHERE singleton = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        if req.expected_spec_root.to_hex() != active_spec
            || i64::try_from(req.expected_epoch).ok() != Some(active_epoch)
            || req.lowering_digest.to_hex() != active_lowering
        {
            return Err(fence_err("spec root, epoch, or lowering binding disagrees with authority", None));
        }
        if req.expected_parents.is_empty() {
            return Err(VerifyError::InvalidInput("commit requires >= 1 expected parent".into()));
        }

        let mut head_set = BTreeSet::new();
        {
            let mut stmt = tx.prepare("SELECT rev_id FROM heads")?;
            for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
                head_set.insert(row?);
            }
        }
        let mut unique_parents = BTreeSet::new();
        for p in &req.expected_parents {
            if !unique_parents.insert(p) || !head_set.contains(p) {
                return Err(fence_err(&format!("expected parent '{p}' is not an active head"), Some(p)));
            }
        }

        let live = compute_live_nodes(&tx)?;
        for sup in &req.required_supports {
            if !live.contains(sup) {
                return Err(fence_err(&format!("required support '{sup}' is withdrawn or ungrounded"), Some(sup)));
            }
        }

        let ancestor_spend = sum_ancestor_spend(&tx, &req.expected_parents)?;
        let cap_u64 = u64::try_from(budget_cap).unwrap_or(0);
        if ancestor_spend.checked_add(req.spend_delta).is_none_or(|s| s > cap_u64) {
            return Err(VerifyError::Violation(ViolationReport {
                kind: ViolationKind::DoubleSpendMerge,
                message: format!("combined spend {ancestor_spend} + {} exceeds cap {cap_u64}", req.spend_delta),
                offending_node: Some(req.rev_id.clone()),
                witness_payload: None,
            }));
        }

        let next_seq: i64 = tx.query_row("SELECT coalesce(max(seq), 0) + 1 FROM revisions", [], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO revisions VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                req.rev_id,
                next_seq,
                active_epoch,
                active_spec,
                active_lowering,
                req.proposal_digest.to_hex(),
                req.outcome_json,
                i64::try_from(req.spend_delta).map_err(|_| VerifyError::InvalidInput("spend overflow".into()))?,
            ],
        )?;
        for (idx, p) in req.expected_parents.iter().enumerate() {
            tx.execute("INSERT INTO revision_parents VALUES (?, ?, ?)", params![req.rev_id, p, i64::try_from(idx).unwrap()])?;
            tx.execute("DELETE FROM heads WHERE rev_id = ?", params![p])?;
        }
        tx.execute("INSERT INTO heads VALUES (?)", params![req.rev_id])?;
        tx.commit()?;
        Ok(CommitResult::Committed { seq: u64::try_from(next_seq).unwrap() })
    }

    pub fn fork_head_at(&mut self, rev_id: &str) -> VerifyResult<()> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: Option<i64> = tx
            .query_row("SELECT 1 FROM revisions WHERE rev_id = ?", params![rev_id], |r| r.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(VerifyError::InvalidInput("unknown revision to fork".into()));
        }
        tx.execute("INSERT OR IGNORE INTO heads VALUES (?)", params![rev_id])?;
        tx.commit()?;
        Ok(())
    }
}

fn fence_err(msg: &str, node: Option<&str>) -> VerifyError {
    VerifyError::Violation(ViolationReport {
        kind: ViolationKind::StaleFence,
        message: msg.into(),
        offending_node: node.map(str::to_string),
        witness_payload: None,
    })
}
