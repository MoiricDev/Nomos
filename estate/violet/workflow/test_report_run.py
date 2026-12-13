"""Exercise the reporting boundary without writing to the live collector."""

from hashlib import sha256
import importlib.machinery
import importlib.util
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch


LOADER = importlib.machinery.SourceFileLoader(
    "violet_report_run", str(Path(__file__).with_name("report-run"))
)
SPEC = importlib.util.spec_from_loader(LOADER.name, LOADER)
report_run = importlib.util.module_from_spec(SPEC)
LOADER.exec_module(report_run)


class ReportingTest(unittest.TestCase):
    def setUp(self):
        preferred = Path("/data/tmp")
        workspace = TemporaryDirectory(dir=preferred if preferred.is_dir() else None)
        self.addCleanup(workspace.cleanup)
        root = Path(workspace.name)
        self.args = SimpleNamespace(
            receipt=root / "worker.json", study="Transition benchmark", run_id="benchmark-10",
            arm="control", seed=0, dataset_sha256="d" * 64, evaluator_sha256="e" * 64,
            result_sha256="b" * 64,
            state_dir=root / "outbox", socket=root / "spindle.sock", query_timeout=0,
        )
        record = {
            "status": "interrupted", "finished_at": "2026-11-18T14:03:04+00:00",
            "service_exit": 130, "source_revision": "a" * 40, "elapsed_seconds": 0.24,
            "memory_peak_bytes": 12345, "command": ["opaque exercise parameters"],
            "cwd": "/private/fixture", "error": "private diagnostic",
            "gpu": {"sampled_peak_bytes": 111, "observer_peak_bytes": 55, "uuid": "private device"},
        }
        self.args.receipt.write_text(json.dumps(record))
        self.raw = self.args.receipt.read_bytes()
        self.timestamp, self.fields = report_run.project(self.args)
        self.state = self.args.state_dir / (self.fields["run_id"] + ".json")
        for name, value in (("socket_ready", True), ("spindle_frontier", None)):
            mock = patch.object(report_run, name, return_value=value)
            mock.start()
            self.addCleanup(mock.stop)

    def test_projection_uses_only_selected_fields_and_stable_exhibit_id(self):
        result = json.dumps(self.fields)
        for private in ("opaque exercise", "/private", "private diagnostic", "private device"):
            self.assertNotIn(private, result)
        self.assertEqual(self.fields["receipt_sha256"], sha256(self.raw).hexdigest())
        self.assertEqual(self.fields["result_sha256"], "b" * 64)
        self.assertEqual(self.fields["outcome"], "interrupted")
        self.assertEqual(self.fields["host_worker_peak_bytes"], 12345)
        self.assertEqual(self.fields["host_observer_peak_bytes"], 55)
        self.assertEqual(self.fields["device_sampled_peak_bytes"], 111)
        self.assertEqual(report_run.project(self.args), (self.timestamp, self.fields))
        self.args.result_sha256 = "/private/raw-result.json"
        with self.assertRaisesRegex(ValueError, "hexadecimal digest"):
            report_run.project(self.args)
        self.args.result_sha256 = None
        self.assertNotIn("result_sha256", report_run.project(self.args)[1])
        incomplete = json.loads(self.raw)
        del incomplete["service_exit"]
        self.args.receipt.write_text(json.dumps(incomplete))
        with self.assertRaisesRegex(ValueError, "final service exit"):
            report_run.project(self.args)

    def test_local_custody_survives_projection_timeout_and_avoids_resend(self):
        with patch.object(report_run, "send_adapter") as send, patch.object(report_run, "readback") as read:
            send.return_value = {"method": "spindle_receipt", "receipt": {"id": 2}}
            read.side_effect = [False, True, True]
            pending = report_run.publish(self.args, self.timestamp, self.fields)
            self.assertEqual(pending["status"], "pending_query")
            self.assertTrue(pending["local_custody"])
            for _ in range(2):
                complete = report_run.publish(self.args, self.timestamp, self.fields)
                self.assertEqual(complete["status"], "reported")
            send.assert_called_once()
        self.assertEqual(json.loads(self.state.read_text())["custody"]["receipt"]["id"], 2)
        self.assertEqual(self.args.receipt.read_bytes(), self.raw)

    def test_unavailable_collector_preserves_retryable_original_evidence(self):
        with patch.object(report_run, "send_adapter") as send, patch.object(report_run, "readback") as read:
            report_run.socket_ready.side_effect = [False, True]
            send.return_value = {"method": "spindle_receipt"}
            read.return_value = True
            pending = report_run.publish(self.args, self.timestamp, self.fields)
            self.assertEqual(pending["status"], "pending_custody")
            self.assertIsNone(pending["custody_evidence"])
            self.assertEqual(json.loads(self.state.read_text())["fields"], self.fields)
            send.assert_not_called()
            recovered = report_run.publish(self.args, self.timestamp, self.fields)
            self.assertEqual(recovered["status"], "reported")
            send.assert_called_once()
        self.assertEqual(self.args.receipt.read_bytes(), self.raw)
        with self.assertRaisesRegex(ValueError, "different receipt"):
            report_run.publish(self.args, self.timestamp, {**self.fields, "receipt_sha256": "f" * 64})

    def test_projection_recovers_an_unknown_custody_outcome(self):
        with patch.object(report_run, "send_adapter") as send, patch.object(report_run, "readback") as read:
            send.side_effect = TimeoutError()
            report_run.publish(self.args, self.timestamp, self.fields)
            read.return_value = False
            pending = report_run.publish(self.args, self.timestamp, self.fields)
            self.assertEqual(pending["status"], "pending_custody")
            read.return_value = True
            recovered = report_run.publish(self.args, self.timestamp, self.fields)
            self.assertTrue(recovered["query_visible"])
            self.assertFalse(recovered["local_custody"])
            self.assertEqual(recovered["custody_evidence"], "fabric_projection")
            send.assert_called_once()
        self.assertEqual(json.loads(self.state.read_text())["custody"]["method"], "fabric_projection")

    def test_lost_adapter_reply_is_recovered_from_exact_durable_spindle_record(self):
        envelope = {
            "version": 3, "identity": {"producer": report_run.PRODUCER},
            "context": {"run_id": self.fields["run_id"]}, "timestamp_ns": self.timestamp,
            "data": {"kind": "json_log", "fields": self.fields},
        }
        report_run.spindle_frontier.side_effect = [["origin", 10], ["origin", 11]]
        with (patch.object(report_run, "send_adapter", side_effect=TimeoutError()) as send,
              patch.object(report_run, "spindle_request") as request,
              patch.object(report_run, "readback", return_value=True)):
            report_run.publish(self.args, self.timestamp, self.fields)
            request.return_value = {"result": "records", "records": [[11, envelope]]}
            result = report_run.publish(self.args, self.timestamp, self.fields)
            self.assertTrue(result["local_custody"])
            self.assertEqual(result["custody_evidence"], "spindle_read")
            send.assert_called_once()
        self.assertEqual(json.loads(self.state.read_text())["custody"]["record_id"], 11)

    def test_adapter_confirms_the_admitted_identity(self):
        ack = {"id": 4, "identity": {"producer": "violet-research", "sequence": 1}}
        replies = [{"admission": {"accepted": {"sequence": 1}}}, {"receipt": ack}, {}]
        with patch.object(report_run.subprocess, "run") as run:
            run.return_value = subprocess.CompletedProcess([], 0, "\n".join(map(json.dumps, replies)), "")
            self.assertEqual(
                report_run.send_adapter(self.args.socket, self.timestamp, self.fields)["receipt"], ack
            )
            self.assertNotIn("opaque exercise", run.call_args.kwargs["input"])
            ack["identity"]["sequence"] = 2
            run.return_value.stdout = "\n".join(map(json.dumps, replies))
            with self.assertRaisesRegex(ValueError, "did not confirm custody"):
                report_run.send_adapter(self.args.socket, self.timestamp, self.fields)

    def test_summary_counts_identical_projection_rows_once_and_rejects_conflicts(self):
        with patch.object(report_run, "query") as query:
            query.return_value = [self.fields, self.fields.copy()]
            self.assertEqual(report_run.summarize("1h"), {"run_count": 1, "runs": [self.fields]})
            query.return_value[1]["receipt_sha256"] = "f" * 64
            with self.assertRaisesRegex(ValueError, "conflicting evidence"):
                report_run.summarize("1h")


if __name__ == "__main__":
    unittest.main()
