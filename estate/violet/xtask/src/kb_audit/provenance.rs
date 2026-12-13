//! Deterministic input, source-commit, logical-DB, and external provenance envelope helpers.

use std::fs;
use std::path::Path;
use std::process::Command;

use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::intents::BASELINE_DB_SHA256;
use super::report::AuditReport;

pub const BASELINE_GIT_COMMIT: &str = "442bd0258dda0c5ffdb96ea263705ec8b80e5ce5";

#[derive(Debug, Clone, Serialize)]
pub struct AuditProvenanceEnvelope {
    pub schema: String,
    pub baseline_git_commit: String,
    pub source_git_commit: String,
    pub baseline_db_sha256: String,
    pub curated_db_file_sha256: String,
    pub curated_db_bytes: usize,
    pub curated_db_logical_sha256: String,
    pub kb_audit_md_sha256: String,
    pub kb_audit_json_sha256: String,
    pub inputs_sha256: String,
    pub code_sha256: String,
    pub judgments_sha256: String,
}

/// Computes canonical SHA-256 over all non-self-referential DB paths in `files`.
pub fn compute_inputs_sha256(conn: &Connection) -> Result<String, String> {
    let mut h = Sha256::new();
    let mut stmt = conn
        .prepare("SELECT path, sha256 FROM files WHERE path NOT LIKE 'experiments/X-40/kb-ablation-audit.%' ORDER BY path")
        .map_err(|e| e.to_string())?;
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    while let Some(r) = rows.next().map_err(|e| e.to_string())? {
        h.update(r.get::<_, String>(0).map_err(|e| e.to_string())?.as_bytes());
        h.update(b"\t");
        h.update(r.get::<_, String>(1).map_err(|e| e.to_string())?.as_bytes());
        h.update(b"\n");
    }
    Ok(format!("{:x}", h.finalize()))
}

/// Computes canonical SHA-256 over all schema, KB builder/CLI, library, and audit source files.
pub fn compute_code_sha256(root: &Path) -> Result<String, String> {
    let mut h = Sha256::new();
    for rel in [
        "knowledge/schema.sql",
        "knowledge/build.py",
        "knowledge/snapshot.py",
        "workflow/kb",
        "crates/leonardo-verify/src/kb_ablation.rs",
        "xtask/src/main.rs",
        "xtask/src/atlas/kb_data.rs",
        "xtask/src/kb_audit/mod.rs",
        "xtask/src/kb_audit/provenance.rs",
        "xtask/src/kb_audit/intents.rs",
        "xtask/src/kb_audit/retrieval.rs",
        "xtask/src/kb_audit/exp_ab.rs",
        "xtask/src/kb_audit/exp_d.rs",
        "xtask/src/kb_audit/exp_e.rs",
        "xtask/src/kb_audit/baseline_measurements.rs",
        "xtask/src/kb_audit/exp_f.rs",
        "xtask/src/kb_audit/report.rs",
        "xtask/src/kb_audit/render.rs",
        "xtask/tests/kb_audit_cwd.rs",
    ] {
        h.update(rel.as_bytes());
        h.update(b"\0");
        h.update(&fs::read(root.join(rel)).map_err(|e| format!("read {rel}: {e}"))?);
    }
    Ok(format!("{:x}", h.finalize()))
}

/// Resolves the latest immutable Git commit affecting audited source/KB/ledger inputs.
pub fn compute_source_git_commit(root: &Path) -> Result<String, String> {
    let args = [
        "-c", "safe.directory=*", "-C", &root.display().to_string(),
        "log", "-n", "1", "--format=%H", "--",
        "knowledge/schema.sql", "knowledge/build.py", "knowledge/snapshot.py",
        "knowledge/review.json", "knowledge/policy-v3.json", "knowledge/records",
        "workflow/kb", "workflow/ledger.json", "workflow/policy.json",
        "crates/leonardo-verify", "xtask",
    ];
    let out = Command::new("git").args(args).output().map_err(|e| format!("run git log: {e}"))?;
    if !out.status.success() {
        return Err(format!("git log failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if sha.len() != 40 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("invalid source git commit SHA '{sha}'"));
    }
    Ok(sha)
}

/// Hashes all SQLite schema DDL and non-self-referential table contents in canonical order.
pub fn compute_curated_db_logical_sha256(conn: &Connection) -> Result<String, String> {
    let mut h = Sha256::new();
    let mut s_stmt = conn
        .prepare("SELECT type, name, COALESCE(sql, '') FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' AND name NOT LIKE 'search_%' AND name NOT LIKE 'historical_search_%' ORDER BY type, name")
        .map_err(|e| e.to_string())?;
    let mut s_rows = s_stmt.query([]).map_err(|e| e.to_string())?;
    while let Some(r) = s_rows.next().map_err(|e| e.to_string())? {
        for idx in 0..3 {
            hash_value_ref(&mut h, r.get_ref(idx).map_err(|e| e.to_string())?);
        }
        h.update(b"\n");
    }
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'search_%' AND name NOT LIKE 'historical_search_%' ORDER BY name")
        .map_err(|e| e.to_string())?
        .query_map([], |r| r.get(0)).map_err(|e| e.to_string())?
        .collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    for tbl in tables {
        h.update(tbl.as_bytes());
        h.update(b"\0");
        let n_cols: usize = conn
            .prepare(&format!("PRAGMA table_info(\"{tbl}\")"))
            .map_err(|e| e.to_string())?
            .query_map([], |r| r.get::<_, String>(1)).map_err(|e| e.to_string())?.count();
        let order_cols = (1..=n_cols).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let sql = match tbl.as_str() {
            "files" | "documents" => format!("SELECT * FROM \"{tbl}\" WHERE path NOT LIKE 'experiments/X-40/kb-ablation-audit.%' ORDER BY {order_cols}"),
            "search" | "historical_search" => format!("SELECT id, kind, body FROM \"{tbl}\" ORDER BY id, kind"),
            _ => format!("SELECT * FROM \"{tbl}\" ORDER BY {order_cols}"),
        };
        let mut stmt = conn.prepare(&sql).map_err(|e| format!("{tbl}: {e}"))?;
        let cols = stmt.column_count();
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            for idx in 0..cols {
                hash_value_ref(&mut h, r.get_ref(idx).map_err(|e| e.to_string())?);
            }
            h.update(b"\n");
        }
    }
    Ok(format!("{:x}", h.finalize()))
}

fn hash_value_ref(h: &mut Sha256, v: ValueRef<'_>) {
    match v {
        ValueRef::Null => h.update(b"N;"),
        ValueRef::Integer(i) => { h.update(b"I"); h.update(i.to_le_bytes()); h.update(b";"); }
        ValueRef::Real(f) => { h.update(b"R"); h.update(f.to_bits().to_le_bytes()); h.update(b";"); }
        ValueRef::Text(t) => { h.update(b"T"); h.update(t.len().to_le_bytes()); h.update(t); h.update(b";"); }
        ValueRef::Blob(b) => { h.update(b"B"); h.update(b.len().to_le_bytes()); h.update(b); h.update(b";"); }
    }
}

/// Builds the outer raw-byte provenance envelope binding the SQLite DB file and audit receipts.
pub fn build_provenance_envelope(
    db_path: &Path,
    md_text: &str,
    json_text: &str,
    report: &AuditReport,
) -> Result<String, String> {
    let db_bytes = fs::read(db_path).map_err(|e| format!("read {}: {e}", db_path.display()))?;
    let env = AuditProvenanceEnvelope {
        schema: "violet/x40-kb-ablation-provenance/v1".into(),
        baseline_git_commit: BASELINE_GIT_COMMIT.into(),
        source_git_commit: report.source_git_commit.clone(),
        baseline_db_sha256: BASELINE_DB_SHA256.into(),
        curated_db_file_sha256: format!("{:x}", Sha256::new_with_prefix(&db_bytes).finalize()),
        curated_db_bytes: db_bytes.len(),
        curated_db_logical_sha256: report.curated_db_logical_sha256.clone(),
        kb_audit_md_sha256: format!("{:x}", Sha256::new_with_prefix(md_text.as_bytes()).finalize()),
        kb_audit_json_sha256: format!("{:x}", Sha256::new_with_prefix(json_text.as_bytes()).finalize()),
        inputs_sha256: report.inputs_sha256.clone(),
        code_sha256: report.code_sha256.clone(),
        judgments_sha256: report.judgments_sha256.clone(),
    };
    serde_json::to_string_pretty(&env)
        .map(|s| s + "\n")
        .map_err(|e| format!("serialize provenance: {e}"))
}
