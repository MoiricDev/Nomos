#!/usr/bin/env python3
"""Check provenance and cutoff invariants without loading a model."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from grade import grade
from media import digest, source_manifest, wire
from reason import ARMS, Context, extract_proposals, freeze_roster


class ContractTests(unittest.TestCase):
    def test_candidate_cannot_select_observation_or_promote(self):
        items, status = extract_proposals('[["x", "color", "blue", "observed"]]', 3)
        self.assertEqual(status, "admitted_proposals")
        self.assertEqual(items[0]["evidence"], [3])
        self.assertEqual(extract_proposals('[["x","color","blue","verified"]]', 3)[1], "invalid")
        self.assertEqual(extract_proposals('[["x","color","blue","observed",0]]', 3)[1], "invalid")

    def test_cutoff_and_match(self):
        first = {"end_ms": 30000, "reports": [
            {"id": "o1", "alias": "w0000.0", "span": [0, 10000], "modality": "speech", "text": "past"},
            {"id": "o2", "alias": "w0000.1", "span": [0, 30000], "modality": "vision", "text": "past image"}],
            "proposals": [{"status": "proposed", "claim": {}, "evidence": ["o2"]}]}
        second = {"end_ms": 35000, "reports": [
            {"id": "o3", "alias": "w0001.0", "span": [30000, 35000], "modality": "vision", "text": "future"}],
            "proposals": []}
        past = Context.prefix({"w0001": second, "w0000": first}, 30000)
        self.assertEqual(len(past.flat()), 2)
        self.assertEqual(past.claims({"w0000.0"}), [])
        self.assertEqual(past.claims({"w0000.1"})[0][2], ["w0000.1"])
        self.assertEqual(len(past.flat(speech_only=True)), 1)

    def test_roster_rejects_future_or_incomplete_original(self):
        roster = {"episode": "episode", "questions": [
            {"id": "q", "kind": "evidence", "pair": None, "at_ms": 30000, "question": "What color?"}]}
        timeline = {"episode": "episode", "synthetic": True, "windows": {"w0": {"end_ms": 30000}}}
        self.assertEqual(freeze_roster(roster, timeline), roster["questions"])
        with self.assertRaises(ValueError):
            freeze_roster(roster, {**timeline, "synthetic": False})
        roster["questions"][0]["at_ms"] = 31000
        with self.assertRaises(ValueError):
            freeze_roster(roster, timeline)

    def test_publisher_intake_is_opt_in_and_excluded_from_scoring(self):
        with TemporaryDirectory() as scratch:
            root = Path(scratch)
            video = root / "video.mp4"
            video.write_bytes(b"fixture bytes")
            manifest = root / "source.json"
            manifest.write_bytes(wire({"id": "ASuup2AEvMw", "media": video.name,
                                       "media_sha256": digest(video),
                                       "source_url": "https://svs.gsfc.nasa.gov/12117/",
                                       "authorization": "Publisher download"}))
            with self.assertRaisesRegex(ValueError, "unknown episode"):
                source_manifest(manifest)
            self.assertEqual(source_manifest(manifest, intake=True)[1], video)
            video.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "input changed"):
                source_manifest(manifest, intake=True)
        with self.assertRaisesRegex(ValueError, "outside the scored roster"):
            freeze_roster({"episode": "ASuup2AEvMw", "questions": []},
                          {"episode": "ASuup2AEvMw", "intake_only": True})

    def test_grade_counts_unavailable_and_detects_incorrect_timestamp(self):
        with TemporaryDirectory() as scratch:
            root = Path(scratch)
            roster = root / "roster.json"
            roster.write_bytes(wire({"episode": "synthetic-x30", "questions": [
                {"id": "q", "kind": "evidence", "pair": None, "at_ms": 30000, "question": "q"}]}))
            held = root / "key.json"
            held.write_bytes(wire({"episode": "synthetic-x30", "roster_sha256": digest(roster),
                                   "entries": {"q": {"accepted": ["green"], "supporting_ms": [[1, 1000]]}}}))
            candidate = root / "candidates.json"
            no_answer = {"status": "unavailable", "answer": None, "citations": []}
            rows = {f"q.{arm}": no_answer for arm in ARMS}
            rows["q.typed"] = {"status": "answered", "answer": "Green",
                               "citations": [{"id": "w0.1", "span": [1000, 6000]}]}
            candidate.write_bytes(wire({"episode": "synthetic-x30", "roster_sha256": digest(roster),
                                        "arms": list(ARMS), "rows": rows}))
            arms = grade(candidate, roster, held)["arms"]
            self.assertEqual(arms["rendered"]["enrolled"], 1)
            self.assertEqual(arms["rendered"]["answerable_output"], 0)
            self.assertEqual(arms["typed"]["answer_correct"], 1)
            self.assertEqual(arms["typed"]["timestamp_overlap"], 0)
            self.assertEqual(arms["typed"]["both"], 0)


if __name__ == "__main__":
    unittest.main()
