"""Checks that attractive but insufficient evidence cannot support a conclusion."""
import unittest

from challenge import decide, witness

SCOPE = {"project": "demo", "host": "host", "gate": "gate", "revision": "r1"}
INVENTORY = dict(id="I", type="inventory", scope=SCOPE, coverage="complete", receipts=["R"])
RECEIPT = dict(id="R", type="receipt", scope=SCOPE, finalized=True, verdict="failed")
DECOY = RECEIPT | {"id": "D", "scope": SCOPE | {"revision": "r2"}, "verdict": "passed"}
EMPTY = INVENTORY | {"receipts": []}


class QualificationTest(unittest.TestCase):
    def test_three_conclusions(self):
        self.assertEqual(decide([INVENTORY, RECEIPT, DECOY], SCOPE), ("failed", ["I", "R"]))
        self.assertEqual(decide([INVENTORY, RECEIPT | {"verdict": "passed"}], SCOPE),
                         ("passed", ["I", "R"]))
        self.assertEqual(decide([EMPTY, DECOY], SCOPE), ("unknown", ["I"]))

    def test_incomplete_or_contradictory_evidence_is_unsupported(self):
        for records in ([INVENTORY, DECOY], [RECEIPT], [EMPTY, RECEIPT],
                        [EMPTY | {"coverage": "partial"}], [INVENTORY, RECEIPT, RECEIPT],
                        [INVENTORY, RECEIPT | {"finalized": False}]):
            with self.subTest(records=records):
                self.assertEqual(decide(records, SCOPE), ("unknown", []))

    def test_strict_evidence_rejects_scope_padding_and_missing_catalogue_rows(self):
        corpus = {"I": INVENTORY, "R": RECEIPT, "D": DECOY}
        expected = ["I", "R"]
        self.assertTrue(witness(["R", "I"], "failed", SCOPE, corpus, corpus, expected))
        self.assertFalse(witness(["I", "R", "D"], "failed", SCOPE, corpus, corpus, expected))
        self.assertFalse(witness(["I", "D"], "passed", SCOPE, corpus, corpus, ["I", "D"]))
        self.assertFalse(witness(["I", "I"], "failed", SCOPE, corpus, corpus, expected))
        self.assertFalse(witness(["I", "R"], "failed", SCOPE, {"I"}, corpus, expected))
        self.assertFalse(witness(["I"], "unknown", SCOPE, {"I"}, {"I": EMPTY, "R": RECEIPT}, ["I"]))


if __name__ == "__main__":
    unittest.main()
