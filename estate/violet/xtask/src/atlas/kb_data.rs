//! Read-only SQLite queries + shared `leonardo_verify::kb_ablation` closure for Violet KB.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use leonardo_verify::kb_ablation::{
    EdgeSpec, ReviewInputs, SupportGroupSpec, compute_kb_closure, evaluate_support_and_review,
};
use rusqlite::{Connection, OpenFlags, Row};

use super::kb_types::{
    AnalysisRow, DeadEndRow, FrontierRow, KbCounts, KbSnapshot, LineageRow, NeedsReviewRow,
    RecordSummaryRow, StorageBundleRow, StudyPlanRow, SupportGroupRow,
};

pub fn load_kb(db_path: &Path) -> Result<KbSnapshot, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(db_path, flags)
        .map_err(|e| format!("open {}: {e}", db_path.display()))?;
    load_kb_from_conn(&conn)
}

pub fn load_kb_from_conn(conn: &Connection) -> Result<KbSnapshot, String> {
    let meta = load_metadata(conn)?;
    let revoked: BTreeSet<String> = query_rows(conn, "SELECT id FROM revoked_records", |r| r.get(0))?
        .into_iter()
        .collect();
    let raw_groups = load_effective_support_groups(conn)?;
    let edges = load_edges(conn)?;
    let curated_derived: BTreeSet<String> =
        query_rows(conn, "SELECT record_id FROM curated_derived_records", |r| r.get(0))?
            .into_iter()
            .collect();
    let collapsed = compute_kb_closure(&revoked, &raw_groups, &edges, &curated_derived);
    let record_kinds = load_record_kinds(conn)?;

    let stale_analyses: BTreeSet<String> = query_rows(
        conn,
        "SELECT analysis_id FROM effective_analyses WHERE canonical_status = 'stale'",
        |r| r.get(0),
    )?
    .into_iter()
    .collect();
    let mut active_contradictions: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let contra_rows = query_rows(
        conn,
        "SELECT edge_id, target_id, reason FROM epistemic_lineage \
         WHERE relation = 'contradicts' AND target_disposition = 'scoped_only' ORDER BY seq_order",
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
    )?;
    for (eid, tid, reason) in contra_rows {
        if !collapsed.contains(&eid) {
            active_contradictions.entry(tid).or_default().push(reason);
        }
    }

    let (statuses, review_candidates) = evaluate_support_and_review(&ReviewInputs {
        record_kinds: &record_kinds,
        revoked: &revoked,
        groups: &raw_groups,
        collapsed: &collapsed,
        stale_analyses: &stale_analyses,
        active_contradictions: &active_contradictions,
    });

    let total_records = record_kinds.len() as i64;
    let collapsed_records = record_kinds.keys().filter(|id| collapsed.contains(*id)).count() as i64;
    let revoked_records = record_kinds.keys().filter(|id| revoked.contains(*id)).count() as i64;

    let counts = KbCounts {
        total_records,
        live_records: total_records - collapsed_records,
        revoked_records,
        collapsed_records,
        experiments: count_one(conn, "experiments")?,
        analyses: count_one(conn, "analyses")?,
        metric_cells: count_one(conn, "metric_cells")?,
        lineage_edges: count_one(conn, "epistemic_lineage")?,
        support_groups: raw_groups.len() as i64,
        storage_bundles: count_one(conn, "storage_bundles")?,
    };

    let support_groups = statuses
        .into_iter()
        .map(|s| SupportGroupRow {
            group_id: s.group_id,
            record_id: s.record_id,
            rationale: s.rationale,
            premises: s.premises.join(", "),
            group_surviving: s.surviving,
        })
        .collect();
    let needs_review = review_candidates
        .into_iter()
        .map(|rv| NeedsReviewRow {
            record_id: rv.record_id,
            kind: rv.kind,
            support_status: rv.support_status,
            surviving_groups: rv.surviving_groups,
            total_groups: rv.total_groups,
            collapsed_groups: rv.collapsed_groups,
            is_live: rv.is_live,
            detail: rv.detail,
        })
        .collect();

    Ok(KbSnapshot {
        review_date: meta.get("review_date").cloned().unwrap_or_default(),
        counts,
        frontier: load_frontier(conn)?,
        study_plan: load_study_plan(conn)?,
        needs_review,
        dead_ends: load_dead_ends(conn)?,
        analyses: load_analyses(conn, &collapsed)?,
        lineage: load_lineage(conn)?,
        support_groups,
        storage_bundles: load_bundles(conn)?,
        records: load_records(conn, &revoked, &collapsed)?,
    })
}

fn load_effective_support_groups(conn: &Connection) -> Result<Vec<SupportGroupSpec>, String> {
    let groups = query_rows(
        conn,
        "SELECT group_id, record_id, COALESCE(rationale, '') FROM effective_support_groups ORDER BY record_id, group_id",
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
    )?;
    let members = query_rows(
        conn,
        "SELECT group_id, premise_id FROM support_group_members ORDER BY group_id, premise_id",
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    let mut mem_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (gid, pid) in members {
        mem_map.entry(gid).or_default().push(pid);
    }
    Ok(groups
        .into_iter()
        .map(|(group_id, record_id, rationale)| SupportGroupSpec {
            premises: mem_map.remove(&group_id).unwrap_or_default(),
            group_id,
            record_id,
            rationale,
        })
        .collect())
}

fn load_edges(conn: &Connection) -> Result<Vec<EdgeSpec>, String> {
    query_rows(conn, "SELECT id, source, target FROM edges ORDER BY id", |r| {
        Ok(EdgeSpec { edge_id: r.get(0)?, source: r.get(1)?, target: r.get(2)? })
    })
}

fn load_record_kinds(conn: &Connection) -> Result<BTreeMap<String, String>, String> {
    let pairs = query_rows(conn, "SELECT id, kind FROM records", |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    Ok(pairs.into_iter().collect())
}

fn load_frontier(conn: &Connection) -> Result<Vec<FrontierRow>, String> {
    query_rows(
        conn,
        "SELECT position, study, current_position, owner, model, next_decision, prerequisites_satisfied \
         FROM active_frontier ORDER BY position",
        |r| {
            let sat: i64 = r.get(6)?;
            Ok(FrontierRow {
                position: r.get(0)?,
                study: r.get(1)?,
                current_position: r.get(2)?,
                owner: r.get(3)?,
                model: r.get(4)?,
                next_decision: r.get(5)?,
                prerequisites_satisfied: sat != 0,
            })
        },
    )
}

fn load_study_plan(conn: &Connection) -> Result<Vec<StudyPlanRow>, String> {
    query_rows(
        conn,
        "SELECT position, id, family, current_position, owner, model, policy_revision, \
         COALESCE(ram_bytes, 0), COALESCE(vram_bytes, 0), COALESCE(next_decision, ''), COALESCE(question, '') \
         FROM study_plan ORDER BY position",
        |r| {
            Ok(StudyPlanRow {
                position: r.get(0)?,
                id: r.get(1)?,
                family: r.get(2)?,
                current_position: r.get(3)?,
                owner: r.get(4)?,
                model: r.get(5)?,
                policy_revision: r.get(6)?,
                ram_bytes: r.get(7)?,
                vram_bytes: r.get(8)?,
                next_decision: r.get(9)?,
                question: r.get(10)?,
            })
        },
    )
}

fn load_analyses(conn: &Connection, collapsed: &BTreeSet<String>) -> Result<Vec<AnalysisRow>, String> {
    query_rows(
        conn,
        "SELECT analysis_id, study, cohort_id, challenger_arm, control_arm, \
         point_delta, canonical_status, disposition, COALESCE(estimand, '') \
         FROM effective_analyses ORDER BY study, analysis_id",
        |r| {
            let analysis_id: String = r.get(0)?;
            Ok(AnalysisRow {
                is_live: !collapsed.contains(&analysis_id),
                analysis_id,
                study: r.get(1)?,
                cohort_id: r.get(2)?,
                challenger_arm: r.get(3)?,
                control_arm: r.get(4)?,
                point_delta: r.get(5)?,
                canonical_status: r.get(6)?,
                disposition: r.get(7)?,
                estimand: r.get(8)?,
            })
        },
    )
}

fn load_dead_ends(conn: &Connection) -> Result<Vec<DeadEndRow>, String> {
    query_rows(
        conn,
        "SELECT seq_order, record_id, COALESCE(study, ''), relation, disposition, \
         COALESCE(reason, ''), COALESCE(reopen_trigger, '') \
         FROM dead_end_registry ORDER BY CASE WHEN seq_order IS NULL THEN 1 ELSE 0 END, seq_order, study, record_id",
        |r| {
            Ok(DeadEndRow {
                seq_order: r.get(0)?,
                record_id: r.get(1)?,
                study: r.get(2)?,
                relation: r.get(3)?,
                disposition: r.get(4)?,
                reason: r.get(5)?,
                reopen_trigger: r.get(6)?,
            })
        },
    )
}

fn load_lineage(conn: &Connection) -> Result<Vec<LineageRow>, String> {
    query_rows(
        conn,
        "SELECT seq_order, edge_id, as_of, actor, source_id, relation, target_id, \
         target_disposition, COALESCE(reason, ''), COALESCE(reopen_trigger, '') \
         FROM epistemic_lineage ORDER BY seq_order",
        |r| {
            Ok(LineageRow {
                seq_order: r.get(0)?,
                edge_id: r.get(1)?,
                as_of: r.get(2)?,
                actor: r.get(3)?,
                source_id: r.get(4)?,
                relation: r.get(5)?,
                target_id: r.get(6)?,
                target_disposition: r.get(7)?,
                reason: r.get(8)?,
                reopen_trigger: r.get(9)?,
            })
        },
    )
}

fn load_bundles(conn: &Connection) -> Result<Vec<StorageBundleRow>, String> {
    query_rows(
        conn,
        "SELECT bundle_id, tier, custody_class, status, COALESCE(exclusive_bytes, 0), \
         COALESCE(logical_path, ''), COALESCE(remote_uri, '') \
         FROM storage_bundles ORDER BY tier, custody_class, bundle_id",
        |r| {
            Ok(StorageBundleRow {
                bundle_id: r.get(0)?,
                tier: r.get(1)?,
                custody_class: r.get(2)?,
                status: r.get(3)?,
                exclusive_bytes: r.get(4)?,
                local_path: r.get(5)?,
                remote_path: r.get(6)?,
            })
        },
    )
}

fn load_records(
    conn: &Connection,
    revoked: &BTreeSet<String>,
    collapsed: &BTreeSet<String>,
) -> Result<Vec<RecordSummaryRow>, String> {
    query_rows(
        conn,
        "SELECT r.id, r.kind, COALESCE(r.origin, ''), \
         COALESCE(s.body, lr.label, n.summary, f.statement, a.estimand, e.rationale, l.reason, r.id) \
         FROM records r \
         LEFT JOIN search s ON s.id = r.id \
         LEFT JOIN live_records lr ON lr.id = r.id \
         LEFT JOIN effective_nodes n ON n.id = r.id \
         LEFT JOIN findings f ON f.id = r.id \
         LEFT JOIN effective_analyses a ON a.analysis_id = r.id \
         LEFT JOIN edges e ON e.id = r.id \
         LEFT JOIN epistemic_lineage l ON l.edge_id = r.id \
         ORDER BY r.kind, r.id",
        |r| {
            let id: String = r.get(0)?;
            Ok(RecordSummaryRow {
                is_live: !collapsed.contains(&id),
                is_revoked: revoked.contains(&id),
                is_collapsed: collapsed.contains(&id),
                id,
                kind: r.get(1)?,
                origin: r.get(2)?,
                body: r.get(3)?,
            })
        },
    )
}

fn query_rows<T, F>(conn: &Connection, sql: &str, f: F) -> Result<Vec<T>, String>
where
    F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
{
    let mut stmt = conn.prepare(sql).map_err(|e| format!("prepare: {e}"))?;
    let rows = stmt.query_map([], f).map_err(|e| format!("query: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| format!("collect: {e}"))
}

fn count_one(conn: &Connection, table: &str) -> Result<i64, String> {
    let sql = format!("SELECT COUNT(*) FROM {table}");
    conn.query_row(&sql, [], |r| r.get(0)).map_err(|e| format!("count {table}: {e}"))
}

fn load_metadata(conn: &Connection) -> Result<BTreeMap<String, String>, String> {
    let pairs = query_rows(conn, "SELECT key, value FROM metadata", |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    Ok(pairs.into_iter().collect())
}
