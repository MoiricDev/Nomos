#!/usr/bin/env python3
"""Study X-33 comprehensive tests for Violet KB v2 and zero-loss 3-tier storage."""

from __future__ import annotations

from contextlib import closing
import errno
import html
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sqlite3
import stat
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent.parent
KB_CLI = ROOT / "workflow" / "kb"
STORAGE_CLI = ROOT / "workflow" / "storage"
DB_PATH = ROOT / "knowledge" / "violet.sqlite3"
SCHEMA_PATH = ROOT / "knowledge" / "schema.sql"


def _make_workdir(prefix: str) -> Path:
    """Create a writable temp directory, falling back inside X-33 if /tmp is read-only."""
    try:
        return Path(tempfile.mkdtemp(prefix=prefix))
    except OSError as exc:
        if exc.errno not in {errno.EROFS, errno.EACCES, errno.EPERM}:
            raise
        fallback_base = ROOT / "experiments" / "X-33" / ".tmp_tests"
        fallback_base.mkdir(parents=True, exist_ok=True)
        return Path(tempfile.mkdtemp(prefix=prefix, dir=str(fallback_base)))


def _cleanup_workdir(path: Path) -> None:
    shutil.rmtree(path, ignore_errors=True)
    fallback_base = ROOT / "experiments" / "X-33" / ".tmp_tests"
    if fallback_base.is_dir():
        try:
            fallback_base.rmdir()
        except OSError:
            pass


def _clone_minimal_kb_root(dst: Path) -> None:
    """Copy exact files required by knowledge/build.py into dst (~6 MB)."""
    for sub in ("knowledge", "workflow", "source", "research"):
        shutil.copytree(
            ROOT / sub,
            dst / sub,
            ignore=shutil.ignore_patterns("__pycache__", "*.pyc", ".tmp_*"),
        )
    with closing(sqlite3.connect(str(DB_PATH))) as conn:
        for (rel,) in conn.execute("SELECT path FROM files WHERE path LIKE 'experiments/%'"):
            src = ROOT / rel
            target = dst / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, target)


def _load_build_from(repo_root: Path):
    spec = importlib.util.spec_from_file_location(
        f"test_build_{abs(hash(str(repo_root)))}",
        str(repo_root / "knowledge" / "build.py"),
    )
    mod = importlib.util.module_from_spec(spec)
    kb_dir = str((repo_root / "knowledge").resolve())
    sys.path.insert(0, kb_dir)
    try:
        spec.loader.exec_module(mod)
    finally:
        if sys.path and sys.path[0] == kb_dir:
            sys.path.pop(0)
    return mod


class TestKnowledgeBaseV2(unittest.TestCase):
    def setUp(self) -> None:
        self.tmpdir = _make_workdir("violet_x33_kb_")
        self.addCleanup(_cleanup_workdir, self.tmpdir)

    def _run_kb(self, *args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
        proc = subprocess.run(
            [str(KB_CLI), *args],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            check=False,
        )
        if check and proc.returncode != 0:
            self.fail(f"kb {' '.join(args)} failed ({proc.returncode}):\nSTDOUT:{proc.stdout}\nSTDERR:{proc.stderr}")
        return proc

    def test_01_strict_null_pk_and_enum_rejection(self) -> None:
        """Case 1: metric_cells WITHOUT ROWID + STRICT rejects NULL in any of 7 PK cols and type/enum violations."""
        db_copy = self.tmpdir / "kb_strict.sqlite3"
        shutil.copy2(DB_PATH, db_copy)
        with closing(sqlite3.connect(str(db_copy))) as conn:
            conn.execute("PRAGMA foreign_keys = ON")
            pk_template = ("ATT-X32-LIFECYCLE", "test_arm", "test_fit", "test_cohort", "test_stratum", "test_budget", "test_metric")
            for idx in range(7):
                row = list(pk_template) + [1.0, 10]
                row[idx] = None
                with self.assertRaises(sqlite3.IntegrityError, msg=f"NULL in PK col {idx} should fail"):
                    conn.execute(
                        "INSERT INTO metric_cells VALUES (?,?,?,?,?,?,?,?,?)",
                        tuple(row),
                    )
            # Duplicate 7-tuple PK must fail
            valid_row = pk_template + (3.0, 12)
            conn.execute("INSERT INTO metric_cells VALUES (?,?,?,?,?,?,?,?,?)", valid_row)
            with self.assertRaises(sqlite3.IntegrityError):
                conn.execute("INSERT INTO metric_cells VALUES (?,?,?,?,?,?,?,?,?)", valid_row)
            # STRICT type rejection: non-REAL string into value column
            bad_type = list(pk_template) + ["not_a_float", 12]
            bad_type[1] = "test_arm_2"
            with self.assertRaises(sqlite3.IntegrityError):
                conn.execute("INSERT INTO metric_cells VALUES (?,?,?,?,?,?,?,?,?)", tuple(bad_type))
            # CHECK constraint rejection on epistemic_lineage.relation
            with self.assertRaises(sqlite3.IntegrityError):
                conn.execute(
                    """
                    INSERT INTO epistemic_lineage VALUES
                    ('EL-BAD', 9999, '2026-11-24', 'Tester', 'A', 'analysis', 'bogus_rel',
                     'F-169', 'finding', 'superseded', 'reason', 'trigger', NULL)
                    """
                )

    def test_02_multi_policy_study_plan_no_cross_join(self) -> None:
        """Case 2: study_plan joins queue.policy_revision to resource_policy cleanly without Cartesian multiplication."""
        repo = self.tmpdir / "repo_multipolicy"
        _clone_minimal_kb_root(repo)

        ledger_path = repo / "workflow" / "ledger.json"
        policy_path = repo / "workflow" / "policy.json"
        ledger = json.loads(ledger_path.read_text())
        policy = json.loads(policy_path.read_text())

        policy["additional_revisions"] = [
            {
                "revision": "fedora-gpu-isolated-v4",
                "effective_date": "2026-11-24",
                "ram_bytes": 24_000_000_000,
                "vram_bytes": 4_000_000_000,
                "swap_bytes": 0,
                "cpu_quota": "200%",
                "max_workers": 2,
                "gpu_qualification": "isolated GPU slice",
            }
        ]
        policy_path.write_text(json.dumps(policy, indent=2) + "\n")

        ledger[0]["policy_revision"] = "fedora-shared-v3"
        ledger[-1]["policy_revision"] = "fedora-gpu-isolated-v4"
        ledger_path.write_text(json.dumps(ledger, indent=2) + "\n")

        test_db = self.tmpdir / "multipolicy.sqlite3"
        build_mod = _load_build_from(repo)
        with closing(sqlite3.connect(str(test_db))) as conn:
            build_mod.populate(conn, root=repo)
            total_plan = conn.execute("SELECT COUNT(*) FROM study_plan").fetchone()[0]
            self.assertEqual(total_plan, len(ledger), "study_plan must not Cartesian-multiply across multiple policies")
            first_row = conn.execute("SELECT id, policy_revision, ram_bytes FROM study_plan WHERE position = 1").fetchone()
            last_row = conn.execute("SELECT id, policy_revision, ram_bytes FROM study_plan WHERE position = ?", (len(ledger),)).fetchone()
            self.assertEqual(first_row[1], "fedora-shared-v3")
            self.assertEqual(first_row[2], 16_000_000_000)
            self.assertEqual(last_row[1], "fedora-gpu-isolated-v4")
            self.assertEqual(last_row[2], 24_000_000_000)

        ledger_bad = json.loads(ledger_path.read_text())
        ledger_bad[-1]["policy_revision"] = "nonexistent-policy"
        ledger_path.write_text(json.dumps(ledger_bad, indent=2) + "\n")
        with closing(sqlite3.connect(str(self.tmpdir / "badpol.sqlite3"))) as conn:
            with self.assertRaises(ValueError):
                build_mod.populate(conn, root=repo)

    def test_03_same_day_seq_order_and_uniqueness(self) -> None:
        """Case 3: same-day (2026-11-22) lineage edges preserve causal order via unique seq_order."""
        with closing(sqlite3.connect(str(DB_PATH))) as conn:
            rows = conn.execute(
                """
                SELECT seq_order, as_of, source_id, target_id
                FROM epistemic_lineage
                WHERE as_of = '2026-11-22'
                ORDER BY seq_order
                """
            ).fetchall()
            self.assertGreaterEqual(len(rows), 15)
            seqs = [r[0] for r in rows]
            self.assertEqual(seqs, sorted(set(seqs)), "seq_order must be strictly increasing & unique")
            # Confirm X-30 same-day chain order: GOAL -> POSE -> PAIR -> FIXED_GEOMETRY
            edges = {(r[2], r[3]): r[0] for r in rows}
            self.assertLess(edges[("V-D-LEWM-POSE-READOUT", "V-D-LEWM-GOAL-OBJECTIVE")], edges[("V-D-LEWM-PAIR-READOUT", "V-D-LEWM-POSE-READOUT")])
            self.assertLess(edges[("V-D-LEWM-PAIR-READOUT", "V-D-LEWM-POSE-READOUT")], edges[("V-D-PUSHT-FIXED-GEOMETRY", "V-D-LEWM-PAIR-READOUT")])

        # Verify duplicate seq_order fails UNIQUE constraint
        db_copy = self.tmpdir / "seq_unique.sqlite3"
        shutil.copy2(DB_PATH, db_copy)
        with closing(sqlite3.connect(str(db_copy))) as conn:
            with self.assertRaises(sqlite3.IntegrityError):
                conn.execute(
                    """
                    INSERT INTO epistemic_lineage VALUES
                    ('EL-DUP-SEQ', 1, '2026-11-22', 'Tester', 'A', 'decision', 'refines',
                     'B', 'decision', 'scoped_only', 'dup', 'none', NULL)
                    """
                )

    def test_04_diamond_support_group_partial_vs_total_withdrawal(self) -> None:
        """Case 4: Live_R(v) survives partial withdrawal (a OR b) and collapses cleanly on total withdrawal."""
        db_copy = self.tmpdir / "diamond.sqlite3"
        shutil.copy2(DB_PATH, db_copy)
        with closing(sqlite3.connect(str(db_copy))) as conn:
            conn.execute("PRAGMA foreign_keys = ON")
            # Build diamond + chained dependent records:
            # Foundations: PREM-A, PREM-B (unrevoked, no collapsed groups)
            # Diamond: CLAIM-V supported by G1={PREM-A} OR G2={PREM-B}
            # Downstream: CLAIM-W supported by {CLAIM-V}
            # Single-group sibling: CLAIM-Z supported only by {PREM-A}
            conn.execute("INSERT INTO files VALUES ('test/fixture.json', 0, '00')")
            for rid in ("PREM-A", "PREM-B", "CLAIM-V", "CLAIM-W", "CLAIM-Z"):
                conn.execute("INSERT INTO records VALUES (?, 'finding', 'test/fixture.json')", (rid,))
            conn.execute("INSERT INTO support_groups VALUES ('SG-TEST-1', 'CLAIM-V', 'Path A')")
            conn.execute("INSERT INTO support_groups VALUES ('SG-TEST-2', 'CLAIM-V', 'Path B')")
            conn.execute("INSERT INTO support_groups VALUES ('SG-TEST-W', 'CLAIM-W', 'Chain from V')")
            conn.execute("INSERT INTO support_groups VALUES ('SG-TEST-Z', 'CLAIM-Z', 'Only A')")
            conn.execute("INSERT INTO support_group_members VALUES ('SG-TEST-1', 'PREM-A')")
            conn.execute("INSERT INTO support_group_members VALUES ('SG-TEST-2', 'PREM-B')")
            conn.execute("INSERT INTO support_group_members VALUES ('SG-TEST-W', 'CLAIM-V')")
            conn.execute("INSERT INTO support_group_members VALUES ('SG-TEST-Z', 'PREM-A')")
            conn.commit()

            def live_set() -> set[str]:
                return {r[0] for r in conn.execute("SELECT id FROM live_records")}

            def review_map() -> dict[str, tuple]:
                return {
                    r[0]: r
                    for r in conn.execute(
                        "SELECT record_id, support_status, total_groups, surviving_groups, collapsed_groups, is_live FROM needs_review"
                    )
                }

            self.assertTrue({"PREM-A", "PREM-B", "CLAIM-V", "CLAIM-W", "CLAIM-Z"} <= live_set())

            # Partial withdrawal: invalidate PREM-A only
            conn.execute(
                """
                INSERT INTO epistemic_lineage VALUES
                ('EL-T1', 501, '2026-11-24', 'Terra', 'SRC-1', 'analysis', 'invalidates',
                 'PREM-A', 'finding', 'invalidated_methodology', 'Path A flawed', 'Fix A', NULL)
                """
            )
            conn.commit()
            live = live_set()
            rev = review_map()
            self.assertNotIn("PREM-A", live)
            self.assertNotIn("CLAIM-Z", live, "Single-support record CLAIM-Z must collapse")
            self.assertIn("CLAIM-V", live, "Disjunctive record CLAIM-V must survive via PREM-B")
            self.assertIn("CLAIM-W", live, "Downstream CLAIM-W must remain live via surviving CLAIM-V")
            self.assertEqual(rev["CLAIM-Z"][1], "collapsed_support")
            self.assertEqual(rev["CLAIM-V"][1], "surviving_alternate")
            self.assertEqual((rev["CLAIM-V"][2], rev["CLAIM-V"][3], rev["CLAIM-V"][4]), (2, 1, 1))

            # Total withdrawal: falsify PREM-B too -> CLAIM-V and CLAIM-W both collapse
            conn.execute(
                """
                INSERT INTO epistemic_lineage VALUES
                ('EL-T2', 502, '2026-11-24', 'Terra', 'SRC-2', 'analysis', 'falsifies',
                 'PREM-B', 'finding', 'falsified', 'Path B also falsified', 'New path', NULL)
                """
            )
            conn.commit()
            live = live_set()
            rev = review_map()
            self.assertNotIn("CLAIM-V", live, "CLAIM-V must collapse once both A and B fail")
            self.assertNotIn("CLAIM-W", live, "CLAIM-W must transitively collapse when CLAIM-V collapses")
            self.assertEqual(rev["CLAIM-V"][1], "collapsed_support")
            self.assertEqual((rev["CLAIM-V"][2], rev["CLAIM-V"][3], rev["CLAIM-V"][4]), (2, 0, 2))
            self.assertEqual(rev["CLAIM-W"][1], "collapsed_support")

    def test_05_atlas_html_escaping_xss_and_git_stamp(self) -> None:
        """Case 5: workflow/kb atlas safely HTML-escapes & JSON-escapes adversarial XSS strings."""
        db_copy = self.tmpdir / "xss.sqlite3"
        shutil.copy2(DB_PATH, db_copy)
        xss_payload = '<script>alert("xss")</script><img src=x onerror=alert(1)> & "\'</script>'
        with closing(sqlite3.connect(str(db_copy))) as conn:
            conn.execute(
                """
                INSERT INTO epistemic_lineage VALUES
                ('EL-XSS-1', 901, '2026-11-24', 'Attacker', 'AN-X32-VIDEO-TRANSFER', 'analysis', 'refines',
                 'C-002', 'claim', 'scoped_only', ?, 'Reopen <tag>', NULL)
                """,
                (xss_payload,),
            )
            conn.commit()

        atlas_out = self.tmpdir / "atlas.html"
        proc = self._run_kb(
            "atlas",
            "--db", str(db_copy),
            "--output", str(atlas_out),
            "--git-sha", "deadbeef<script>1234",
            "--json",
        )
        res = json.loads(proc.stdout)
        self.assertTrue(atlas_out.is_file())
        content = atlas_out.read_text(encoding="utf-8")

        # Raw unescaped XSS tags or raw closing </script> inside JSON payload must NEVER appear
        self.assertNotIn('<script>alert("xss")</script>', content)
        self.assertNotIn("<img src=x onerror=alert(1)>", content)
        self.assertNotIn("deadbeef<script>1234", content)
        self.assertIn(html.escape("deadbeef<script>1234", quote=True), content)
        self.assertIn("\\u003cscript\\u003ealert", content)
        self.assertIn(str(res["bytes"]), str(len(content.encode("utf-8"))))

    def test_06_include_superseded_and_atomic_amend_supersede_and_dag_checks(self) -> None:
        """Case 6: search hides superseded by default, --include-superseded reveals them, amend/supersede atomically rebuild & reject cycles."""
        # Part A: live vs --include-superseded on production DB (read-only)
        live_proc = self._run_kb("search", "--json", "V-D-WEIGHTS-READOUT")
        live_hits = json.loads(live_proc.stdout)
        live_ids = {r["id"] for r in live_hits["results"]}
        self.assertNotIn("V-D-WEIGHTS-READOUT", live_ids, "Superseded decision must be excluded from active-only search")
        self.assertGreaterEqual(live_hits["suppressed_count"], 1)

        all_proc = self._run_kb("search", "--include-superseded", "--json", "V-D-WEIGHTS-READOUT")
        all_hits = json.loads(all_proc.stdout)
        all_ids = {r["id"]: r for r in all_hits["results"]}
        self.assertIn("V-D-WEIGHTS-READOUT", all_ids)
        self.assertEqual(all_ids["V-D-WEIGHTS-READOUT"]["is_revoked"], 1)

        # Verify bidirectional EXCEPT invariant & count equality hold right now
        with closing(sqlite3.connect(str(DB_PATH))) as conn:
            d1 = conn.execute("SELECT id FROM records EXCEPT SELECT id FROM search").fetchall()
            d2 = conn.execute("SELECT id FROM search EXCEPT SELECT id FROM records").fetchall()
            self.assertEqual(d1, [])
            self.assertEqual(d2, [])

        # Part B: isolated temp repo copy for atomic supersede + amend + cycle rollback
        repo = self.tmpdir / "repo_amend"
        _clone_minimal_kb_root(repo)
        test_db = repo / "knowledge" / "violet.sqlite3"

        proc_sup = self._run_kb(
            "--root", str(repo),
            "--db", str(test_db),
            "--json",
            "supersede", "F-168",
            "--by", "F-173",
            "--reason", "Test supersession in isolated repo",
            "--reopen-trigger", "Fresh independent cohort",
        )
        sup_res = json.loads(proc_sup.stdout)
        self.assertEqual(sup_res["edge"]["target_id"], "F-168")
        # Verify search hides F-168 after supersession & stale report reflects collapse on AN-X32-SOURCE-SUPPORT-COUNTEREXAMPLE
        check_search = self._run_kb("--root", str(repo), "--db", str(test_db), "--json", "search", "F-168")
        self.assertNotIn("F-168", {r["id"] for r in json.loads(check_search.stdout)["results"]})

        # Verify build.py --check on isolated clone validates shard hashes & DB parity
        build_mod = _load_build_from(repo)
        with closing(sqlite3.connect(str(test_db))) as existing, closing(sqlite3.connect(":memory:")) as rebuilt:
            build_mod.populate(rebuilt, root=repo)
            build_mod.check_integrity(rebuilt)
            build_mod.compare(existing, rebuilt)

        # Part C: Inject a cyclic edge (F-173 superseded by F-168 which creates F-173 <-> F-168 cycle!)
        # Verify cmd_revise rejects cycle AND rolls back manifest + amendments.json atomically!
        manifest_before = (repo / "knowledge" / "records" / "manifest.json").read_bytes()
        amend_before = (repo / "knowledge" / "records" / "amendments.json").read_bytes()
        cyc_proc = self._run_kb(
            "--root", str(repo),
            "--db", str(test_db),
            "supersede", "F-173",
            "--by", "F-168",
            "--reason", "Cycle attempt",
            check=False,
        )
        self.assertNotEqual(cyc_proc.returncode, 0, "DAG cycle must be rejected")
        self.assertEqual((repo / "knowledge" / "records" / "manifest.json").read_bytes(), manifest_before)
        self.assertEqual((repo / "knowledge" / "records" / "amendments.json").read_bytes(), amend_before)


class TestZeroLossStorage(unittest.TestCase):
    def setUp(self) -> None:
        self.tmpdir = _make_workdir("violet_x33_storage_")
        self.addCleanup(_cleanup_workdir, self.tmpdir)

    def _run_storage(self, *args: str, env: dict | None = None, check: bool = True) -> subprocess.CompletedProcess[str]:
        proc = subprocess.run(
            [str(STORAGE_CLI), *args],
            cwd=str(ROOT),
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        if check and proc.returncode != 0:
            self.fail(
                f"storage {' '.join(args)} failed ({proc.returncode}):\n"
                f"STDOUT:{proc.stdout}\nSTDERR:{proc.stderr}"
            )
        return proc

    def test_07_inventory_hardlinks_and_incremental_detection(self) -> None:
        """Inventory distinguishes exclusive vs shared cross-tree hardlinks and Cargo incremental caches."""
        data_root = self.tmpdir / "data"
        tree_a = data_root / "x30-runs" / "weights"
        tree_b = data_root / "x31-runs" / "weights"
        incr = data_root / "x32-runs" / "trash" / "target" / "debug" / "incremental"
        tree_a.mkdir(parents=True)
        tree_b.mkdir(parents=True)
        incr.mkdir(parents=True)

        shared_file = tree_a / "shared_blob.bin"
        shared_file.write_bytes(b"A" * 32768)
        os.link(shared_file, tree_b / "shared_blob.bin")
        (tree_a / "unique_a.bin").write_bytes(b"B" * 16384)
        (incr / "dep.o").write_bytes(b"C" * 8192)

        proc = self._run_storage("--root", str(data_root), "--json", "inventory")
        inv = json.loads(proc.stdout)
        scan = inv["scan"]
        self.assertEqual(scan["unique_inodes"], 3)
        self.assertEqual(scan["hardlinked_inodes"], 1)
        self.assertEqual(len(scan["incremental_caches"]), 1)
        self.assertGreater(scan["incremental_total_bytes"], 0)
        by_bucket = {b["name"]: b for b in scan["buckets"]}
        self.assertGreater(by_bucket["x30-runs"]["shared_hardlink_bytes"], 0)
        self.assertEqual(
            by_bucket["x30-runs"]["shared_hardlink_bytes"],
            by_bucket["x31-runs"]["shared_hardlink_bytes"],
        )

    def test_08_full_local_rclone_seal_offload_evict_hydrate_and_drift_guard(self) -> None:
        """End-to-end real rclone lifecycle: seal -> offload -> verify -> evict -> hydrate, plus source-drift/corruption blocks."""
        src_root = self.tmpdir / "local_data"
        bundle_src = src_root / "x29-artifact"
        (bundle_src / "sub").mkdir(parents=True)
        (bundle_src / "weights.bin").write_bytes(os.urandom(48 * 1024))
        (bundle_src / "sub" / "notes.txt").write_text("epoch1 provenance text\n", encoding="utf-8")
        os.symlink("notes.txt", bundle_src / "sub" / "notes_link.txt")

        bundles_dir = self.tmpdir / "sealed_bundles"
        remote_dir = self.tmpdir / "local_remote"
        remote_dir.mkdir(parents=True)
        state_file = self.tmpdir / "storage_state.json"

        # 1. Seal + local verify
        seal_proc = self._run_storage(
            "--state-file", str(state_file),
            "--json",
            "seal", str(bundle_src),
            "--bundle-id", "BND-X29-TEST",
            "--out-dir", str(bundles_dir),
        )
        sealed = json.loads(seal_proc.stdout)
        self.assertEqual(sealed["status"], "sealed")
        self.assertTrue(Path(sealed["archive_path"]).is_file())
        self.assertTrue(Path(sealed["sha_path"]).is_file())

        # 2. Cannot evict BEFORE offload+restore verify
        pre_evict = self._run_storage(
            "--state-file", str(state_file),
            "--remote", str(remote_dir),
            "--json",
            "evict", "BND-X29-TEST",
            check=False,
        )
        self.assertNotEqual(pre_evict.returncode, 0)
        self.assertEqual(json.loads(pre_evict.stdout)["evicted_bytes"], 0)
        self.assertTrue(bundle_src.is_dir())

        # 3. Offload to real local rclone remote (copyto --immutable --checksum + check + fresh restore verify)
        off_proc = self._run_storage(
            "--state-file", str(state_file),
            "--remote", str(remote_dir),
            "--json",
            "offload", "BND-X29-TEST",
        )
        offloaded = json.loads(off_proc.stdout)
        self.assertEqual(offloaded["status"], "offloaded_verified")
        self.assertIsNotNone(offloaded["restore_verified_at"])

        # 4. Corrupt remote copy -> evict MUST fail closed with 0 B deleted!
        remote_archive = remote_dir / "BND-X29-TEST" / "BND-X29-TEST.tar.zst"
        orig_remote_bytes = remote_archive.read_bytes()
        remote_archive.write_bytes(b"CORRUPTED" + orig_remote_bytes[9:])
        corrupt_evict = self._run_storage(
            "--state-file", str(state_file),
            "--remote", str(remote_dir),
            "--json",
            "evict", "BND-X29-TEST",
            check=False,
        )
        self.assertNotEqual(corrupt_evict.returncode, 0)
        self.assertEqual(json.loads(corrupt_evict.stdout)["evicted_bytes"], 0)
        self.assertTrue((bundle_src / "weights.bin").is_file())
        # Restore valid remote bytes
        remote_archive.write_bytes(orig_remote_bytes)

        # 5. Source drift guard: append extra file -> evict refuses with 0 B deleted!
        extra_file = bundle_src / "unsealed_edit.txt"
        extra_file.write_text("not in manifest\n", encoding="utf-8")
        drift_evict = self._run_storage(
            "--state-file", str(state_file),
            "--remote", str(remote_dir),
            "--json",
            "evict", "BND-X29-TEST",
            check=False,
        )
        self.assertNotEqual(drift_evict.returncode, 0)
        self.assertEqual(json.loads(drift_evict.stdout)["evicted_bytes"], 0)
        extra_file.unlink()

        # 6. Clean evict succeeds once remote & local parity verify cleanly
        orig_weights = (bundle_src / "weights.bin").read_bytes()
        ev_proc = self._run_storage(
            "--state-file", str(state_file),
            "--remote", str(remote_dir),
            "--json",
            "evict", "BND-X29-TEST",
        )
        ev_res = json.loads(ev_proc.stdout)
        self.assertTrue(ev_res["evicted"])
        self.assertGreater(ev_res["evicted_bytes"], 0)
        self.assertFalse(bundle_src.exists())

        # 7. Hydrate from remote & check byte-for-byte + symlink parity
        restored = src_root / "x29-artifact-hydrated"
        hy_proc = self._run_storage(
            "--state-file", str(state_file),
            "--remote", str(remote_dir),
            "--json",
            "hydrate", "BND-X29-TEST",
            "--dest", str(restored),
        )
        hy_res = json.loads(hy_proc.stdout)
        self.assertTrue(hy_res["hydrated"])
        self.assertEqual((restored / "weights.bin").read_bytes(), orig_weights)
        self.assertEqual((restored / "sub" / "notes.txt").read_text(encoding="utf-8"), "epoch1 provenance text\n")
        self.assertEqual(os.readlink(restored / "sub" / "notes_link.txt"), "notes.txt")

    def test_09_fail_closed_invalid_grant_and_custody_blocks(self) -> None:
        """Eviction strictly returns 0 B deleted when rclone surfaces Drive invalid_grant; custody restrictions block offload/evict."""
        # Create fake rclone binary simulating Google Drive invalid_grant error
        bin_dir = self.tmpdir / "fake_bin"
        bin_dir.mkdir(parents=True)
        fake_rclone = bin_dir / "rclone"
        fake_rclone.write_text(
            "#!/bin/sh\n"
            "cat >&2 <<'EOF'\n"
            "2026/11/24 15:00:00 CRITICAL: Failed to create file system for \"moiric-google-drive:moiric-hub\": couldn't fetch token: invalid_grant: maybe token expired? - try refreshing with \"rclone config reconnect moiric-google-drive:\"\n"
            "EOF\n"
            "exit 1\n",
            encoding="utf-8",
        )
        fake_rclone.chmod(stat.S_IRWXU)
        fake_env = dict(os.environ)
        fake_env["PATH"] = f"{bin_dir}:{fake_env.get('PATH', '')}"

        # Stage a pre-verified bundle in state + a local file that MUST NOT be deleted
        data_dir = self.tmpdir / "protected_local"
        data_dir.mkdir()
        payload_file = data_dir / "model.bin"
        payload_file.write_bytes(b"Z" * 16384)
        bundles_dir = self.tmpdir / "bundles_grant"
        state_file = self.tmpdir / "state_grant.json"

        self._run_storage(
            "--state-file", str(state_file),
            "--json",
            "seal", str(data_dir),
            "--bundle-id", "BND-GRANT",
            "--out-dir", str(bundles_dir),
        )
        # Simulate that bundle was offloaded earlier BEFORE token expired
        st = json.loads(state_file.read_text())
        st["bundles"]["BND-GRANT"]["status"] = "offloaded_verified"
        st["bundles"]["BND-GRANT"]["restore_verified_at"] = "2026-11-22T00:00:00Z"
        st["bundles"]["BND-GRANT"]["remote_dir"] = "moiric-google-drive:moiric-hub/BND-GRANT"
        st["bundles"]["BND-GRANT"]["remote_uri"] = "moiric-google-drive:moiric-hub/BND-GRANT/BND-GRANT.tar.zst"
        state_file.write_text(json.dumps(st, indent=2))

        # Status must detect invalid_grant, surface reconnect cmd, report 0 B reclaimable
        stat_proc = self._run_storage(
            "--root", str(data_dir),
            "--state-file", str(state_file),
            "--remote", "moiric-google-drive:moiric-hub",
            "--json",
            "status",
            env=fake_env,
            check=False,
        )
        self.assertNotEqual(stat_proc.returncode, 0)
        stat_obj = json.loads(stat_proc.stdout)
        self.assertEqual(stat_obj["remote"]["error_kind"], "invalid_grant")
        self.assertEqual(stat_obj["remote"]["reconnect_cmd"], "rclone config reconnect moiric-google-drive:")
        self.assertFalse(stat_obj["evict_allowed_global"])
        self.assertEqual(stat_obj["reclaimable_now_bytes"], 0)

        # Evict MUST refuse with 0 B deleted and preserve local file intact!
        ev_proc = self._run_storage(
            "--state-file", str(state_file),
            "--remote", "moiric-google-drive:moiric-hub",
            "--json",
            "evict", "BND-GRANT",
            env=fake_env,
            check=False,
        )
        self.assertNotEqual(ev_proc.returncode, 0)
        ev_obj = json.loads(ev_proc.stdout)
        self.assertFalse(ev_obj["evicted"])
        self.assertEqual(ev_obj["evicted_bytes"], 0)
        self.assertEqual(ev_obj["reason"], "invalid_grant")
        self.assertEqual(ev_obj["reconnect_cmd"], "rclone config reconnect moiric-google-drive:")
        self.assertTrue(payload_file.is_file(), "Fail-closed eviction MUST NOT delete local file on invalid_grant")

        # Local-custody-restricted bundle cannot even be offloaded to valid local remote
        remote_dir = self.tmpdir / "valid_remote"
        remote_dir.mkdir()
        self._run_storage(
            "--state-file", str(state_file),
            "--json",
            "seal", str(data_dir),
            "--bundle-id", "BND-SONAR-RESTRICTED",
            "--custody-class", "local_custody_restricted",
            "--out-dir", str(bundles_dir),
        )
        off_restricted = self._run_storage(
            "--state-file", str(state_file),
            "--remote", str(remote_dir),
            "--json",
            "offload", "BND-SONAR-RESTRICTED",
            check=False,
        )
        self.assertNotEqual(off_restricted.returncode, 0)


if __name__ == "__main__":
    unittest.main()
