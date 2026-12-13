//! Two-clock (`I_V x I_T`) bitemporal support DAG store with SQLite WAL persistence.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use super::types::{
    AdmissionOutcome, AuthorityPolicy, ClockInterval, EpistemicStatus, EventKind, MemoryEvent,
    validate_identifier,
};
use crate::{VerifyError, VerifyResult};

/// Pure-Rust + SQLite two-clock versioned assertion and positive-support hypergraph engine.
pub struct TwoClockStore {
    pub(crate) conn: Connection,
}

impl TwoClockStore {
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
             CREATE TABLE IF NOT EXISTS bt_events(
                 event_id TEXT PRIMARY KEY,
                 tx_time INTEGER NOT NULL,
                 outcome TEXT NOT NULL,
                 payload_json TEXT NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS bt_quarantine(
                 seq INTEGER PRIMARY KEY AUTOINCREMENT,
                 event_id TEXT NOT NULL,
                 tx_time INTEGER NOT NULL,
                 reason TEXT NOT NULL,
                 payload_json TEXT NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS bt_assertions(
                 seq INTEGER PRIMARY KEY AUTOINCREMENT,
                 version_id TEXT UNIQUE NOT NULL,
                 assertion_id TEXT NOT NULL,
                 relation TEXT NOT NULL,
                 subject TEXT NOT NULL,
                 value TEXT NOT NULL,
                 valid_from INTEGER NOT NULL,
                 valid_to INTEGER,
                 tx_in INTEGER NOT NULL,
                 tx_out INTEGER,
                 status TEXT NOT NULL,
                 authority_key TEXT NOT NULL,
                 evidence_ref TEXT NOT NULL,
                 encoder_hash TEXT NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS bt_support_groups(
                 seq INTEGER PRIMARY KEY AUTOINCREMENT,
                 version_id TEXT UNIQUE NOT NULL,
                 group_id TEXT NOT NULL,
                 target_id TEXT NOT NULL,
                 rationale TEXT NOT NULL,
                 valid_from INTEGER NOT NULL,
                 valid_to INTEGER,
                 tx_in INTEGER NOT NULL,
                 tx_out INTEGER,
                 status TEXT NOT NULL,
                 authority_key TEXT NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS bt_support_members(
                 group_version_id TEXT NOT NULL REFERENCES bt_support_groups(version_id),
                 premise_id TEXT NOT NULL,
                 valid_from INTEGER NOT NULL,
                 valid_to INTEGER,
                 tx_in INTEGER NOT NULL,
                 tx_out INTEGER,
                 PRIMARY KEY(group_version_id, premise_id)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS bt_withdrawals(
                 seq INTEGER PRIMARY KEY AUTOINCREMENT,
                 version_id TEXT UNIQUE NOT NULL,
                 node_id TEXT NOT NULL,
                 reason TEXT NOT NULL,
                 valid_from INTEGER NOT NULL,
                 valid_to INTEGER,
                 tx_in INTEGER NOT NULL,
                 tx_out INTEGER,
                 authority_key TEXT NOT NULL
             ) STRICT;",
        )?;
        Ok(Self { conn })
    }

    pub fn recompute_from_log(events: &[MemoryEvent], policy: &AuthorityPolicy) -> VerifyResult<Self> {
        let mut store = Self::open_in_memory()?;
        for ev in events {
            store.apply_event(ev, policy)?;
        }
        Ok(store)
    }

    pub fn apply_event(&mut self, ev: &MemoryEvent, policy: &AuthorityPolicy) -> VerifyResult<AdmissionOutcome> {
        validate_identifier(&ev.event_id, "event_id")?;
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(prev) = Self::find_event(&tx, &ev.event_id)? {
            tx.commit()?;
            let _ = prev;
            return Ok(AdmissionOutcome::DuplicateIgnored);
        }
        let payload = serde_json::to_string(ev).map_err(|e| VerifyError::InvalidInput(e.to_string()))?;
        let outcome = Self::dispatch_event(&tx, ev, policy, &payload)?;
        tx.execute(
            "INSERT INTO bt_events(event_id, tx_time, outcome, payload_json) VALUES(?1, ?2, ?3, ?4)",
            params![ev.event_id, ev.tx_time, outcome.as_str(), payload],
        )?;
        tx.commit()?;
        Ok(outcome)
    }

    fn find_event(tx: &Transaction<'_>, event_id: &str) -> VerifyResult<Option<String>> {
        Ok(tx
            .query_row("SELECT outcome FROM bt_events WHERE event_id = ?1", params![event_id], |r| r.get(0))
            .optional()?)
    }

    fn quarantine(tx: &Transaction<'_>, ev: &MemoryEvent, reason: &str, payload: &str) -> VerifyResult<()> {
        tx.execute(
            "INSERT INTO bt_quarantine(event_id, tx_time, reason, payload_json) VALUES(?1, ?2, ?3, ?4)",
            params![ev.event_id, ev.tx_time, reason, payload],
        )?;
        Ok(())
    }

    fn dispatch_event(
        tx: &Transaction<'_>,
        ev: &MemoryEvent,
        policy: &AuthorityPolicy,
        payload: &str,
    ) -> VerifyResult<AdmissionOutcome> {
        match &ev.kind {
            EventKind::IrrelevantNote { .. } => Ok(AdmissionOutcome::IgnoredNoise),
            EventKind::AssertFact {
                assertion_id, relation, subject, value, valid_from, valid_to,
                status, authority_key, evidence_ref, encoder_hash,
            } => {
                validate_identifier(assertion_id, "assertion_id")?;
                ClockInterval::bounded(*valid_from, *valid_to)?;
                if !status.is_grounded() {
                    Self::quarantine(tx, ev, "imagined_not_admitted", payload)?;
                    return Ok(AdmissionOutcome::QuarantinedImagined);
                }
                if !policy.is_authorized(relation, authority_key) {
                    Self::quarantine(tx, ev, "unauthorized_source", payload)?;
                    return Ok(AdmissionOutcome::QuarantinedUnauthorized);
                }
                Self::insert_assertion(
                    tx, &ev.event_id, assertion_id, relation, subject, value, *valid_from, *valid_to,
                    ev.tx_time, *status, authority_key, evidence_ref, encoder_hash,
                )?;
                Ok(AdmissionOutcome::Admitted)
            }
            EventKind::CorrectFact {
                target_assertion_id, new_version_id, relation, subject, value,
                valid_from, valid_to, status, authority_key, evidence_ref, encoder_hash,
            } => {
                validate_identifier(target_assertion_id, "target_assertion_id")?;
                validate_identifier(new_version_id, "new_version_id")?;
                ClockInterval::bounded(*valid_from, *valid_to)?;
                if !status.is_grounded() {
                    Self::quarantine(tx, ev, "imagined_not_admitted", payload)?;
                    return Ok(AdmissionOutcome::QuarantinedImagined);
                }
                if !policy.is_authorized(relation, authority_key) {
                    Self::quarantine(tx, ev, "unauthorized_source", payload)?;
                    return Ok(AdmissionOutcome::QuarantinedUnauthorized);
                }
                tx.execute(
                    "UPDATE bt_assertions SET tx_out = ?1 WHERE assertion_id = ?2 AND tx_in < ?1 AND tx_out IS NULL",
                    params![ev.tx_time, target_assertion_id],
                )?;
                Self::insert_assertion(
                    tx, new_version_id, target_assertion_id, relation, subject, value,
                    *valid_from, *valid_to, ev.tx_time, *status, authority_key, evidence_ref, encoder_hash,
                )?;
                Ok(AdmissionOutcome::Admitted)
            }
            EventKind::AddSupportGroup {
                version_id, group_id, target_id, rationale, premises,
                valid_from, valid_to, status, authority_key,
            } => Self::handle_group_event(
                tx, ev, policy, payload, None, version_id, group_id, target_id, rationale,
                premises, *valid_from, *valid_to, *status, authority_key,
            ),
            EventKind::CorrectSupportGroup {
                target_group_id, new_version_id, target_id, rationale, premises,
                valid_from, valid_to, status, authority_key,
            } => Self::handle_group_event(
                tx, ev, policy, payload, Some(target_group_id), new_version_id, target_group_id,
                target_id, rationale, premises, *valid_from, *valid_to, *status, authority_key,
            ),
            EventKind::WithdrawNode {
                version_id, node_id, reason, valid_from, valid_to, authority_key,
            } => {
                validate_identifier(node_id, "node_id")?;
                validate_identifier(version_id, "version_id")?;
                ClockInterval::bounded(*valid_from, *valid_to)?;
                if !policy.is_authorized("__withdraw__", authority_key)
                    && !policy.global_trusted.contains(authority_key)
                {
                    Self::quarantine(tx, ev, "unauthorized_withdrawal", payload)?;
                    return Ok(AdmissionOutcome::QuarantinedUnauthorized);
                }
                tx.execute(
                    "INSERT INTO bt_withdrawals(version_id, node_id, reason, valid_from, valid_to, tx_in, tx_out, authority_key)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)",
                    params![version_id, node_id, reason, valid_from, valid_to, ev.tx_time, authority_key],
                )?;
                Ok(AdmissionOutcome::Admitted)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_assertion(
        tx: &Transaction<'_>,
        version_id: &str,
        assertion_id: &str,
        relation: &str,
        subject: &str,
        value: &str,
        valid_from: i64,
        valid_to: Option<i64>,
        tx_in: i64,
        status: EpistemicStatus,
        authority_key: &str,
        evidence_ref: &str,
        encoder_hash: &str,
    ) -> VerifyResult<()> {
        tx.execute(
            "INSERT INTO bt_assertions(version_id, assertion_id, relation, subject, value, valid_from, valid_to, tx_in, tx_out, status, authority_key, evidence_ref, encoder_hash)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?10, ?11, ?12)",
            params![version_id, assertion_id, relation, subject, value, valid_from, valid_to, tx_in, status.as_str(), authority_key, evidence_ref, encoder_hash],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_group_event(
        tx: &Transaction<'_>,
        ev: &MemoryEvent,
        policy: &AuthorityPolicy,
        payload: &str,
        supersede_group_id: Option<&str>,
        version_id: &str,
        group_id: &str,
        target_id: &str,
        rationale: &str,
        premises: &[String],
        valid_from: i64,
        valid_to: Option<i64>,
        status: EpistemicStatus,
        authority_key: &str,
    ) -> VerifyResult<AdmissionOutcome> {
        validate_identifier(version_id, "version_id")?;
        validate_identifier(group_id, "group_id")?;
        validate_identifier(target_id, "target_id")?;
        for p in premises {
            validate_identifier(p, "premise_id")?;
        }
        ClockInterval::bounded(valid_from, valid_to)?;
        if !status.is_grounded() {
            Self::quarantine(tx, ev, "imagined_not_admitted", payload)?;
            return Ok(AdmissionOutcome::QuarantinedImagined);
        }
        if !policy.is_authorized("__support__", authority_key)
            && !policy.global_trusted.contains(authority_key)
        {
            Self::quarantine(tx, ev, "unauthorized_support", payload)?;
            return Ok(AdmissionOutcome::QuarantinedUnauthorized);
        }
        if let Some(old_id) = supersede_group_id {
            tx.execute(
                "UPDATE bt_support_groups SET tx_out = ?1 WHERE group_id = ?2 AND tx_in < ?1 AND tx_out IS NULL",
                params![ev.tx_time, old_id],
            )?;
            tx.execute(
                "UPDATE bt_support_members SET tx_out = ?1 WHERE group_version_id IN (SELECT version_id FROM bt_support_groups WHERE group_id = ?2) AND tx_in < ?1 AND tx_out IS NULL",
                params![ev.tx_time, old_id],
            )?;
        }
        tx.execute(
            "INSERT INTO bt_support_groups(version_id, group_id, target_id, rationale, valid_from, valid_to, tx_in, tx_out, status, authority_key)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9)",
            params![version_id, group_id, target_id, rationale, valid_from, valid_to, ev.tx_time, status.as_str(), authority_key],
        )?;
        for premise in premises {
            tx.execute(
                "INSERT INTO bt_support_members(group_version_id, premise_id, valid_from, valid_to, tx_in, tx_out)
                 VALUES(?1, ?2, ?3, ?4, ?5, NULL)",
                params![version_id, premise, valid_from, valid_to, ev.tx_time],
            )?;
        }
        Ok(AdmissionOutcome::Admitted)
    }
}
