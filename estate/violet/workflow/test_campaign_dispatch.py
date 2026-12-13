import importlib.machinery
import importlib.util
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch


loader = importlib.machinery.SourceFileLoader(
    "campaign_dispatch", str(Path(__file__).with_name("campaign-dispatch"))
)
spec = importlib.util.spec_from_loader(loader.name, loader)
dispatch = importlib.util.module_from_spec(spec)
loader.exec_module(dispatch)


class DispatchTest(unittest.TestCase):
    def setUp(self):
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.archive = Path(temporary.name)

    def attempt(self, status, seconds=None):
        area = self.archive / "example" / "attempts" / "original"
        area.mkdir(parents=True)
        receipt = area / "worker.json"
        record = {"phase": "x15-development", "receipt": str(receipt), "reserved_seconds": 30}
        dispatch.write(area / "attempt.json", record)
        if status:
            worker = {"status": status}
            if seconds is not None:
                worker["elapsed_seconds"] = seconds
            dispatch.write(receipt, worker)
        return receipt

    def test_terminal_failure_counts_against_original_reservation(self):
        self.attempt("error")
        self.assertEqual(dispatch.elapsed(self.archive)["x15-development"], 30)
        worker = self.archive / "example/attempts/original/worker.json"
        dispatch.write(worker, {"status": "failed", "elapsed_seconds": 1.5})
        self.assertEqual(dispatch.elapsed(self.archive)["x15-development"], 1.5)

    def test_inactive_unit_allows_durable_conservative_reconciliation(self):
        self.attempt(None)
        with self.assertRaisesRegex(ValueError, "reconcile missing"):
            dispatch.elapsed(self.archive)
        for state in ("active", "inactive"):
            observed = subprocess.CompletedProcess([], 0, stdout=f"{state}\n")
            with patch.object(dispatch.subprocess, "run", return_value=observed):
                if state == "active":
                    with self.assertRaisesRegex(ValueError, "inactive worker"):
                        dispatch.reconcile_missing(self.archive, "example", "supervisor was interrupted")
                else:
                    dispatch.reconcile_missing(self.archive, "example", "supervisor was interrupted")
        self.assertEqual(dispatch.elapsed(self.archive)["x15-development"], 30)

    def test_complete_marker_checks_artifact_identity(self):
        receipt = self.attempt("passed", 2)
        folder = self.archive / "example"
        relative = str(receipt.relative_to(folder))
        dispatch.write(folder / "complete.json", {"files": {relative: dispatch.digest(receipt)}})
        self.assertTrue(dispatch.complete(self.archive, "example"))
        dispatch.write(receipt, {"status": "passed", "elapsed_seconds": 3})
        with self.assertRaisesRegex(ValueError, "changed artifacts"):
            dispatch.complete(self.archive, "example")
        receipt.unlink()
        receipt.symlink_to(folder / "complete.json")
        with self.assertRaisesRegex(ValueError, "regular file"):
            dispatch.complete(self.archive, "example")

    def test_import_rejects_missing_time_and_changed_receipt(self):
        receipt = self.archive / "prior-receipt.json"
        dispatch.write(receipt, {"status": "error"})
        with self.assertRaisesRegex(ValueError, "original reservation"):
            dispatch.import_receipt(self.archive, "qualification", receipt, None)
        with self.assertRaisesRegex(ValueError, "invalid original"):
            dispatch.import_receipt(self.archive, "qualification", receipt, -1)
        dispatch.import_receipt(self.archive, "qualification", receipt, 12)
        self.assertEqual(dispatch.elapsed(self.archive)["qualification"], 12)
        dispatch.write(receipt, {"status": "passed", "elapsed_seconds": 0.1})
        with self.assertRaisesRegex(ValueError, "receipt changed"):
            dispatch.elapsed(self.archive)


if __name__ == "__main__":
    unittest.main()
