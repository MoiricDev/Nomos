//! Date-aware append-only bitemporal (`I_V x I_T`) KV journal baseline for Study X-42.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::engine_query::build_bounded_answer;
use super::types::{
    AdmissionOutcome, AssertionRecord, AuthorityPolicy, ClockInterval, EpistemicStatus, EventKind,
    MemoryEvent, MemoryQuery, QueryAnswer, QueryKind, WithdrawalRecord, validate_identifier,
};
use crate::VerifyResult;

/// Date-aware target presence row without recursive premise closure.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DeclaredTarget {
    pub group_id: String,
    pub target_id: String,
    pub valid: ClockInterval,
    pub tx: ClockInterval,
    pub status: EpistemicStatus,
}

/// Competent date-aware append-only bitemporal KV journal without recursive support closure.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BitemporalKvJournal {
    seen_events: BTreeMap<String, AdmissionOutcome>,
    entries: Vec<AssertionRecord>,
    withdrawals: Vec<WithdrawalRecord>,
    declared_targets: Vec<DeclaredTarget>,
    quarantined_events: usize,
    next_seq: i64,
}

#[derive(Serialize)]
struct KvDurableSnapshot<'a> {
    entries: &'a [AssertionRecord],
    withdrawals: &'a [WithdrawalRecord],
    declared_targets: &'a [DeclaredTarget],
}

impl BitemporalKvJournal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn recompute_from_log(events: &[MemoryEvent], policy: &AuthorityPolicy) -> VerifyResult<Self> {
        let mut journal = Self::new();
        for ev in events {
            journal.apply_event(ev, policy)?;
        }
        Ok(journal)
    }

    pub fn apply_event(&mut self, ev: &MemoryEvent, policy: &AuthorityPolicy) -> VerifyResult<AdmissionOutcome> {
        validate_identifier(&ev.event_id, "event_id")?;
        if self.seen_events.contains_key(&ev.event_id) {
            return Ok(AdmissionOutcome::DuplicateIgnored);
        }
        let outcome = match &ev.kind {
            EventKind::IrrelevantNote { .. } => AdmissionOutcome::IgnoredNoise,
            EventKind::AssertFact {
                assertion_id, relation, subject, value, valid_from, valid_to,
                status, authority_key, evidence_ref, encoder_hash,
            } => {
                validate_identifier(assertion_id, "assertion_id")?;
                let valid = ClockInterval::bounded(*valid_from, *valid_to)?;
                if !status.is_grounded() {
                    self.quarantined_events += 1;
                    AdmissionOutcome::QuarantinedImagined
                } else if !policy.is_authorized(relation, authority_key) {
                    self.quarantined_events += 1;
                    AdmissionOutcome::QuarantinedUnauthorized
                } else {
                    self.push_entry(
                        ev.event_id.clone(), assertion_id.clone(), relation.clone(), subject.clone(),
                        value.clone(), valid, ev.tx_time, *status, authority_key.clone(),
                        evidence_ref.clone(), encoder_hash.clone(),
                    );
                    AdmissionOutcome::Admitted
                }
            }
            EventKind::CorrectFact {
                target_assertion_id, new_version_id, relation, subject, value,
                valid_from, valid_to, status, authority_key, evidence_ref, encoder_hash,
            } => {
                validate_identifier(target_assertion_id, "target_assertion_id")?;
                validate_identifier(new_version_id, "new_version_id")?;
                let valid = ClockInterval::bounded(*valid_from, *valid_to)?;
                if !status.is_grounded() {
                    self.quarantined_events += 1;
                    AdmissionOutcome::QuarantinedImagined
                } else if !policy.is_authorized(relation, authority_key) {
                    self.quarantined_events += 1;
                    AdmissionOutcome::QuarantinedUnauthorized
                } else {
                    for rec in &mut self.entries {
                        if rec.assertion_id == *target_assertion_id && rec.tx.start < ev.tx_time && rec.tx.end.is_none() {
                            rec.tx.end = Some(ev.tx_time);
                        }
                    }
                    self.push_entry(
                        new_version_id.clone(), target_assertion_id.clone(), relation.clone(),
                        subject.clone(), value.clone(), valid, ev.tx_time, *status,
                        authority_key.clone(), evidence_ref.clone(), encoder_hash.clone(),
                    );
                    AdmissionOutcome::Admitted
                }
            }
            EventKind::AddSupportGroup {
                group_id, target_id, valid_from, valid_to, status, authority_key, ..
            } => {
                validate_identifier(group_id, "group_id")?;
                validate_identifier(target_id, "target_id")?;
                let valid = ClockInterval::bounded(*valid_from, *valid_to)?;
                if !status.is_grounded() {
                    self.quarantined_events += 1;
                    AdmissionOutcome::QuarantinedImagined
                } else if !policy.is_authorized("__support__", authority_key)
                    && !policy.global_trusted.contains(authority_key)
                {
                    self.quarantined_events += 1;
                    AdmissionOutcome::QuarantinedUnauthorized
                } else {
                    self.declared_targets.push(DeclaredTarget {
                        group_id: group_id.clone(),
                        target_id: target_id.clone(),
                        valid,
                        tx: ClockInterval::open_from(ev.tx_time),
                        status: *status,
                    });
                    AdmissionOutcome::Admitted
                }
            }
            EventKind::CorrectSupportGroup {
                target_group_id, target_id, valid_from, valid_to, status, authority_key, ..
            } => {
                validate_identifier(target_group_id, "target_group_id")?;
                validate_identifier(target_id, "target_id")?;
                let valid = ClockInterval::bounded(*valid_from, *valid_to)?;
                if !status.is_grounded() {
                    self.quarantined_events += 1;
                    AdmissionOutcome::QuarantinedImagined
                } else if !policy.is_authorized("__support__", authority_key)
                    && !policy.global_trusted.contains(authority_key)
                {
                    self.quarantined_events += 1;
                    AdmissionOutcome::QuarantinedUnauthorized
                } else {
                    for d in &mut self.declared_targets {
                        if d.group_id == *target_group_id && d.tx.start < ev.tx_time && d.tx.end.is_none() {
                            d.tx.end = Some(ev.tx_time);
                        }
                    }
                    self.declared_targets.push(DeclaredTarget {
                        group_id: target_group_id.clone(),
                        target_id: target_id.clone(),
                        valid,
                        tx: ClockInterval::open_from(ev.tx_time),
                        status: *status,
                    });
                    AdmissionOutcome::Admitted
                }
            }
            EventKind::WithdrawNode {
                version_id, node_id, reason, valid_from, valid_to, authority_key,
            } => {
                validate_identifier(node_id, "node_id")?;
                validate_identifier(version_id, "version_id")?;
                let valid = ClockInterval::bounded(*valid_from, *valid_to)?;
                if !policy.is_authorized("__withdraw__", authority_key)
                    && !policy.global_trusted.contains(authority_key)
                {
                    self.quarantined_events += 1;
                    AdmissionOutcome::QuarantinedUnauthorized
                } else {
                    self.next_seq += 1;
                    self.withdrawals.push(WithdrawalRecord {
                        seq: self.next_seq,
                        version_id: version_id.clone(),
                        node_id: node_id.clone(),
                        reason: reason.clone(),
                        valid,
                        tx: ClockInterval::open_from(ev.tx_time),
                        authority_key: authority_key.clone(),
                    });
                    AdmissionOutcome::Admitted
                }
            }
        };
        self.seen_events.insert(ev.event_id.clone(), outcome);
        Ok(outcome)
    }

    #[allow(clippy::too_many_arguments)]
    fn push_entry(
        &mut self,
        version_id: String,
        assertion_id: String,
        relation: String,
        subject: String,
        value: String,
        valid: ClockInterval,
        tx_in: i64,
        status: EpistemicStatus,
        authority_key: String,
        evidence_ref: String,
        encoder_hash: String,
    ) {
        self.next_seq += 1;
        self.entries.push(AssertionRecord {
            seq: self.next_seq,
            version_id,
            assertion_id,
            relation,
            subject,
            value,
            valid,
            tx: ClockInterval::open_from(tx_in),
            status,
            authority_key,
            evidence_ref,
            encoder_hash,
        });
    }

    pub fn is_withdrawn(&self, node_id: &str, as_of_v: i64, as_of_t: i64) -> bool {
        self.withdrawals.iter().any(|w| {
            w.node_id == node_id && w.valid.contains(as_of_v) && w.tx.contains(as_of_t)
        })
    }

    pub fn durable_state_bytes(&self) -> usize {
        let snap = KvDurableSnapshot {
            entries: &self.entries,
            withdrawals: &self.withdrawals,
            declared_targets: &self.declared_targets,
        };
        serde_json::to_vec(&snap).map(|v| v.len()).unwrap_or(usize::MAX)
    }

    pub fn quarantine_count(&self) -> usize {
        self.quarantined_events
    }

    pub fn query(&self, q: &MemoryQuery) -> VerifyResult<QueryAnswer> {
        let eff_t = q.question_date.map_or(q.as_of_t, |qd| q.as_of_t.min(qd));
        let eff_v = q.question_date.map_or(q.as_of_v, |qd| q.as_of_v.min(qd));
        let durable_bytes = self.durable_state_bytes();

        if q.kind == QueryKind::IsLive {
            let target = q.target_id.as_deref().unwrap_or(&q.subject);
            let has_record = self.declared_targets.iter().any(|d| {
                d.target_id == target
                    && d.valid.contains(eff_v)
                    && d.tx.contains(eff_t)
                    && (q.include_imagined || d.status.is_grounded())
            }) || self.entries.iter().any(|e| {
                e.assertion_id == target
                    && e.valid.contains(eff_v)
                    && e.tx.contains(eff_t)
                    && (q.include_imagined || e.status.is_grounded())
            });
            let is_live = has_record && !self.is_withdrawn(target, eff_v, eff_t);
            let val = Some(if is_live { "live".to_string() } else { "inactive".to_string() });
            return Ok(Self::build_answer(q, eff_v, eff_t, val, is_live, vec![target.to_string()], Vec::new(), durable_bytes));
        }

        let mut rows: Vec<&AssertionRecord> = self
            .entries
            .iter()
            .filter(|a| {
                a.relation == q.relation
                    && a.subject == q.subject
                    && a.tx.contains(eff_t)
                    && (q.include_imagined || a.status.is_grounded())
            })
            .collect();

        if q.kind == QueryKind::PreviousValue {
            rows.retain(|a| a.valid.start <= eff_v && !self.is_withdrawn(&a.assertion_id, a.valid.start, eff_t));
            rows.sort_by_key(|a| (a.valid.start, a.tx.start, a.seq));
            let mut chronological: Vec<&AssertionRecord> = Vec::new();
            for row in rows {
                if chronological.last().is_none_or(|prev| prev.value != row.value) {
                    chronological.push(row);
                }
            }
            if chronological.len() >= 2 {
                let prev = chronological[chronological.len() - 2];
                return Ok(Self::build_answer(
                    q, eff_v, eff_t, Some(prev.value.clone()), true,
                    vec![prev.assertion_id.clone()], vec![prev.evidence_ref.clone()], durable_bytes,
                ));
            }
            return Ok(Self::build_answer(q, eff_v, eff_t, None, false, Vec::new(), Vec::new(), durable_bytes));
        }

        rows.retain(|a| a.valid.contains(eff_v) && !self.is_withdrawn(&a.assertion_id, eff_v, eff_t));
        rows.sort_by_key(|a| (a.valid.start, a.tx.start, a.seq));
        if let Some(best) = rows.pop() {
            return Ok(Self::build_answer(
                q, eff_v, eff_t, Some(best.value.clone()), true,
                vec![best.assertion_id.clone()], vec![best.evidence_ref.clone()], durable_bytes,
            ));
        }
        Ok(Self::build_answer(q, eff_v, eff_t, None, false, Vec::new(), Vec::new(), durable_bytes))
    }

    #[allow(clippy::too_many_arguments)]
    fn build_answer(
        q: &MemoryQuery,
        eff_v: i64,
        eff_t: i64,
        value: Option<String>,
        is_live: bool,
        matched_ids: Vec<String>,
        evidence_refs: Vec<String>,
        durable_state_bytes: usize,
    ) -> QueryAnswer {
        build_bounded_answer(
            &q.relation,
            &q.subject,
            eff_v,
            eff_t,
            value,
            is_live,
            matched_ids,
            evidence_refs,
            durable_state_bytes,
        )
    }
}
