//! Experiment F: >4096 SQL cascade, direct-write cycle/NULL/newline guards, & consumer replay.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use leonardo_verify::kb_ablation::{EdgeSpec, SupportGroupSpec, compute_kb_closure};
use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags};

use crate::atlas::obsidian_parse::extract_wikilinks;

use super::exp_ab::{
    SUCCESSOR_NAV_SQL, check_cli_atlas_sql_parity, load_sql_projection_sets,
    verify_cli_brief_and_atlas_html,
};
use super::report::ExperimentFReport;

const PY_INMEM_CLI_SCRIPT: &str = r#"
import contextlib, importlib.machinery, importlib.util, io, json, sqlite3, sys
src = sqlite3.connect(f"file:{sys.argv[1]}?mode=ro&immutable=1", uri=True)
mem = sqlite3.connect(":memory:")
src.backup(mem)
src.close()
mem.row_factory = sqlite3.Row
mem.executescript(sys.argv[3])
loader = importlib.machinery.SourceFileLoader("violet_kb_cli", sys.argv[2])
spec = importlib.util.spec_from_loader("violet_kb_cli", loader)
kb = importlib.util.module_from_spec(spec)
loader.exec_module(kb)
kb._connect = lambda _db: contextlib.nullcontext(mem)
b_buf, a_buf = io.StringIO(), io.StringIO()
with contextlib.redirect_stdout(b_buf):
    kb.main(["brief", "--json"])
with contextlib.redirect_stdout(a_buf):
    kb.main(["atlas", "--output", "-"])
print(json.dumps({"brief": b_buf.getvalue(), "atlas_html": a_buf.getvalue()}))
"#;

const DW_TEST04_SQL: &str = "PRAGMA foreign_keys = ON;
 INSERT INTO files VALUES ('test/dw.json', 0, '00');
 INSERT INTO records VALUES ('DW-PA','finding','test/dw.json'),('DW-PB','finding','test/dw.json'),('DW-V','finding','test/dw.json');
 INSERT INTO support_groups VALUES ('DW-SG1','DW-V','a'),('DW-SG2','DW-V','b');
 INSERT INTO support_group_members VALUES ('DW-SG1','DW-PA'),('DW-SG2','DW-PB');
 INSERT INTO epistemic_lineage VALUES ('DW-EL1',9901,'2026-11-25','A','S','finding','invalidates','DW-PA','finding','invalidated_methodology','cut a',NULL,NULL);";

/// Runs Experiment F SQL cascade, constraint guards, and consumer parity checks.
pub fn run_experiment_f(root: &Path, conn: &Connection, db_path: &Path) -> Result<ExperimentFReport, String> {
    let mem = Connection::open_in_memory().map_err(|e| e.to_string())?;
    mem.execute_batch(include_str!("../../../knowledge/schema.sql")).map_err(|e| format!("exec schema: {e}"))?;
    mem.execute("INSERT INTO files VALUES ('f', 0, '00')", []).map_err(|e| e.to_string())?;
    for id in ["SEED", "LEFT", "RIGHT", "BARE", "EMPTY-F", "CUR-BAD", "N0"] {
        mem.execute("INSERT INTO records VALUES (?, 'finding', 'f')", [id]).map_err(|e| e.to_string())?;
    }
    mem.execute("INSERT INTO records VALUES ('N4200', 'finding', 'f'), ('E-N4200', 'edge', 'f')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO nodes(id) VALUES ('LEFT'),('RIGHT'),('N0'),('N4200')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO curated_derived_records VALUES ('CUR-BAD', 'f')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO support_groups VALUES ('G-EMPTY', 'EMPTY-F', 'empty'), ('G-ROOT', 'N0', 'seed')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO support_group_members VALUES ('G-ROOT', 'SEED')", []).map_err(|e| e.to_string())?;

    let mut groups = vec![
        SupportGroupSpec { group_id: "G-EMPTY".into(), record_id: "EMPTY-F".into(), rationale: "e".into(), premises: vec![] },
        SupportGroupSpec { group_id: "G-ROOT".into(), record_id: "N0".into(), rationale: "r".into(), premises: vec!["SEED".into()] },
    ];
    let mut b64_groups = groups.clone();
    for i in 1..=4200 {
        let prev = format!("N{}", i - 1);
        let cur = format!("N{i}");
        if i != 4200 {
            mem.execute("INSERT INTO records VALUES (?, 'finding', 'f')", [&cur]).map_err(|e| e.to_string())?;
        }
        mem.execute("INSERT INTO support_groups VALUES (?, ?, 'a'), (?, ?, 'b')", (format!("GA{i}"), &cur, format!("GB{i}"), &cur)).map_err(|e| e.to_string())?;
        mem.execute("INSERT INTO support_group_members VALUES (?, ?), (?, 'LEFT')", (format!("GA{i}"), &prev, format!("GA{i}"))).map_err(|e| e.to_string())?;
        mem.execute("INSERT INTO support_group_members VALUES (?, ?), (?, 'RIGHT')", (format!("GB{i}"), &prev, format!("GB{i}"))).map_err(|e| e.to_string())?;
        let ga = SupportGroupSpec { group_id: format!("GA{i}"), record_id: cur.clone(), rationale: "a".into(), premises: vec![prev.clone(), "LEFT".into()] };
        let gb = SupportGroupSpec { group_id: format!("GB{i}"), record_id: cur, rationale: "b".into(), premises: vec![prev, "RIGHT".into()] };
        groups.push(ga.clone());
        groups.push(gb.clone());
        if i <= 64 {
            b64_groups.push(ga);
            b64_groups.push(gb);
        }
    }
    mem.execute("INSERT INTO edges(id, source, predicate, target) VALUES ('E-N4200', 'N4200', 'concerns', 'LEFT')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO epistemic_lineage VALUES ('EL-SYN', 1, '2026-11-25', 'T', 'A', 'finding', 'falsifies', 'SEED', 'finding', 'falsified', 'r', NULL, NULL)", []).map_err(|e| e.to_string())?;

    let sql_col: BTreeSet<String> = mem.prepare("SELECT id FROM collapsed_records").map_err(|e| e.to_string())?.query_map([], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<BTreeSet<_>, _>>().map_err(|e| e.to_string())?;
    let mut rev_b64 = b64_groups.clone();
    rev_b64.reverse();
    let edges = vec![EdgeSpec { edge_id: "E-N4200".into(), source: "N4200".into(), target: "LEFT".into() }];
    let cur = BTreeSet::from(["CUR-BAD".to_string()]);
    let rev = BTreeSet::from(["SEED".to_string()]);
    let rust_4200 = compute_kb_closure(&rev, &groups, &edges, &cur);
    let rust_64 = compute_kb_closure(&rev, &b64_groups, &[], &cur);
    let shuf_64 = compute_kb_closure(&rev, &rev_b64, &[], &cur);

    let (sup_cyc_err, lin_cyc_err, sup_upd_err, def_fk_err, newline_err, null_id_err) = verify_direct_write_guards()?;
    let (dw_parity, abs_excl_ok, f168_rollback_ok) = verify_direct_write_test04(root, db_path)?;
    let math_links = extract_wikilinks("Note [[dir/page|alias]], `$[[\\,]]$`, `[[1,2],[-1,0]]`, \\[[esc]]");
    let (tot_p, back_p): (i64, i64) = conn.query_row(
        "SELECT count(*), COALESCE(sum(CASE WHEN qp.position >= qs.position THEN 1 ELSE 0 END), 0) \
         FROM prerequisites pr JOIN queue qp ON qp.study = pr.prerequisite JOIN queue qs ON qs.study = pr.study",
        [], |r| Ok((r.get(0)?, r.get(1)?)),
    ).map_err(|e| e.to_string())?;
    let plan_cnt = conn.query_row("SELECT count(*) FROM study_plan", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? as usize;
    let bp_cnt = conn.query_row("SELECT count(*) FROM epistemic_strata WHERE stratum = 'bounded_proof'", [], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? as usize;

    Ok(ExperimentFReport {
        sql_rust_barrier_64_match: rust_64 == shuf_64 && rust_64.contains("N64"),
        sql_cascade_4200_over_4096_match: sql_col == rust_4200 && sql_col.contains("N4200") && sql_col.contains("E-N4200") && !sql_col.contains("BARE") && !sql_col.contains("EMPTY-F"),
        sql_support_cycle_rejected: sup_cyc_err,
        sql_lineage_cycle_rejected: lin_cyc_err,
        sql_sup_sg_update_cycle_rejected: sup_upd_err,
        sql_deferred_fk_cycle_rejected: def_fk_err,
        sql_newline_id_rejected: newline_err,
        sql_null_id_rejected: null_id_err,
        absent_successor_source_excluded: abs_excl_ok,
        direct_write_test04_cli_atlas_parity: dw_parity,
        direct_write_f168_rollback_ok: f168_rollback_ok,
        shuffled_insertion_match: rust_64 == shuf_64,
        prerequisites_total: tot_p as usize,
        backward_prerequisites_in_order: back_p as usize,
        study_plan_rows: plan_cnt,
        bounded_proof_count: bp_cnt,
        obsidian_false_wikilinks: usize::from(math_links.len() != 1),
    })
}

fn verify_direct_write_guards() -> Result<(bool, bool, bool, bool, bool, bool), String> {
    let mem = Connection::open_in_memory().map_err(|e| e.to_string())?;
    mem.execute_batch(include_str!("../../../knowledge/schema.sql")).map_err(|e| format!("exec schema: {e}"))?;
    mem.execute("INSERT INTO files VALUES ('f', 0, '00')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO records VALUES ('CYC-A','finding','f'), ('CYC-B','node','f'), ('E-CYC','edge','f'), ('X-00','node','f')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO nodes(id) VALUES ('CYC-A'),('CYC-B'),('X-00')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO experiments(id) VALUES ('X-00')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO resource_policy VALUES ('fedora-shared-v3','2026-11-25',1,1,0,'100%',1,'ok')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO edges(id,source,predicate,target) VALUES ('E-CYC','CYC-A','concerns','CYC-B')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO support_groups VALUES ('SG-CYC','CYC-A','loop'), ('SG-DUMMY','CYC-A','ok'), ('SG-HIDE','CYC-A','hidden')", []).map_err(|e| e.to_string())?;

    let sup_cyc_err = mem.execute("INSERT INTO support_group_members VALUES ('SG-CYC','E-CYC')", []).err().is_some_and(|e| e.to_string().contains("cycle rejected"));
    mem.execute("INSERT INTO epistemic_lineage VALUES ('EL-C1', 2, '2026-11-25', 'T', 'F-X', 'finding', 'supersedes', 'F-Y', 'finding', 'superseded', 'r', NULL, NULL)", []).map_err(|e| e.to_string())?;
    let lin_cyc_err = mem.execute("INSERT INTO epistemic_lineage VALUES ('EL-C2', 3, '2026-11-25', 'T', 'F-Y', 'finding', 'supersedes', 'F-X', 'finding', 'superseded', 'r', NULL, NULL)", []).err().is_some_and(|e| e.to_string().contains("cycle rejected"));

    mem.execute("INSERT INTO superseded_support_groups VALUES ('SG-HIDE', NULL, 'hidden loop', 'f')", []).map_err(|e| e.to_string())?;
    mem.execute("INSERT INTO support_group_members VALUES ('SG-HIDE', 'E-CYC')", []).map_err(|e| e.to_string())?;
    let sup_upd_err = mem.execute("UPDATE superseded_support_groups SET group_id = 'SG-DUMMY' WHERE group_id = 'SG-HIDE'", []).err().is_some_and(|e| e.to_string().contains("cycle rejected"));
    let sup_upd_rep_err = mem.execute("UPDATE OR REPLACE superseded_support_groups SET group_id = 'SG-DUMMY' WHERE group_id = 'SG-HIDE'", []).err().is_some_and(|e| e.to_string().contains("cycle rejected"));
    let sup_rowid_rep_err = mem.execute("INSERT OR REPLACE INTO superseded_support_groups(rowid,group_id,replacement_group_id,reason,shard_origin) SELECT rowid,'SG-DUMMY',NULL,'shift','f' FROM superseded_support_groups WHERE group_id='SG-HIDE'", []).is_err();

    mem.execute_batch("PRAGMA defer_foreign_keys = ON; BEGIN; INSERT INTO support_group_members VALUES ('SG-DEF', 'E-CYC');").map_err(|e| e.to_string())?;
    let def_fk_err = mem.execute("INSERT INTO support_groups VALUES ('SG-DEF', 'CYC-A', 'deferred fk')", []).err().is_some_and(|e| e.to_string().contains("cycle rejected"));
    mem.execute_batch("ROLLBACK;").map_err(|e| e.to_string())?;

    let nl_rec_err = mem.execute("INSERT INTO records VALUES ('BAD\nID', 'finding', 'f')", []).is_err();
    let nl_lin_err = mem.execute("INSERT INTO epistemic_lineage VALUES ('EL-NL', 4, '2026-11-25', 'T', 'S', 'finding', 'falsifies', 'x\ny', 'finding', 'falsified', 'r', NULL, NULL)", []).is_err();

    let bad_vals = [
        Value::Null,
        Value::Blob(vec![1, 2]),
        Value::Text("   ".into()),
        Value::Text("\t\t".into()),
        Value::Text("\u{00a0}".into()),
        Value::Text("A\x7fB".into()),
    ];
    let bad_stmts = [
        "INSERT INTO records VALUES (?, 'finding', 'f')",
        "INSERT INTO nodes(id) VALUES (?)",
        "INSERT INTO analyses VALUES (?, 'X-00', 'a', 'b', 'c', 'u', 1, 'bg', 'e', NULL, NULL, NULL, NULL, NULL, 'tested', 'active')",
        "INSERT INTO analyses VALUES ('AN-CH', 'X-00', ?, 'b', 'c', 'u', 1, 'bg', 'e', NULL, NULL, NULL, NULL, NULL, 'tested', 'active')",
        "INSERT INTO analyses VALUES ('AN-CT', 'X-00', 'a', ?, 'c', 'u', 1, 'bg', 'e', NULL, NULL, NULL, NULL, NULL, 'tested', 'active')",
        "INSERT INTO analyses VALUES ('AN-CO', 'X-00', 'a', 'b', ?, 'u', 1, 'bg', 'e', NULL, NULL, NULL, NULL, NULL, 'tested', 'active')",
        "INSERT INTO analyses VALUES ('AN-BG', 'X-00', 'a', 'b', 'c', 'u', 1, ?, 'e', NULL, NULL, NULL, NULL, NULL, 'tested', 'active')",
        "INSERT INTO epistemic_lineage VALUES (?, 999, '2026-11-25', 'T', 'A', 'finding', 'falsifies', 'B', 'finding', 'falsified', 'r', NULL, NULL)",
        "INSERT INTO epistemic_lineage VALUES ('EL-BS', 999, '2026-11-25', 'T', ?, 'finding', 'falsifies', 'B', 'finding', 'falsified', 'r', NULL, NULL)",
        "INSERT INTO epistemic_lineage VALUES ('EL-BT', 999, '2026-11-25', 'T', 'A', 'finding', 'falsifies', ?, 'finding', 'falsified', 'r', NULL, NULL)",
        "INSERT INTO attempts VALUES (?, 'X-00', 'h', 'fedora-shared-v3', '00', '00', '00', 'ok', 'p', NULL)",
    ];
    let core_bad_ok = bad_stmts.iter().all(|stmt| {
        bad_vals.iter().all(|val| {
            mem.execute(stmt, [val]).err().is_some_and(|e| {
                let msg = e.to_string();
                msg.contains("NOT NULL") || msg.contains("CHECK") || msg.contains("cannot store BLOB")
            })
        })
    });
    mem.execute_batch("SAVEPOINT sg_rep_ok; INSERT INTO superseded_support_groups VALUES ('SG-CYC', 'SG-DUMMY', 'valid rep', 'f'); ROLLBACK TO SAVEPOINT sg_rep_ok; RELEASE SAVEPOINT sg_rep_ok;").map_err(|e| e.to_string())?;
    let rep_fk_err = mem.execute("INSERT INTO superseded_support_groups VALUES ('SG-CYC', 'NO-SUCH-SG', 'fk', 'f')", []).err().is_some_and(|e| e.to_string().contains("FOREIGN KEY"));
    let rep_self_err = mem.execute("INSERT INTO superseded_support_groups VALUES ('SG-CYC', 'SG-CYC', 'self', 'f')", []).err().is_some_and(|e| e.to_string().contains("CHECK"));
    let rep_bad_ok = bad_vals[1..].iter().all(|val| {
        mem.execute("INSERT INTO superseded_support_groups VALUES ('SG-CYC', ?, 'bad rep', 'f')", [val])
            .err()
            .is_some_and(|e| {
                let msg = e.to_string();
                msg.contains("CHECK") || msg.contains("cannot store BLOB")
            })
    });
    let null_err = core_bad_ok && rep_fk_err && rep_self_err && rep_bad_ok;
    Ok((sup_cyc_err, lin_cyc_err, sup_upd_err && sup_upd_rep_err && sup_rowid_rep_err, def_fk_err, nl_rec_err && nl_lin_err, null_err))
}

fn verify_direct_write_test04(root: &Path, db_path: &Path) -> Result<(bool, bool, bool), String> {
    let tmp_path = std::env::temp_dir().join(format!("violet_kb_audit_dw_{}.sqlite3", std::process::id()));
    let can_file = fs::copy(db_path, &tmp_path).is_ok() && Connection::open(&tmp_path).is_ok();
    if can_file {
        let res = {
            let c = Connection::open(&tmp_path).map_err(|e| e.to_string())?;
            run_dw_replay(root, db_path, &c, Some(&tmp_path))
        };
        let _ = fs::remove_file(&tmp_path);
        return res;
    }
    let _ = fs::remove_file(&tmp_path);
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI;
    let mem = Connection::open_with_flags(":memory:", flags).map_err(|e| e.to_string())?;
    mem.execute_batch(include_str!("../../../knowledge/schema.sql")).map_err(|e| e.to_string())?;
    mem.execute("ATTACH DATABASE ? AS ro_src", [format!("file:{}?mode=ro&immutable=1", db_path.display())]).map_err(|e| e.to_string())?;
    mem.execute_batch("PRAGMA foreign_keys = OFF;").map_err(|e| e.to_string())?;
    for tbl in [
        "files", "records", "nodes", "edges", "claims", "experiments", "roadmap", "hardware",
        "decisions", "sources", "findings", "decision_ledger", "decision_findings", "citations",
        "finding_subjects", "resource_policy", "queue", "study_evidence", "documents", "metadata",
        "attempts", "metric_cells", "analyses", "epistemic_lineage", "support_groups",
        "superseded_support_groups", "support_group_members", "storage_bundles",
        "curated_derived_records", "record_overlays", "search", "historical_search",
    ] {
        mem.execute(&format!("INSERT INTO main.\"{tbl}\" SELECT * FROM ro_src.\"{tbl}\""), []).map_err(|e| e.to_string())?;
    }
    mem.execute_batch("DETACH DATABASE ro_src; PRAGMA foreign_keys = ON;").map_err(|e| e.to_string())?;
    run_dw_replay(root, db_path, &mem, None)
}

fn run_dw_replay(root: &Path, db_path: &Path, c: &Connection, disk_path: Option<&Path>) -> Result<(bool, bool, bool), String> {
    c.execute_batch(DW_TEST04_SQL).map_err(|e| e.to_string())?;
    let dw_v_alt: String = c.query_row("SELECT support_status FROM needs_review WHERE record_id = 'DW-V'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let mut par = check_cli_atlas_sql_parity(root, c, disk_path)?;
    if disk_path.is_none() {
        par = par && verify_cli_in_memory_py(root, db_path, c)?;
    }

    let dw_pa_nav: Vec<String> = c.prepare(SUCCESSOR_NAV_SQL).map_err(|e| e.to_string())?.query_map(["DW-PA"], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    let dw_el1_cnt: i64 = c.query_row("SELECT count(*) FROM epistemic_lineage WHERE edge_id='DW-EL1'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let dw_pa_col: i64 = c.query_row("SELECT count(*) FROM collapsed_records WHERE id='DW-PA'", [], |r| r.get(0)).map_err(|e| e.to_string())?;

    c.execute_batch("SAVEPOINT abs_succ_test; INSERT INTO epistemic_lineage VALUES ('DW-ABS-C001',9904,'2026-11-25','A','R5-ABSENT','finding','falsifies','C-001','claim','falsified','absent src',NULL,NULL);").map_err(|e| e.to_string())?;
    let c001_nav: Vec<String> = c.prepare(SUCCESSOR_NAV_SQL).map_err(|e| e.to_string())?.query_map(["C-001"], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    let abs_ev_cnt: i64 = c.query_row("SELECT count(*) FROM epistemic_lineage WHERE edge_id='DW-ABS-C001'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    c.execute_batch("ROLLBACK TO SAVEPOINT abs_succ_test; RELEASE SAVEPOINT abs_succ_test;").map_err(|e| e.to_string())?;
    let abs_ok = dw_pa_nav.is_empty() && dw_el1_cnt == 1 && dw_pa_col == 1 && c001_nav == vec!["F-01"] && abs_ev_cnt == 1;

    c.execute_batch("SAVEPOINT f168_test; INSERT INTO epistemic_lineage VALUES ('DW-F168-SUP',9902,'2026-11-25','A','F-168-NEW','finding','supersedes','F-168','finding','superseded','test f168',NULL,NULL);").map_err(|e| e.to_string())?;
    let f168_col: i64 = c.query_row("SELECT count(*) FROM collapsed_records WHERE id='F-168'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let x32_col: i64 = c.query_row("SELECT count(*) FROM collapsed_records WHERE id IN ('AN-X32-SOURCE-SUPPORT-COUNTEREXAMPLE','AN-X32-VIDEO-TRANSFER')", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let cyc_err = c.execute("INSERT INTO epistemic_lineage VALUES ('DW-F168-CYC',9903,'2026-11-25','A','F-168','finding','supersedes','F-168-NEW','finding','superseded','cyc',NULL,NULL)", []).err().is_some_and(|e| e.to_string().contains("cycle rejected"));
    c.execute_batch("ROLLBACK TO SAVEPOINT f168_test; RELEASE SAVEPOINT f168_test;").map_err(|e| e.to_string())?;
    let f168_rest: i64 = c.query_row("SELECT count(*) FROM collapsed_records WHERE id='F-168'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    Ok((par && dw_v_alt == "surviving_alternate", abs_ok, f168_col == 1 && x32_col == 0 && cyc_err && f168_rest == 0))
}

fn verify_cli_in_memory_py(root: &Path, db_path: &Path, conn: &Connection) -> Result<bool, String> {
    let sql_sets = load_sql_projection_sets(conn)?;
    let out = Command::new("python3")
        .args([
            "-B", "-c", PY_INMEM_CLI_SCRIPT,
            &db_path.display().to_string(),
            &root.join("workflow/kb").display().to_string(),
            DW_TEST04_SQL,
        ])
        .current_dir(root)
        .output()
        .map_err(|e| format!("run in-memory python cli parity: {e}"))?;
    if !out.status.success() {
        return Err(format!("in-memory python cli parity failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let payload: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("parse inmem cli json: {e}"))?;
    let brief_str = payload["brief"].as_str().ok_or("missing brief stdout")?;
    let atlas_html = payload["atlas_html"].as_str().ok_or("missing atlas_html stdout")?;
    verify_cli_brief_and_atlas_html(&sql_sets, brief_str.as_bytes(), atlas_html)
}
