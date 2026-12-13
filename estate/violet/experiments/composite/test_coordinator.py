import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from archive import digest, encode, put, read
import coordinator as c
from selection import nominate


class Campaign(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.arms = ["grammar-8", "grammar-8-fixed", "grammar-8-unary", "mix-grammar-retrieval-4x4"]

    def prepare(self, stage, wins=0):
        ids = [f"{stage}-case-{i}" for i in range(16)]
        put(self.root / "public" / f"{stage}.jsonl", b"".join(encode({"id": i}) for i in ids))
        c.freeze(self.root, stage, "a" * 40, self.arms)
        put(self.root / "scoring" / stage / "methods.json", encode({a: "fixed" for a in self.arms}))
        scores = []
        for index, ident in enumerate(ids):
            scores.append({"id": ident, "group": f"g-{index}", "arms": {
                a: {"first": a.startswith("mix") and index < wins, "covered": index < 4,
                    "elapsed_ms": 1, "valid": True} for a in self.arms}})
        return scores

    def score(self, stage, scores):
        path = self.root / "scores.jsonl"
        path.write_bytes(b"".join(encode(r) for r in scores))
        return c.collect(self.root, stage, path)

    def close(self, stage, n):
        observation = self.score(stage, self.prepare(stage, n))
        c.save_record(self.root, stage, "decision", {
            "observation_sha256": digest(observation.read_bytes()),
            "decision": {"decision": "proceed", "next_test": "replay", "predicted_observations": ["stable"]}})
        return observation

    def test_pending_never_becomes_a_negative(self):
        rows = self.prepare("dev-01")
        with self.assertRaises(c.Pending):
            self.score("dev-01", rows[:-1])
        rows[-1]["arms"][self.arms[0]]["attempted"] = False
        with self.assertRaises(c.Pending):
            self.score("dev-01", rows)
        self.assertFalse(c.record_path(self.root, "dev-01", "observation").exists())

    def test_conflicting_or_impossible_results(self):
        rows = self.prepare("dev-01")
        rows[-1]["arms"][self.arms[0]]["first"] = True
        with self.assertRaises(ValueError):
            self.score("dev-01", rows)
        rows.pop()
        rows.append(rows[0])
        with self.assertRaises(ValueError):
            self.score("dev-01", rows)

    def test_gate_requires_both_blocks_and_strongest_control(self):
        self.close("dev-01", 1)
        with self.assertRaises(FileNotFoundError):
            nominate(self.root)
        self.close("dev-02", 0)
        self.assertEqual(nominate(self.root)["decision"], "not_promoted")

    def test_confirmation_requires_independently_bound_replay(self):
        with self.assertRaises(c.Pending):
            c.confirmation_replay(self.root)
        frozen = put(self.root / "freeze/confirmation.json", encode({"chosen_arm": "mix"}))
        graded = put(self.root / "scoring/bounded/graded.json", encode({"scores_sha256": "a"*64}))
        proof = {"scope": "confirmation replay", "cases": 88, "graded_sha256": digest(graded.read_bytes()),
                 "meta_sha256": digest(frozen.read_bytes()), "challenger": "mix", "producer_results_sha256": "a"*64}
        path = put(self.root / "custody/bounded-independent-outcome.json", encode(proof))
        self.assertEqual(c.confirmation_replay(self.root)["cases"], 88)
        path.write_bytes(encode({**proof, "meta_sha256": "b"*64}))
        with self.assertRaises(ValueError):
            c.confirmation_replay(self.root)

    def test_method_change_invalidates_a_pooled_claim(self):
        self.close("dev-01", 1)
        self.close("dev-02", 1)
        (self.root / "scoring/dev-02/methods.json").write_bytes(encode({self.arms[0]: "changed"}))
        with self.assertRaisesRegex(ValueError, "methods changed"):
            nominate(self.root)

    def test_review_includes_cumulative_paired_comparisons(self):
        self.close("dev-01", 1)
        packet = read(self.close("dev-02", 2))
        combined = packet["both_blocks"]
        self.assertEqual(combined["cases"], 32)
        self.assertEqual(combined["aggregate"][self.arms[-1]]["first"], 3)
        self.assertEqual(combined["paired_vs_grammar_8"][self.arms[-1]]["first"]["rescued"], 3)

    def test_actual_paired_advantage(self):
        self.close("dev-01", 1)
        self.close("dev-02", 1)
        self.assertEqual(nominate(self.root)["chosen_arm"], self.arms[-1])
        with self.assertRaises(ValueError):
            c.freeze(self.root, "dev-01", "b" * 40, self.arms)

    def test_review_crash_replay_has_single_provider_invocation(self):
        packet = self.score("dev-01", self.prepare("dev-01", 1))
        from uuid import NAMESPACE_URL, uuid5
        record = read(packet)
        uid = str(uuid5(NAMESPACE_URL,"urn:violet:composite:record:"+record["record_id"]))
        put(self.root / "fabric-receipts" / (uid+".json"), encode({"query_visible":True, "report_id":uid,
            "record_sha256":digest(packet.read_bytes().rstrip(b"\n")), "canonical_id":"7","source_id":"3"}))
        def provider(cmd, **kwargs):
            answer = {"decision":"proceed", "assumption":"one", "rival_explanation":"two",
                      "next_test":"replay", "predicted_observations":["different"],
                      "summary":"result", "evidence":["cell"], "limitations":["dev"]}
            put(cmd[-1], encode({"model":"gpt-6.2-astra","effort":"xhigh", "status":"completed",
                                 "file_sha256":digest(cmd[-2].read_bytes()), "result":answer}))
            return type("Process", (), {"returncode": 0})()
        with patch.object(c.subprocess, "run", side_effect=provider) as run:
            path = c.review(self.root, "dev-01", packet)
            self.assertEqual(read(path)["decision"]["decision"], "proceed")
            path.unlink()  # crash after provider receipt but before final decision write
            self.assertEqual(path, c.review(self.root, "dev-01", packet))
            c.review(self.root, "dev-01", packet)
            self.assertEqual(run.call_count, 1)

    def test_conflicting_retry_preserves_first_bytes(self):
        p = put(self.root/"claim", encode({"x":1}))
        put(p, encode({"x":1}))
        with self.assertRaises(ValueError):
            put(p, encode({"x":2}))
        self.assertEqual(read(p), {"x":1})


if __name__ == "__main__":
    unittest.main()
