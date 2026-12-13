//! Arbitrary-depth pure-Rust and temporal SQLite support closure (`Live_{(v,t)}`).

use std::collections::BTreeSet;

use leonardo_core::{ViolationKind, ViolationReport};
use petgraph::algo::is_cyclic_directed;
use petgraph::graphmap::DiGraphMap;
use rusqlite::params;

use super::engine::TwoClockStore;
use crate::{VerifyError, VerifyResult};

impl TwoClockStore {
    pub fn live_ids_as_of(&self, as_of_v: i64, as_of_t: i64) -> VerifyResult<BTreeSet<String>> {
        let withdrawn = self.active_withdrawals(as_of_v, as_of_t)?;
        let groups = self.active_groups(as_of_v, as_of_t)?;
        let mut dag = DiGraphMap::<&str, ()>::new();
        for (target, glist) in &groups {
            for premises in glist {
                for p in premises {
                    dag.add_edge(p.as_str(), target.as_str(), ());
                }
            }
        }
        if is_cyclic_directed(&dag) {
            return Err(VerifyError::Violation(ViolationReport {
                kind: ViolationKind::InvariantBreach,
                message: format!("cycle in active support DAG at ({as_of_v}, {as_of_t})"),
                offending_node: None,
                witness_payload: None,
            }));
        }
        let mut live = BTreeSet::new();
        loop {
            let mut changed = false;
            for (target, glist) in &groups {
                if withdrawn.contains(target) || live.contains(target) {
                    continue;
                }
                if glist.iter().any(|premises| premises.iter().all(|p| live.contains(p))) {
                    live.insert(target.clone());
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        Ok(live)
    }

    pub fn sql_live_ids_as_of(&self, as_of_v: i64, as_of_t: i64) -> VerifyResult<BTreeSet<String>> {
        let sql = "WITH active_w AS (
                SELECT DISTINCT node_id FROM bt_withdrawals
                WHERE valid_from <= ?1 AND (valid_to IS NULL OR ?1 < valid_to)
                  AND tx_in <= ?2 AND (tx_out IS NULL OR ?2 < tx_out)
            ), active_g AS (
                SELECT version_id, target_id FROM bt_support_groups
                WHERE valid_from <= ?1 AND (valid_to IS NULL OR ?1 < valid_to)
                  AND tx_in <= ?2 AND (tx_out IS NULL OR ?2 < tx_out)
                  AND status IN ('Observed', 'Admitted')
            ), active_m AS (
                SELECT group_version_id, premise_id FROM bt_support_members
                WHERE valid_from <= ?1 AND (valid_to IS NULL OR ?1 < valid_to)
                  AND tx_in <= ?2 AND (tx_out IS NULL OR ?2 < tx_out)
            ), base_ids AS (
                SELECT DISTINCT g.target_id AS id FROM active_g g
                WHERE g.target_id NOT IN (SELECT node_id FROM active_w)
                  AND NOT EXISTS (SELECT 1 FROM active_m m WHERE m.group_version_id = g.version_id)
            ), targets AS (
                SELECT DISTINCT target_id AS dst FROM active_g
            ), closure(lset, added) AS (
                SELECT coalesce((SELECT char(10) || group_concat(id, char(10)) || char(10) FROM base_ids), char(10)),
                       CASE WHEN EXISTS (SELECT 1 FROM base_ids) THEN 1 ELSE 0 END
                UNION ALL
                SELECT c.lset || coalesce((
                           SELECT group_concat(u.dst || char(10), '')
                           FROM targets u
                           WHERE instr(c.lset, char(10) || u.dst || char(10)) = 0
                             AND u.dst NOT IN (SELECT node_id FROM active_w)
                             AND EXISTS (
                                 SELECT 1 FROM active_g g2
                                 WHERE g2.target_id = u.dst
                                   AND NOT EXISTS (
                                       SELECT 1 FROM active_m m WHERE m.group_version_id = g2.version_id
                                         AND instr(c.lset, char(10) || m.premise_id || char(10)) = 0
                                   )
                             )
                       ), ''),
                       CASE WHEN EXISTS (
                           SELECT 1 FROM targets u
                           WHERE instr(c.lset, char(10) || u.dst || char(10)) = 0
                             AND u.dst NOT IN (SELECT node_id FROM active_w)
                             AND EXISTS (
                                 SELECT 1 FROM active_g g2
                                 WHERE g2.target_id = u.dst
                                   AND NOT EXISTS (
                                       SELECT 1 FROM active_m m WHERE m.group_version_id = g2.version_id
                                         AND instr(c.lset, char(10) || m.premise_id || char(10)) = 0
                                   )
                             )
                       ) THEN 1 ELSE 0 END
                FROM closure c WHERE c.added = 1
            )
            SELECT lset FROM closure WHERE added = 0 ORDER BY length(lset) DESC LIMIT 1";
        let lset: String = self.conn.query_row(sql, params![as_of_v, as_of_t], |r| r.get(0))?;
        Ok(lset.split('\n').filter(|s| !s.is_empty()).map(str::to_string).collect())
    }
}
