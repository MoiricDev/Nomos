"""Exercise split-pass orchestration and terminal replay without loading a model."""

from copy import deepcopy
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

SPEC = spec_from_file_location("split_answer", Path(__file__).with_name("nextgqa-split-answer.py"))
split = module_from_spec(SPEC)
SPEC.loader.exec_module(split)


def report(alias, start, end, modality="vision"):
    return {"alias": alias, "source_id": split.ACCEPTED_SOURCE, "start_ms": start, "end_ms": end,
            "modality": modality, "text": "Reported observation"}


def packet():
    speech = report("S1", 5000, 6000, "speech")
    return {"schema": split.REPORT_SCHEMA, "source_id": split.ACCEPTED_SOURCE,
            "source_media_sha256": "a" * 64, "source_clock_ms": 6000,
            "arms": {"coarse": [report("V1", 0, 4000), speech],
                     "multiscale": [report("V2", 1000, 3000), deepcopy(speech)]}}


class SplitAnswerTests(unittest.TestCase):
    def test_answer_and_citation_decode_different_grammars(self):
        request = {"id": "case", "prompt": "prompt", **split.BUDGET}
        choices = ["flip upright", "B", "other", "other", "A"]

        def answer(text):
            return split.decode_answer(request, {"status": "delivered", "text": text}, choices)

        self.assertEqual(answer(" flip upright\n"), ("answered", "A"))
        self.assertEqual(answer("B"), ("answered", "B"))
        self.assertEqual(answer("A"), ("invalid_answer", None))
        self.assertEqual(answer("other"), ("invalid_answer", None))
        self.assertEqual(answer("Flip upright"), ("invalid_answer", None))
        self.assertEqual(answer("A because"), ("invalid_answer", None))
        self.assertEqual(answer("NONE"), ("abstained", None))
        self.assertEqual(
            split.decode_answer(request, {"status": "delivered", "text": "NONE"},
                                ["NONE", "B", "C", "D", "E"]), ("invalid_answer", None))
        for value, status in ((" V1\n", "cited"), ("V1,S1", "invalid_citation"),
                              ("v1", "invalid_citation"), ("V1.", "invalid_citation"),
                              ("V2", "invalid_citation"), ("NONE", "abstained")):
            with self.subTest(value=value):
                got, _ = split.decode_citation(request, {"status": "delivered", "text": value},
                                               packet()["arms"]["coarse"])
                self.assertEqual(got, status)

    def test_packet_rejects_different_speech_and_invalid_time(self):
        commitment = {"source_media_sha256": "a" * 64, "official_source_clock_ms": 6000}
        specimen = packet()
        self.assertEqual(split.report_arms(split.wire(specimen), commitment), specimen["arms"])
        for arm, index, change in (
            ("multiscale", 1, {"text": "different speech"}),
            ("multiscale", 0, {"alias": "S1"}),
            ("multiscale", 0, {"alias": "NONE"}),
            ("multiscale", 0, {"alias": "R" * 33}),
            ("coarse", 0, {"start_ms": False}),
            ("coarse", 0, {"end_ms": 6001}),
            ("coarse", 0, {"source_id": "nextgqa-other"}),
        ):
            with self.subTest(change=change):
                specimen = packet()
                specimen["arms"][arm][index].update(change)
                with self.assertRaises(ValueError):
                    split.report_arms(split.wire(specimen), commitment)

    def test_exact_interval_boundaries(self):
        self.assertEqual(split.temporal_hits(report("R", 1000, 3000), [[3000, 3500]]),
                         (False, False, False))
        self.assertEqual(split.temporal_hits(report("R", 1000, 3000), [[2000, 3000]]),
                         (True, True, True))
        self.assertEqual(split.temporal_hits(report("R", 1000, 3000), [[2000, 4000]]),
                         (True, True, False))
        self.assertEqual(split.temporal_hits(report("R", 1000, 3000), [[2999, 4000]]),
                         (True, False, False))

    def test_seals_and_replays_both_passes_with_separate_denominators(self):
        def stub_inference(mode, requests, output):
            output.mkdir()
            phase = output.name
            called[phase] = requests
            valid = {"coarse": "B", "multiscale": "flip upright", "question_only": "NONE"}
            predictions = []
            for request in requests:
                ident = request["id"]
                case_id, arm = ident.split(".")
                text = valid[arm] if phase == "answer" else (
                    "V2" if arm == "multiscale" or case_id == "b" * 64 else "V1")
                context_limit = case_id == "b" * 64 and arm == "multiscale" and phase == "answer"
                prediction = {"id": ident, "prompt_sha256": sha256(request["prompt"].encode()).hexdigest(),
                              "prompt_tokens": 1501 if context_limit else 120,
                              "output_tokens": 0 if context_limit else 2, "peak_rss_kib": 182,
                              "status": "context_limit" if context_limit else "delivered"}
                if not context_limit:
                    prediction["text"] = text
                predictions.append(prediction)
            raw = b"".join(map(split.wire, predictions))
            split.seal(output / "predictions.jsonl", raw)
            split.seal(output / "batch-0000.stdout", raw)
            split.seal(output / "batch-0000.stderr", b"")
            split.seal(output / "receipt.json", split.wire({
                "mode": mode, "requested": len(requests), "admitted": len(predictions),
                "predictions_sha256": sha256(raw).hexdigest(),
                "batches": [{"offset": 0, "requested": len(requests),
                             "input_sha256": sha256(split.wire(requests)).hexdigest(),
                             "stdout_sha256": sha256(raw).hexdigest(),
                             "stderr_sha256": sha256(b"").hexdigest(), "exit": 0, "invalid": None}],
            }))
            return predictions

        called = {}
        cases = [{"id": letter * 64, "question": "What did they do?",
                  "choices": ["flip upright", "hold still", "drop card", "sit down", "relax"]}
                 for letter in "ab"]
        keys = [{"id": case["id"], "correct_choice": 0, "intervals_ms": [[1000, 3000]]}
                for case in cases]
        with TemporaryDirectory() as directory:
            root = Path(directory)

            def write(name, value):
                path = root / name
                path.write_bytes(split.wire(value))
                return path

            questions = write("questions.json", cases)
            reports = write("packet.json", packet())
            key = write("key.json", keys)
            commitment = write("commitment.json", {
                "scope": "development only", "eligible_rows": 2,
                "candidate_questions_sha256": split.digest(questions),
                "scorer_key_sha256": split.digest(key),
                "source_media_sha256": "a" * 64, "official_source_clock_ms": 6000,
            })
            candidate = root / "candidate"
            with patch.object(split, "FIXTURE_SHA256", split.digest(commitment)), \
                    patch.object(split, "inference", side_effect=stub_inference):
                frozen = split.run(reports, split.digest(reports), questions, commitment, candidate)
                terminal = frozen["terminal_sha256"]
                result = split.score(candidate, terminal, commitment, key, root / "score.json")
                rows = {row["id"]: row for row in split.read_json(candidate / "responses.json")}

                self.assertEqual(len(called["answer"]), 6)
                self.assertEqual(len(called["citation"]), 3)
                self.assertTrue(all(row["max_input_tokens"] == 1500 and row["max_new_tokens"] == 16
                                    for requests in called.values() for row in requests))
                self.assertTrue(all(row["prompt"].endswith("[]") for row in called["answer"]
                                    if row["id"].endswith(".question_only")))
                self.assertTrue(all(not row["id"].endswith(".question_only") for row in called["citation"]))
                self.assertEqual(rows["b" * 64 + ".multiscale"]["answer_status"], "context_limit")
                failed = rows["b" * 64 + ".coarse"]
                self.assertEqual((failed["answer"], failed["citation_status"]), ("B", "invalid_citation"))
                self.assertEqual([result["arms"][arm]["enrolled"] for arm in split.ARMS], [2, 2, 2])
                self.assertEqual(result["arms"]["coarse"]["iop_at_0_5"], 1)
                self.assertEqual(result["arms"]["coarse"]["joint_answer_iop_at_0_5"], 0)
                self.assertEqual(result["arms"]["multiscale"]["joint_answer_iou_at_0_5"], 1)

                key.write_bytes(b"[]")
                with self.assertRaisesRegex(ValueError, "input hash differs"):
                    split.score(candidate, terminal, commitment, key, root / "bad-key-score.json")
                response = candidate / "responses.json"
                response.chmod(0o600)
                response.write_bytes(b"[]")
                with self.assertRaisesRegex(ValueError, "input changed"):
                    split.score(candidate, terminal, commitment, key, root / "bad-response-score.json")


if __name__ == "__main__":
    unittest.main()
