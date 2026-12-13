#!/usr/bin/env python3
"""Verify the full frozen prompt bytes under an empty or substantive intervention."""

import unittest

from evaluate import ANSWER, answer_requests
from media import wire


class PromptControl(unittest.TestCase):
    def test_only_proposed_claims_change_the_matched_prompt(self):
        source = "video_1"
        roster = [{"source_id": source, "question_id": 2, "question": "Which option appeared?",
                   "options": ["one", "two", "three"]}]
        projection = [{"source_id": source, "status": "ready"}]
        report = {"id": "video_1.r1", "alias": "w0000.0", "span": [0, 3000],
                  "modality": "vision", "text": "A red triangle appeared."}
        observations = {source: [{"expected_audio": 1, "decoded_audio": 1, "decoded_vision": True,
                                  "reports": [report]}]}
        states = {source: {"reports": [report], "proposals": [], "proposal_statuses": {}}}
        empty, _, _ = answer_requests(roster, projection, observations, states)
        empty = {row["id"]: row["prompt"].encode() for row in empty}
        expected = {"question": roster[0]["question"], "options": {"A": "one", "B": "two", "C": "three"},
                    "reports": [["w0000.0", [0, 3000], "vision", "A red triangle appeared."]]}
        self.assertEqual(empty[f"{source}.flat"], ANSWER.encode() + wire(expected))
        self.assertEqual(empty[f"{source}.journal"], empty[f"{source}.flat"])

        claim = {"entity": "triangle", "predicate": "color", "value": "red", "scope": "observed"}
        states[source]["proposals"] = [{"claim": claim, "evidence": [report["id"]], "status": "proposed"}]
        delivered, _, _ = answer_requests(roster, projection, observations, states)
        delivered = {row["id"]: row["prompt"].encode() for row in delivered}
        inserted = expected | {"provisional_proposals": [["proposed", claim, ["w0000.0"]]]}
        self.assertEqual(delivered[f"{source}.flat"], empty[f"{source}.flat"])
        self.assertEqual(delivered[f"{source}.journal"], ANSWER.encode() + wire(inserted))


if __name__ == "__main__":
    unittest.main()
