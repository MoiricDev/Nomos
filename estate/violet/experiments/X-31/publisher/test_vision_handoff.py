"""Exercise archive admission with ordinary fixtures, without invoking any model."""

from argparse import Namespace
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

spec = spec_from_file_location("handoff", Path(__file__).with_name("vision-handoff.py"))
handoff = module_from_spec(spec)
spec.loader.exec_module(handoff)


def json_write(path, value):
    path.write_bytes(handoff.wire(value))


class HandoffTest(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.attempt = self.root / "gpu-test"
        self.output = self.attempt / "evidence/vision"
        self.output.mkdir(parents=True)
        self.checkpoint = {"model.safetensors": "a" * 64, "tokenizer.json": "b" * 64}
        self.policy = {"worker_profile": "prototype-test", "runtime_sha256": "c" * 64,
                       "method": "eager", "batch_size": 2}
        self.policy_sha = "d" * 64
        self.request = {"schema": handoff.REQUEST_SCHEMA, "source_id": "mit", "source_sha256": "e" * 64,
                        "projection_sha256": "f" * 64, "prompt": handoff.VISION_PROMPT,
                        "rows": [{"id": f"w{n:04}", "file": f"w{n:04}/contact.png", "sha256": str(n) * 64}
                                 for n in range(2)]}
        self.rows = [{"id": row["id"], "input_sha256": row["sha256"], "text": row["id"],
                      "prompt_sha256": sha256(handoff.VISION_PROMPT.encode()).hexdigest(),
                      "device": "cuda", "method": "eager", "batch_size": 2,
                      "generated_token_ids": [10, 2], "timing": {"cold": {"wall_ns": 123}}}
                     for row in self.request["rows"]]
        self.receipt = {**{key: self.request[key] for key in ("source_id", "source_sha256", "projection_sha256")},
                        "schema": handoff.RECEIPT_SCHEMA, "request_sha256": sha256(handoff.wire(self.request)).hexdigest(),
                        "ordered_ids": [row["id"] for row in self.rows], "requested": 2, "admitted": 2,
                        "checkpoint": self.checkpoint, **self.policy}
        self.worker = {"status": "passed", "mode": "gpu", "physical_cores": 4,
                       "gpu": {"profile": "prototype-test", "gate_sha256": "a" * 64,
                               "initial_bytes": 0, "final_bytes": 0, "sampled_peak_bytes": 1000,
                               "hard_bytes": 2000}}
        for name in ("stdout.log", "stderr.log"):
            (self.attempt / name).touch()
        json_write(self.attempt / "launch.json", {"command": ["prototype"]})
        self.seal_test_archive()

    def seal_test_archive(self, status="passed"):
        predictions = self.output / "predictions.jsonl"
        predictions.write_bytes(b"".join(map(handoff.wire, self.rows)))
        self.receipt["predictions_sha256"] = handoff.digest(predictions)
        json_write(self.output / "receipt.json", self.receipt)
        json_write(self.attempt / "worker.json", self.worker)
        terminal = self.attempt / "terminal.json"
        files = {str(p.relative_to(self.attempt)): {"bytes": p.stat().st_size, "sha256": handoff.digest(p)}
                 for p in self.attempt.rglob("*") if p.is_file() and p != terminal}
        json_write(terminal, {"attempt": self.attempt.name, "status": status,
                              "command_exit": int(status != "passed"), "files": files})

    def load(self):
        return handoff.sealed_vision(self.attempt, self.request, self.policy, self.policy_sha, self.checkpoint)

    def test_attaches_the_exact_ordered_stream_and_provenance(self):
        attach, provenance = self.load()
        output = self.root / "vision"
        self.assertEqual(attach(handoff.vision_input(self.request), output), self.rows)
        self.assertEqual((output / "predictions.jsonl").read_bytes(), (self.output / "predictions.jsonl").read_bytes())
        self.assertEqual(provenance["gpu_terminal_sha256"], handoff.digest(self.attempt / "terminal.json"))
        self.assertEqual(handoff.json_file(output / "receipt.json")["backend"], "cuda")
        with self.assertRaisesRegex(ValueError, "requested different"):
            attach(list(reversed(handoff.vision_input(self.request))), self.root / "bad")

    def test_rejects_a_modified_terminal_artifact(self):
        (self.attempt / "stderr.log").write_text("changed")
        with self.assertRaisesRegex(ValueError, "differs from its seal"):
            self.load()

    def test_rejects_resealed_out_of_order_predictions(self):
        self.rows.reverse()
        self.seal_test_archive()
        with self.assertRaisesRegex(ValueError, "frozen input order"):
            self.load()

    def test_rejects_resealed_wrong_projection(self):
        self.receipt["projection_sha256"] = "0" * 64
        self.seal_test_archive()
        with self.assertRaisesRegex(ValueError, "approved projection"):
            self.load()

    def plan_arguments(self):
        plan = self.root / "mode.json"
        approved = self.root / "policy.json"
        json_write(approved, {"schema": handoff.POLICY_SCHEMA, **self.policy})
        return Namespace(project_attempt=self.root / "project", gpu_attempt=self.attempt,
                         output=plan, policy=approved, policy_sha256=handoff.digest(approved))

    def test_plan_selects_followup_without_assembling_models(self):
        args = self.plan_arguments()
        archive = handoff.verify_archive

        def terminal(path, evidence):
            if path == args.project_attempt:
                return path, {}, "2" * 64
            return archive(path, evidence)

        with (patch.object(handoff, "verify_archive", side_effect=terminal),
              patch.object(handoff, "load_request", return_value=self.request),
              patch.object(handoff, "profile", return_value=(None, None, self.checkpoint))):
            handoff.phase_plan(args)
            accepted = handoff.json_file(args.output)
            self.assertEqual(accepted["backend"], "cuda")
            self.assertEqual(accepted["project_attempt"], "project")
            self.assertEqual(accepted["project_terminal_sha256"], "2" * 64)
            self.rows.reverse()
            self.seal_test_archive()
            args.output = self.root / "cpu-mode.json"
            handoff.phase_plan(args)
            rejected = handoff.json_file(args.output)
            self.assertEqual(rejected["backend"], "cpu")
            self.assertEqual(rejected["projection_sha256"], accepted["projection_sha256"])
            self.assertEqual(rejected["request_sha256"], accepted["request_sha256"])
            self.assertIn("frozen input order", rejected["fallback_reason"])
            (self.attempt / "terminal.json").unlink()
            args.output = self.root / "ambiguous-mode.json"
            with self.assertRaisesRegex(ValueError, "no confirmed terminal"):
                handoff.phase_plan(args)
            self.assertFalse(args.output.exists())

    def test_failed_gpu_archive_and_whole_phase_cpu_fallback(self):
        self.seal_test_archive("failed")
        with self.assertRaisesRegex(ValueError, "unsuccessful"):
            self.load()
        old = (self.attempt / "terminal.json").read_bytes()
        request = self.root / "request.json"
        anchors = self.root / "anchors.json"
        output = self.root / "cpu-observations"
        projection = self.root / "same-projection"
        json_write(request, self.request)
        json_write(anchors, ["w0000"])
        args = Namespace(request=request, projection=projection, output=output, anchors=anchors,
                         gpu_attempt=None, policy=None, policy_sha256=None)

        def observe(existing, folder, anchor_ids, *, vision_provider):
            self.assertEqual((existing, anchor_ids), (projection, ["w0000"]))
            self.assertIsNone(vision_provider)
            folder.mkdir()
            return {"projection_sha256": self.request["projection_sha256"], "counts": {"windows": 2}}

        with patch.object(handoff, "projection_request", return_value=self.request), patch.object(handoff, "observations", observe):
            handoff.assemble(args)
        self.assertEqual(handoff.json_file(output / "vision-provenance.json")["backend"], "cpu")
        self.assertEqual((self.attempt / "terminal.json").read_bytes(), old)


if __name__ == "__main__":
    unittest.main()
