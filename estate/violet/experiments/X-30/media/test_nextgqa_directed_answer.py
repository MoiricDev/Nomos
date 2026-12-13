"""Check the directed qualification pipeline with sealed, stubbed predictions."""

from copy import deepcopy
from importlib import import_module
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

runner = import_module("nextgqa-directed-answer")


def write(path, value):
    path.write_bytes(runner.wire(value))
    return path


class DirectedAnswerTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.cohort = write(self.root / "cohort.json", {
            "schema": runner.COHORT_SCHEMA,
            "sources": [{
                "source_id": source_id, "clock_ms": clock, "media_file": f"{source_id}.mp4",
                "media_sha256": marker * 64,
                "questions": [{"id": case * 64, "question": f"What happened in {case}?",
                               "choices": ["open door", "close door", "wave", "turn", "sit"]} for case in cases],
            } for source_id, clock, marker, cases in [("12", 4001, "1", "abc"), ("3", 4800, "2", "def")]],
        })
        self.cohort_sha = runner.digest(self.cohort)
        self.sources = runner.cohort_sources(self.cohort.read_bytes())
        self.projection, self.rows = self.make_projection()
        self.projection_sha = runner.digest(self.projection)
        self.vision = self.root / "gpu"
        self.vision.mkdir()
        self.receipt = self.make_vision()
        self.receipt_path = write(self.vision / "receipt.json", self.receipt)
        self.calls = {}

    def make_projection(self):
        directory = self.root / "projection"
        directory.mkdir()
        rows = []
        groups = [
            ("12", "abc", [(0, 1000), (1000, 2000), (2000, 3000), (3000, 4001)]),
            ("3", "def", [(0, 1200), (1200, 2400), (2400, 3600), (3600, 4800)]),
        ]
        for mode in ("generic", "targeted", "direct"):
            for source_no, (source, cases, intervals) in enumerate(groups):
                for case in [None] if mode == "generic" else cases:
                    for window, (start, end) in enumerate(intervals):
                        contact = f"c{source_no * 4 + window:04d}.png"
                        raw = f"synthetic fixture {contact}".encode()
                        if mode == "generic":
                            (directory / contact).write_bytes(raw)
                        rows.append({
                            "id": f"w{len(rows):04d}", "mode": mode, "source_id": source,
                            "case_id": None if case is None else case * 64, "window_id": f"c{window}",
                            "start_ms": start, "end_ms": end, "sample_ms": [start + i for i in range(4)],
                            "sha256": runner.hash_bytes(raw), "bytes": len(raw), "file": contact,
                            "prompt": runner.VISION_PROMPT if mode == "generic" else f"{mode} case {case}",
                        })
        return write(directory / "manifest.json", {
            "schema": runner.PROJECTION_SCHEMA, "cohort_sha256": self.cohort_sha, "rows": rows,
        }), rows

    def make_vision(self):
        def reply(row):
            case = row["case_id"] or "_"
            window = int(row["window_id"][1:])
            if row["mode"] == "direct":
                examples = {"a": ["A", "B", "A", "B"], "b": ["NONE", "B because", "B", "close door"],
                            "d": ["C", "A", "A", "D"]}
                return examples.get(case[0], ["NONE"] * 4)[window]
            if row["mode"] == "targeted" and (case[0] == "c" or (case[0] == "e" and window == 1)):
                return "\nNONE "
            return f"Observation {row['source_id']}/{case[0]}/{window}"

        predictions = [{
            "id": row["id"], "input_sha256": row["sha256"],
            "prompt_sha256": runner.hash_bytes(row["prompt"].encode()), "text": reply(row),
            "generated_token_ids": [1, 2], "device": "cuda", "method": "split_vision", "batch_size": 2,
        } for row in self.rows]
        batches = []
        for offset in range(0, len(self.rows), 4):
            group = predictions[offset:offset + 4]
            stdout = b"".join((json.dumps(row) + "\n").encode() for row in group)
            (self.vision / f"batch-{offset:04d}.stdout").write_bytes(stdout)
            (self.vision / f"batch-{offset:04d}.stderr").write_bytes(b"")
            batches.append({"offset": offset, "rows": len(group), "seconds": 1,
                            "stdout_sha256": runner.hash_bytes(stdout), "stderr_sha256": runner.hash_bytes(b"")})
        raw = b"".join(map(runner.wire, predictions))
        (self.vision / "predictions.jsonl").write_bytes(raw)
        profile_raw = (runner.GPU / "pilot.json").read_bytes()
        profile = json.loads(profile_raw)["cuda"]
        return {
            "schema": runner.GPU_SCHEMA, "experiment": "x30-nextgqa-directed-v1",
            "projection_sha256": self.projection_sha, "cohort_sha256": self.cohort_sha,
            "registration_sha256": "0" * 64, "ordered_ids": [row["id"] for row in self.rows],
            "request_sha256": runner.hash_bytes(runner.wire(runner.gpu_requests(self.rows))),
            "requested": len(predictions), "admitted": len(predictions), "batches": batches,
            "checkpoint": profile["checkpoint"], "runtime_sha256": runner.hash_bytes(runner.wire(profile)),
            "pilot_profile_sha256": runner.hash_bytes(profile_raw),
            "candidate_sha256": runner.digest(runner.GPU / "vision.py"),
            "film_program_sha256": runner.digest(runner.GPU / "film.py"),
            "film_config_sha256": runner.digest(runner.GPU / "film.json"), "method": "split_vision",
            "batch_size": 2, "evaluation_passes_per_group": ["cold", "warm"],
            "predictions_sha256": runner.hash_bytes(raw),
        }

    def text_inference(self, mode, requests, output):
        self.assertEqual(mode, "text")
        output.mkdir()
        phase = output.name
        self.calls[phase] = requests
        predictions, batches = [], []
        batch_size = runner.split.BATCH_LIMITS["text"][0]
        for offset in range(0, len(requests), batch_size):
            group = requests[offset:offset + batch_size]
            records = []
            for row in group:
                case, arm = row["id"].split(".")
                self.assertEqual((row["max_input_tokens"], row["max_new_tokens"]), (1500, 16))
                if phase == "answer":
                    text = {"generic": "A", "targeted": "B", "question_only": "NONE"}[arm]
                else:
                    text = {"generic": "V1", "targeted": "V2"}[arm]
                rejected = phase == "answer" and arm == "question_only" and case.startswith("f")
                record = {"id": row["id"], "prompt_sha256": runner.hash_bytes(row["prompt"].encode()),
                          "status": "context_limit" if rejected else "delivered",
                          "prompt_tokens": 1501 if rejected else 130, "output_tokens": 0 if rejected else 2,
                          "peak_rss_kib": 100}
                if not rejected:
                    record["text"] = text
                records.append(record)
            raw = b"".join(map(runner.wire, records))
            (output / f"batch-{offset:04d}.stdout").write_bytes(raw)
            (output / f"batch-{offset:04d}.stderr").write_bytes(b"")
            batches.append({"offset": offset, "requested": len(group), "exit": 0, "invalid": None,
                            "input_sha256": runner.hash_bytes(runner.wire(group)),
                            "stdout_sha256": runner.hash_bytes(raw), "stderr_sha256": runner.hash_bytes(b"")})
            predictions.extend(records)
        raw = b"".join(map(runner.wire, predictions))
        (output / "predictions.jsonl").write_bytes(raw)
        pins = json.loads(runner.TEXT_PINS.read_bytes())
        write(output / "receipt.json", {
            "mode": mode, "requested": len(requests), "admitted": len(predictions),
            "candidate_sha256": runner.digest(runner.HERE / "native.py"),
            "artifacts": {"revision": pins["revision"], **pins["files"]}, "batches": batches,
            "predictions_sha256": runner.hash_bytes(raw),
        })
        return predictions

    def run_candidate(self):
        self.candidate = self.root / "frozen"
        with patch.object(runner.split, "inference", side_effect=self.text_inference):
            return runner.run(self.cohort, self.cohort_sha, self.projection, self.projection_sha,
                              self.vision, runner.digest(self.receipt_path), self.candidate)

    def test_freezes_and_scores_every_arm(self):
        terminal = self.run_candidate()
        self.assertEqual(set(terminal["text_pass_sha256"]), {"answer", "citation"})
        self.assertEqual(len(self.calls["answer"]), 18)
        self.assertEqual(len(self.calls["citation"]), 11)
        question_only = [row for row in self.calls["answer"] if row["id"].endswith(".question_only")]
        self.assertTrue(all(row["prompt"].endswith("[]") for row in question_only))
        self.assertTrue(all(not row["id"].endswith(".direct")
                            for rows in self.calls.values() for row in rows))
        rows = {row["id"]: row for row in json.loads((self.candidate / "responses.json").read_bytes())}
        tie = rows["a" * 64 + ".direct"]
        self.assertEqual((tie["aggregation"], tie["answer"], tie["admitted_answers"]), ("tie", None, 4))
        chosen = rows["b" * 64 + ".direct"]
        self.assertEqual((chosen["citation"], chosen["answer"], chosen["support_count"]), ("V3", "B", 2))
        self.assertEqual([row["supports_selected"] for row in chosen["windows"]], [False, False, True, True])
        self.assertEqual(rows["c" * 64 + ".direct"]["aggregation"], "no_answer")
        self.assertEqual(rows["e" * 64 + ".targeted"]["citation_status"], "invalid_citation")
        self.assertEqual(rows["c" * 64 + ".targeted"]["citation_status"], "not_requested")

        intervals = [(1000, 1500), (2000, 4000), (1000, 2000), (1200, 3700), (1200, 2400), (0, 1200)]
        key = write(self.root / "key.json", [{
            "id": case * 64, "source_id": "12" if case in "abc" else "3",
            "correct_choice": 1, "intervals_ms": [boundary],
        } for case, boundary in zip("abcdef", intervals, strict=True)])
        with patch.object(runner.split, "inference", side_effect=AssertionError("scorer inference")):
            score = runner.score(self.candidate, terminal["terminal_sha256"], key, runner.digest(key),
                                 self.root / "score.json")
        arms = score["arms"]
        self.assertEqual([arms[arm]["enrolled"] for arm in runner.ARMS], [6] * 4)
        self.assertEqual(arms["targeted"]["correct"], 6)
        self.assertEqual(arms["targeted"]["cited"], 4)
        self.assertEqual(arms["targeted"]["joint_answer_iop_at_0_5"], 2)
        self.assertEqual(arms["targeted"]["joint_answer_iou_at_0_5"], 1)
        self.assertEqual(arms["direct"]["joint_answer_iou_at_0_5"], 1)
        self.assertEqual(arms["question_only"]["abstained"], 5)
        self.assertEqual(arms["question_only"]["answers"]["context_limit"], 1)
        paths = score["architecture_comparison"]["arms"]
        self.assertEqual([paths[arm]["vision_requests"] for arm in runner.ARMS], [8, 24, 24, 0])
        self.assertEqual(paths["direct"]["text_answer_requests"], 0)
        self.assertEqual(paths["targeted"]["usable_reports_per_case"], [4, 4, 0, 4, 3, 4])

        with self.assertRaisesRegex(ValueError, "input hash differs: key.json"):
            runner.score(self.candidate, terminal["terminal_sha256"], key, "0" * 64, self.root / "bad.json")
        invalid_key = json.loads(key.read_bytes())
        invalid_key[0]["source_id"] = "3"
        write(key, invalid_key)
        with self.assertRaisesRegex(ValueError, "source clock"):
            runner.score(self.candidate, terminal["terminal_sha256"], key, runner.digest(key), self.root / "bad.json")
        responses = self.candidate / "responses.json"
        responses.chmod(0o600)
        responses.write_bytes(b"[]")
        with self.assertRaisesRegex(ValueError, "input hash differs: responses.json"):
            runner.score(self.candidate, terminal["terminal_sha256"], self.root / "absent-key.json", "0" * 64,
                         self.root / "bad.json")

    def test_projection_rejects_unmatched_windows_and_contacts(self):
        for row, changes, message in [(8, {"sha256": "0" * 64}, "visual evidence differs"),
                                      (3, {"end_ms": 4000}, "unexpected matched contact"),
                                      (8, {"sample_ms": [0, 1, 2, 1000]}, "invalid contact samples")]:
            with self.subTest(row=row, changes=changes):
                projection = json.loads(self.projection.read_bytes())
                projection["rows"][row].update(changes)
                with self.assertRaisesRegex(ValueError, message):
                    runner.projection_rows(runner.wire(projection), self.cohort_sha, self.sources)
        contact = self.projection.parent / "c0000.png"
        contact.write_bytes(b"wrong")
        with self.assertRaisesRegex(ValueError, "contact size differs"):
            self.run_candidate()
        self.assertFalse(self.candidate.exists())

    def test_receipt_and_streams_are_bound_before_text_inference(self):
        for changes in ({"admitted": 55}, {"cohort_sha256": "a" * 64}, {"request_sha256": "b" * 64}):
            with self.subTest(changes=changes):
                altered = deepcopy(self.receipt)
                altered.update(changes)
                write(self.receipt_path, altered)
                with self.assertRaisesRegex(ValueError, "GPU vision receipt differs"):
                    self.run_candidate()
                self.assertFalse(self.candidate.exists())
        write(self.receipt_path, self.receipt)
        (self.vision / "batch-0004.stdout").write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "input hash differs: batch-0004.stdout"):
            self.run_candidate()
        self.assertEqual(self.calls, {})


if __name__ == "__main__":
    unittest.main()
