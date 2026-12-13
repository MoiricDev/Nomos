//! Query evaluation, snapshot export, and `<= 4 KiB` / `<= 32 KiB` accounting for `TwoClockStore`.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::params;
use serde::Serialize;

use super::engine::TwoClockStore;
use super::types::{
    AssertionRecord, ClockInterval, EpistemicStatus, MAX_DURABLE_STATE_BYTES,
    MAX_VISIBLE_READ_BYTES, MemoryQuery, QueryAnswer, QueryKind, SupportGroupRecord,
    WithdrawalRecord,
};
use crate::VerifyResult;

#[derive(Serialize)]
struct BoundedVisiblePacket<'a> {
    relation: &'a str,
    subject: &'a str,
    as_of_v: i64,
    as_of_t: i64,
    value: Option<&'a str>,
    is_live: bool,
    ids: &'a [String],
    evidence_refs: &'a [String],
}

/// Shared visible-read (`<= 4,096 B`) and durable-state (`<= 32,768 B`) packet builder.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_bounded_answer(
    relation: &str,
    subject: &str,
    eff_v: i64,
    eff_t: i64,
    value: Option<String>,
    is_live: bool,
    ids: Vec<String>,
    evidence_refs: Vec<String>,
    durable_state_bytes: usize,
) -> QueryAnswer {
    let packet = BoundedVisiblePacket {
        relation,
        subject,
        as_of_v: eff_v,
        as_of_t: eff_t,
        value: value.as_deref(),
        is_live,
        ids: &ids,
        evidence_refs: &evidence_refs,
    };
    let visible_read_bytes = serde_json::to_vec(&packet).map(|v| v.len()).unwrap_or(usize::MAX);
    if visible_read_bytes > MAX_VISIBLE_READ_BYTES || durable_state_bytes > MAX_DURABLE_STATE_BYTES {
        return QueryAnswer {
            value: None,
            is_live: false,
            live_assertion_ids: Vec::new(),
            visible_read_bytes,
            durable_state_bytes,
            abstained: true,
            detail: format!("budget_exceeded(read={visible_read_bytes}, durable={durable_state_bytes})"),
        };
    }
    let abstained = value.is_none();
    QueryAnswer {
        value,
        is_live,
        live_assertion_ids: ids,
        visible_read_bytes,
        durable_state_bytes,
        abstained,
        detail: "ok".to_string(),
    }
}

#[derive(Serialize)]
struct DurableSnapshot<'a> {
    assertions: &'a [AssertionRecord],
    groups: &'a [SupportGroupRecord],
    withdrawals: &'a [WithdrawalRecord],
}

impl TwoClockStore {
    pub(crate) fn active_withdrawals(&self, as_of_v: i64, as_of_t: i64) -> VerifyResult<BTreeSet<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT node_id FROM bt_withdrawals
             WHERE valid_from <= ?1 AND (valid_to IS NULL OR ?1 < valid_to)
               AND tx_in <= ?2 AND (tx_out IS NULL OR ?2 < tx_out)",
        )?;
        let rows = stmt.query_map(params![as_of_v, as_of_t], |r| r.get::<_, String>(0))?;
        let mut out = BTreeSet::new();
        for row in rows {
            out.insert(row?);
        }
        Ok(out)
    }

    pub(crate) fn active_groups(
        &self,
        as_of_v: i64,
        as_of_t: i64,
    ) -> VerifyResult<BTreeMap<String, Vec<Vec<String>>>> {
        let mut g_stmt = self.conn.prepare(
            "SELECT version_id, target_id FROM bt_support_groups
             WHERE valid_from <= ?1 AND (valid_to IS NULL OR ?1 < valid_to)
               AND tx_in <= ?2 AND (tx_out IS NULL OR ?2 < tx_out)
               AND status IN ('Observed', 'Admitted')
             ORDER BY seq ASC",
        )?;
        let mut m_stmt = self.conn.prepare(
            "SELECT premise_id FROM bt_support_members
             WHERE group_version_id = ?1
               AND valid_from <= ?2 AND (valid_to IS NULL OR ?2 < valid_to)
               AND tx_in <= ?3 AND (tx_out IS NULL OR ?3 < tx_out)
             ORDER BY premise_id ASC",
        )?;
        let groups: Vec<(String, String)> = g_stmt
            .query_map(params![as_of_v, as_of_t], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut by_target: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
        for (vid, target_id) in groups {
            let premises: Vec<String> = m_stmt
                .query_map(params![vid, as_of_v, as_of_t], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            by_target.entry(target_id).or_default().push(premises);
        }
        Ok(by_target)
    }

    pub fn query(&self, q: &MemoryQuery) -> VerifyResult<QueryAnswer> {
        let eff_t = q.question_date.map_or(q.as_of_t, |qd| q.as_of_t.min(qd));
        let eff_v = q.question_date.map_or(q.as_of_v, |qd| q.as_of_v.min(qd));
        let live_set = self.live_ids_as_of(eff_v, eff_t)?;
        let durable_bytes = self.durable_state_bytes()?;

        if q.kind == QueryKind::IsLive {
            let target = q.target_id.as_deref().unwrap_or(&q.subject);
            let is_live = live_set.contains(target);
            let val = Some(if is_live { "live".to_string() } else { "inactive".to_string() });
            return self.finish_answer(q, eff_v, eff_t, val, is_live, vec![target.to_string()], Vec::new(), durable_bytes);
        }

        let mut rows = self.fetch_subject_assertions(&q.relation, &q.subject, eff_t, q.include_imagined)?;
        if q.kind == QueryKind::PreviousValue {
            rows.retain(|a| a.valid.start <= eff_v);
            rows.sort_by_key(|a| (a.valid.start, a.tx.start, a.seq));
            let mut chronological: Vec<AssertionRecord> = Vec::new();
            for row in rows {
                if self.live_ids_as_of(row.valid.start, eff_t)?.contains(&row.assertion_id)
                    && chronological.last().is_none_or(|prev| prev.value != row.value)
                {
                    chronological.push(row);
                }
            }
            if chronological.len() >= 2 {
                let prev = &chronological[chronological.len() - 2];
                return self.finish_answer(
                    q, eff_v, eff_t, Some(prev.value.clone()), true,
                    vec![prev.assertion_id.clone()], vec![prev.evidence_ref.clone()], durable_bytes,
                );
            }
            return self.finish_answer(q, eff_v, eff_t, None, false, Vec::new(), Vec::new(), durable_bytes);
        }

        rows.retain(|a| a.valid.contains(eff_v) && live_set.contains(&a.assertion_id));
        rows.sort_by_key(|a| (a.valid.start, a.tx.start, a.seq));
        if let Some(best) = rows.pop() {
            let ev_ref = best.evidence_ref.clone();
            let id = best.assertion_id.clone();
            return self.finish_answer(
                q, eff_v, eff_t, Some(best.value), true, vec![id], vec![ev_ref], durable_bytes,
            );
        }
        self.finish_answer(q, eff_v, eff_t, None, false, Vec::new(), Vec::new(), durable_bytes)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_answer(
        &self,
        q: &MemoryQuery,
        eff_v: i64,
        eff_t: i64,
        value: Option<String>,
        is_live: bool,
        live_ids: Vec<String>,
        evidence_refs: Vec<String>,
        durable_state_bytes: usize,
    ) -> VerifyResult<QueryAnswer> {
        Ok(build_bounded_answer(
            &q.relation,
            &q.subject,
            eff_v,
            eff_t,
            value,
            is_live,
            live_ids,
            evidence_refs,
            durable_state_bytes,
        ))
    }

    fn fetch_subject_assertions(
        &self,
        relation: &str,
        subject: &str,
        eff_t: i64,
        include_imagined: bool,
    ) -> VerifyResult<Vec<AssertionRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT seq, version_id, assertion_id, relation, subject, value, valid_from, valid_to,
                    tx_in, tx_out, status, authority_key, evidence_ref, encoder_hash
             FROM bt_assertions
             WHERE relation = ?1 AND subject = ?2
               AND tx_in <= ?3 AND (tx_out IS NULL OR ?3 < tx_out)
             ORDER BY seq ASC",
        )?;
        let mapped = stmt.query_map(params![relation, subject, eff_t], Self::map_assertion)?;
        let mut out = Vec::new();
        for item in mapped {
            let rec = item?;
            if include_imagined || rec.status.is_grounded() {
                out.push(rec);
            }
        }
        Ok(out)
    }

    fn map_assertion(r: &rusqlite::Row<'_>) -> rusqlite::Result<AssertionRecord> {
        let status_str: String = r.get(10)?;
        let status = EpistemicStatus::parse(&status_str).unwrap_or(EpistemicStatus::Imagined);
        Ok(AssertionRecord {
            seq: r.get(0)?,
            version_id: r.get(1)?,
            assertion_id: r.get(2)?,
            relation: r.get(3)?,
            subject: r.get(4)?,
            value: r.get(5)?,
            valid: ClockInterval { start: r.get(6)?, end: r.get(7)? },
            tx: ClockInterval { start: r.get(8)?, end: r.get(9)? },
            status,
            authority_key: r.get(11)?,
            evidence_ref: r.get(12)?,
            encoder_hash: r.get(13)?,
        })
    }

    pub fn snapshot(
        &self,
    ) -> VerifyResult<(Vec<AssertionRecord>, Vec<SupportGroupRecord>, Vec<WithdrawalRecord>)> {
        let mut a_stmt = self.conn.prepare(
            "SELECT seq, version_id, assertion_id, relation, subject, value, valid_from, valid_to,
                    tx_in, tx_out, status, authority_key, evidence_ref, encoder_hash
             FROM bt_assertions ORDER BY seq ASC",
        )?;
        let assertions: Vec<AssertionRecord> = a_stmt
            .query_map([], Self::map_assertion)?
            .collect::<Result<Vec<_>, _>>()?;

        let mut g_stmt = self.conn.prepare(
            "SELECT seq, version_id, group_id, target_id, rationale, valid_from, valid_to,
                    tx_in, tx_out, status, authority_key
             FROM bt_support_groups ORDER BY seq ASC",
        )?;
        let mut m_stmt = self.conn.prepare(
            "SELECT premise_id FROM bt_support_members WHERE group_version_id = ?1 ORDER BY premise_id ASC",
        )?;
        type RawGroupRow = (i64, String, String, String, String, i64, Option<i64>, i64, Option<i64>, String, String);
        let raw_groups: Vec<RawGroupRow> =
            g_stmt
                .query_map([], |r| {
                    Ok((
                        r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                        r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
        let mut groups = Vec::with_capacity(raw_groups.len());
        for (seq, vid, gid, tid, rat, vf, vt, ti, to, st, auth) in raw_groups {
            let premises: Vec<String> = m_stmt
                .query_map(params![vid], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            groups.push(SupportGroupRecord {
                seq,
                version_id: vid,
                group_id: gid,
                target_id: tid,
                rationale: rat,
                premises,
                valid: ClockInterval { start: vf, end: vt },
                tx: ClockInterval { start: ti, end: to },
                status: EpistemicStatus::parse(&st)?,
                authority_key: auth,
            });
        }

        let mut w_stmt = self.conn.prepare(
            "SELECT seq, version_id, node_id, reason, valid_from, valid_to, tx_in, tx_out, authority_key
             FROM bt_withdrawals ORDER BY seq ASC",
        )?;
        let withdrawals = w_stmt
            .query_map([], |r| {
                Ok(WithdrawalRecord {
                    seq: r.get(0)?,
                    version_id: r.get(1)?,
                    node_id: r.get(2)?,
                    reason: r.get(3)?,
                    valid: ClockInterval { start: r.get(4)?, end: r.get(5)? },
                    tx: ClockInterval { start: r.get(6)?, end: r.get(7)? },
                    authority_key: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok((assertions, groups, withdrawals))
    }

    pub fn durable_state_bytes(&self) -> VerifyResult<usize> {
        let (a, g, w) = self.snapshot()?;
        let snap = DurableSnapshot { assertions: &a, groups: &g, withdrawals: &w };
        Ok(serde_json::to_vec(&snap).map(|v| v.len()).unwrap_or(usize::MAX))
    }

    pub fn quarantine_count(&self) -> VerifyResult<usize> {
        let count: i64 = self.conn.query_row("SELECT COUNT(*) FROM bt_quarantine", [], |r| r.get(0))?;
        Ok(count as usize)
    }
}
