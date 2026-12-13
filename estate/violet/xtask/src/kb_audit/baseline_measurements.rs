//! Preserve the X-40 measurement snapshot as subsequent studies add evidence.

use std::collections::BTreeMap;

use rusqlite::Connection;

use super::report::ProvenanceCompletenessRow;

#[derive(PartialEq)]
struct Attempt {
    study: String,
    host: String,
    policy: String,
    git: String,
    input: String,
    evaluator: String,
    status: String,
    receipt: String,
    fabric_row: Option<String>,
}

#[derive(PartialEq)]
struct Metric {
    dimensions: [String; 6],
    value: u64,
    denominator: Option<i64>,
}

struct Snapshot {
    attempts: BTreeMap<String, Attempt>,
    metrics: BTreeMap<String, Vec<Metric>>,
}

impl Snapshot {
    fn load(conn: &Connection) -> rusqlite::Result<Self> {
        let mut query = conn.prepare("SELECT attempt_id, study, host_profile, policy_revision, git_sha,
            input_sha256, evaluator_sha256, terminal_status, receipt_path, fabric_row FROM attempts")?;
        let attempts = query
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    Attempt {
                        study: row.get(1)?,
                        host: row.get(2)?,
                        policy: row.get(3)?,
                        git: row.get(4)?,
                        input: row.get(5)?,
                        evaluator: row.get(6)?,
                        status: row.get(7)?,
                        receipt: row.get(8)?,
                        fabric_row: row.get(9)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut query = conn.prepare(
            "SELECT attempt_id, arm_id, fit_id, cohort_id, stratum_id,
            budget_id, metric_id, value, denominator FROM metric_cells ORDER BY 1,2,3,4,5,6,7",
        )?;
        let mut rows = query.query([])?;
        let mut metrics = BTreeMap::<String, Vec<Metric>>::new();
        while let Some(row) = rows.next()? {
            metrics.entry(row.get(0)?).or_default().push(Metric {
                dimensions: [
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ],
                value: row.get::<_, f64>(7)?.to_bits(),
                denominator: row.get(8)?,
            });
        }
        Ok(Self { attempts, metrics })
    }

    fn metric_count(&self) -> usize {
        self.metrics.values().map(Vec::len).sum()
    }
}

fn hex_pin(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn compare(
    base: &Snapshot,
    current: &Snapshot,
    attempts: usize,
    cells: usize,
) -> ProvenanceCompletenessRow {
    let rows = &current.attempts;
    let historical_attempts = base
        .attempts
        .iter()
        .all(|(id, row)| rows.get(id) == Some(row));
    let historical_cells = base
        .attempts
        .keys()
        .all(|id| base.metrics.get(id) == current.metrics.get(id));
    let pinned = rows
        .iter()
        .filter(|(id, _)| !base.attempts.contains_key(*id))
        .all(|(_, row)| {
            hex_pin(&row.git, 40) && hex_pin(&row.input, 64) && hex_pin(&row.evaluator, 64)
        });
    ProvenanceCompletenessRow {
        total_attempts: rows.len(),
        total_metric_cells: current.metric_count(),
        baseline_attempts_match: base.attempts.len() == attempts && historical_attempts,
        baseline_cells_match: base.metric_count() == cells
            && historical_cells
            && current.metrics.keys().all(|id| rows.contains_key(id)),
        appended_attempts_pinned: pinned,
        missing_full_git_sha: rows.values().filter(|row| !hex_pin(&row.git, 40)).count(),
        missing_full_input_sha256: rows.values().filter(|row| !hex_pin(&row.input, 64)).count(),
        missing_full_evaluator_sha256: rows
            .values()
            .filter(|row| !hex_pin(&row.evaluator, 64))
            .count(),
    }
}

pub(super) fn check_provenance(
    base: &Connection,
    current: &Connection,
) -> Result<ProvenanceCompletenessRow, String> {
    let base = Snapshot::load(base).map_err(|e| e.to_string())?;
    let current = Snapshot::load(current).map_err(|e| e.to_string())?;
    Ok(compare(&base, &current, 83, 1298))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE attempts (attempt_id TEXT PRIMARY KEY, study TEXT, host_profile TEXT,
            policy_revision TEXT, git_sha TEXT, input_sha256 TEXT, evaluator_sha256 TEXT,
            terminal_status TEXT, receipt_path TEXT, fabric_row TEXT);
            CREATE TABLE metric_cells (attempt_id TEXT, arm_id TEXT, fit_id TEXT, cohort_id TEXT,
            stratum_id TEXT, budget_id TEXT, metric_id TEXT, value REAL, denominator INTEGER);
            INSERT INTO attempts VALUES ('a','s|h','q','p','old','old','old','done','path',NULL);
            INSERT INTO metric_cells VALUES ('a','arm','fit','co','st','b','m',1.0,NULL);",
        )
        .unwrap();
        db
    }

    fn report(base: &Snapshot, current: &Connection) -> ProvenanceCompletenessRow {
        compare(base, &Snapshot::load(current).unwrap(), 1, 1)
    }

    #[test]
    fn new_pinned_attempts_can_add_metrics_but_historical_rows_are_exact() {
        let base = Snapshot::load(&fixture()).unwrap();
        let db = fixture();
        db.execute(
            "INSERT INTO attempts SELECT 'b',study,host_profile,policy_revision,?1,?2,?2,
            terminal_status,receipt_path,'' FROM attempts",
            ["0".repeat(40), "a".repeat(64)],
        )
        .unwrap();
        db.execute_batch(
            "INSERT INTO metric_cells SELECT 'b',arm_id,fit_id,cohort_id,stratum_id,
            budget_id,metric_id,value,denominator FROM metric_cells",
        )
        .unwrap();
        let ok = report(&base, &db);
        assert!(
            ok.baseline_attempts_match && ok.baseline_cells_match && ok.appended_attempts_pinned
        );
        assert_eq!(ok.missing_full_git_sha, 1);
        db.execute_batch("UPDATE attempts SET git_sha='broken' WHERE attempt_id='b'")
            .unwrap();
        assert!(!report(&base, &db).appended_attempts_pinned);
        db.execute_batch("UPDATE attempts SET git_sha=NULL WHERE attempt_id='b'")
            .unwrap();
        assert!(Snapshot::load(&db).is_err());
        for sql in [
            "UPDATE attempts SET study='s',host_profile='h|q' WHERE attempt_id='a'",
            "UPDATE attempts SET fabric_row='' WHERE attempt_id='a'",
            "DELETE FROM attempts WHERE attempt_id='a'",
        ] {
            let db = fixture();
            db.execute_batch(sql).unwrap();
            assert!(!report(&base, &db).baseline_attempts_match, "{sql}");
        }
    }

    #[test]
    fn rejects_changed_added_and_missing_historical_cells() {
        let base = Snapshot::load(&fixture()).unwrap();
        for sql in [
            "UPDATE metric_cells SET value=1.0000000000000002",
            "UPDATE metric_cells SET denominator=0",
            "DELETE FROM metric_cells",
            "INSERT INTO metric_cells VALUES ('a','arm','fit','co','st','b','other',1.0,NULL)",
            "INSERT INTO metric_cells VALUES ('unknown','arm','fit','co','st','b','m',1.0,NULL)",
        ] {
            let db = fixture();
            db.execute_batch(sql).unwrap();
            assert!(!report(&base, &db).baseline_cells_match, "{sql}");
        }
    }
}
