"""Regression checks for the boundaries of recoverable scratch cleanup."""

import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from lifecycle import directory, digest_file, reconcile, retire, run, save_new


class ScratchRetirementTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir="/data/tmp")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for name in ("attempts", "scratch", "trash"):
            directory(self.root / name)

    def make_attempt(self, name, terminal):
        attempt = directory(self.root / "attempts" / name)
        scratch = directory(self.root / "scratch" / name)
        (scratch / "frame").write_bytes(b"temporary")
        save_new(attempt / "launch.json", {"scratch": f"scratch/{name}", "reserved_seconds": 30})
        output = attempt / "output"
        output.write_bytes(b"preserved")
        if terminal:
            save_new(attempt / "terminal.json",
                     {"attempt": name, "charged_seconds": 5, "files": {"output": digest_file(output)}})
        return attempt, scratch

    def test_preflight_only_moves_closed_attempt_scratch(self):
        closed, old = self.make_attempt("closed", True)
        _running, live = self.make_attempt("running", False)
        self.assertEqual(35, reconcile(self.root))
        self.assertFalse(old.exists())
        self.assertTrue(live.is_dir())
        self.assertEqual(b"temporary", (self.root / "trash/closed/frame").read_bytes())
        self.assertEqual(b"preserved", (closed / "output").read_bytes())

    def test_mismatched_manifest_cannot_retire_another_attempt(self):
        closed, scratch = self.make_attempt("closed", True)
        (closed / "launch.json").write_text(json.dumps({"scratch": "scratch/other"}))
        with self.assertRaises(ValueError):
            retire(self.root, closed)
        self.assertTrue(scratch.is_dir())

    def test_corrupted_archive_preserves_scratch(self):
        closed, scratch = self.make_attempt("closed", True)
        (closed / "output").write_bytes(b"changed")
        with self.assertRaises(ValueError):
            retire(self.root, closed)
        self.assertTrue(scratch.is_dir())

    def test_symlink_scratch_cannot_retire_source(self):
        closed, scratch = self.make_attempt("closed", True)
        source = self.root / "unrelated-source"
        scratch.rename(source)
        scratch.symlink_to(source, target_is_directory=True)
        with self.assertRaises(ValueError):
            retire(self.root, closed)
        self.assertEqual(b"temporary", (source / "frame").read_bytes())

    def test_revision_failure_cannot_leave_an_unreconcilable_attempt(self):
        checkout = Path(__file__).resolve().parents[2]
        with patch("lifecycle.Path.cwd", return_value=checkout), patch(
            "lifecycle.subprocess.check_output",
            side_effect=subprocess.CalledProcessError(1, ["jj", "log"]),
        ):
            with self.assertRaises(subprocess.CalledProcessError):
                run(self.root, "stale-revision", 10, ["/usr/bin/true"])
        self.assertFalse((self.root / "attempts/stale-revision").exists())
        self.assertFalse((self.root / "scratch/stale-revision").exists())
        self.assertEqual(reconcile(self.root), 0)

    def test_gpu_film_slot_binds_the_canonical_attempt_and_worker(self):
        checkout = self.root / "checkout"
        worker = checkout / "workflow/run-gpu"
        worker_source = worker.with_name("run-cpu")
        profile = checkout / "experiments/X-31/gpu/film.json"
        for path in (worker_source, profile):
            path.parent.mkdir(parents=True)
            path.touch()
        worker.symlink_to(worker_source.name)
        root = directory(self.root / "x31-runs")
        for name in ("attempts", "scratch", "trash"):
            directory(root / name)
        with patch("lifecycle.Path.cwd", return_value=checkout), patch(
            "lifecycle.subprocess.check_output", return_value="a" * 40,
        ), patch("lifecycle.subprocess.run", return_value=subprocess.CompletedProcess([], 0)) as launch:
            with self.assertRaisesRegex(ValueError, "reviewed X-31 film profile"):
                run(root, "x31-creator-kurzgesagt-vision-01", 10, ["runner", "mit"], gpu_build_receipt=profile)
            self.assertEqual(list((root / "attempts").iterdir()), [])
            run(root, "x31-publisher-mit-vision-01", 10, ["runner", "mit"], gpu_build_receipt=profile)
            self.assertIn(str(worker), launch.call_args.args[0])
            self.assertIn(str(profile), launch.call_args.args[0])
            manifest = root / "attempts/x31-publisher-mit-vision-01/launch.json"
            self.assertEqual(json.loads(manifest.read_bytes())["worker"], digest_file(worker_source)["sha256"])


if __name__ == "__main__":
    unittest.main()
