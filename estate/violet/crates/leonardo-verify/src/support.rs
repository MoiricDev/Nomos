//! Disjunctive-conjunctive hypergraph support-group closure `Live_R(v)` and DAG spend checks.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use petgraph::algo::is_cyclic_directed;
use petgraph::graph::DiGraph;
use rusqlite::{Transaction, params};

use crate::{VerifyError, VerifyResult};

/// Verify support-group edges (`premise -> target`) contain no cycles.
pub fn assert_support_acyclic(tx: &Transaction<'_>) -> VerifyResult<()> {
    let mut graph = DiGraph::<String, ()>::new();
    let mut indices = BTreeMap::new();
    let mut stmt = tx.prepare(
        "SELECT sg.target_id, sgm.premise_id
         FROM support_groups sg
         JOIN support_group_members sgm ON sgm.group_id = sg.group_id",
    )?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (target, premise) = row?;
        let ti = *indices.entry(target.clone()).or_insert_with(|| graph.add_node(target));
        let pi = *indices.entry(premise.clone()).or_insert_with(|| graph.add_node(premise));
        graph.add_edge(pi, ti, ());
    }
    if is_cyclic_directed(&graph) {
        return Err(VerifyError::InvalidInput("support-group graph contains a cycle".into()));
    }
    Ok(())
}

/// Compute `Live_R(v) = (v not in R) AND EXISTS H in H(v): FORALL p in H: Live_R(p)`.
pub fn compute_live_nodes(tx: &Transaction<'_>) -> VerifyResult<BTreeSet<String>> {
    let mut withdrawn = BTreeSet::new();
    {
        let mut stmt = tx.prepare("SELECT node_id FROM withdrawals")?;
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            withdrawn.insert(row?);
        }
    }
    let mut members_by_group: BTreeMap<String, Vec<String>> = BTreeMap::new();
    {
        let mut stmt = tx.prepare("SELECT group_id, premise_id FROM support_group_members")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (gid, pid) = row?;
            members_by_group.entry(gid).or_default().push(pid);
        }
    }
    let mut groups_by_target: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    {
        let mut stmt = tx.prepare("SELECT group_id, target_id FROM support_groups")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (gid, tid) = row?;
            let members = members_by_group.remove(&gid).unwrap_or_default();
            groups_by_target.entry(tid).or_default().push(members);
        }
    }
    let mut live = BTreeSet::new();
    loop {
        let mut changed = false;
        for (target, groups) in &groups_by_target {
            if withdrawn.contains(target) || live.contains(target) {
                continue;
            }
            if groups.iter().any(|g| g.iter().all(|p| live.contains(p))) {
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

/// Sum `spend_delta` across all distinct ancestors reachable from `parents` in the revision DAG.
pub fn sum_ancestor_spend(tx: &Transaction<'_>, parents: &[String]) -> VerifyResult<u64> {
    let mut visited = BTreeSet::new();
    let mut queue: VecDeque<String> = parents.iter().cloned().collect();
    let mut total: u64 = 0;
    while let Some(rev) = queue.pop_front() {
        if !visited.insert(rev.clone()) {
            continue;
        }
        let spend: i64 = tx.query_row(
            "SELECT spend_delta FROM revisions WHERE rev_id = ?",
            params![rev],
            |r| r.get(0),
        )?;
        total = total
            .checked_add(u64::try_from(spend).unwrap_or(0))
            .ok_or_else(|| VerifyError::InvalidInput("ancestor spend overflow".into()))?;
        let mut stmt =
            tx.prepare("SELECT parent_rev FROM revision_parents WHERE child_rev = ?")?;
        for row in stmt.query_map(params![rev], |r| r.get::<_, String>(0))? {
            queue.push_back(row?);
        }
    }
    Ok(total)
}
