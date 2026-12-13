"""Check exact citation scoring against independently constructed records."""

from contextlib import closing
import sqlite3
import unittest

from score import abstention_counts, evidence_valid


class ExactWitnessTest(unittest.TestCase):
    def test_transitive_path_accepts_alternatives_and_rejects_invalid_citations(self):
        with closing(sqlite3.connect(":memory:")) as database:
            database.executescript("""
                CREATE TABLE edges(id, source, predicate, target);
                INSERT INTO edges VALUES
                    ('first', 'A', 'requires', 'B'),
                    ('second', 'B', 'requires', 'D'),
                    ('alternate_first', 'A', 'requires', 'C'),
                    ('alternate_second', 'C', 'requires', 'D'),
                    ('wrong_direction', 'D', 'requires', 'A'),
                    ('unrelated', 'E', 'requires', 'F');
            """)
            question = {"id": "path", "query": {
                "type": "prerequisite", "subject": "A", "target": "D", "scope": "transitive",
            }}
            for evidence, expected in (
                (["first", "second"], True),
                (["alternate_first", "alternate_second"], True),
                (["first", "alternate_second"], False),
                (["first"], False),
                (["first", "second", "unrelated"], False),
                (["first", "second", "wrong_direction"], False),
                (["first", "second", "alternate_first", "alternate_second"], False),
            ):
                with self.subTest(evidence=evidence):
                    self.assertEqual(
                        evidence_valid(
                            database, question, {"answer": True, "evidence_ids": evidence}, {}, strict=True,
                        ),
                        expected,
                    )

    def test_source_attribution_requires_exact_approved_witness_and_correct_ids(self):
        with closing(sqlite3.connect(":memory:")) as database:
            database.executescript("""
                CREATE TABLE citations(record_id, source_id);
                INSERT INTO citations VALUES ('claim', 'source');
            """)
            question = {"id": "attribution", "query": {"type": "source_attribution", "subject": "claim"}}
            key = {"allowed_evidence_sets": [["claim"], ["claim", "source"]]}
            for citations, answer, expected in (
                (["claim"], ["source"], True),
                (["claim", "source"], ["source"], True),
                (["claim", "wrong"], ["source"], False),
                (["claim", "source", "wrong"], ["source"], False),
                (["source"], ["source"], False),
                (["claim"], ["wrong"], False),
            ):
                with self.subTest(citations=citations, answer=answer):
                    response = {"evidence_ids": citations, "answer": answer}
                    self.assertEqual(evidence_valid(database, question, response, key, strict=True), expected)


    def test_claim_verdict_requires_the_approved_subject_without_padding(self):
        with closing(sqlite3.connect(":memory:")) as database:
            database.executescript("""
                CREATE TABLE claims(id, verdict);
                INSERT INTO claims VALUES ('claim', 'contradicted');
            """)
            question = {"id": "verdict", "query": {"type": "claim", "subject": "claim"}}
            key = {"allowed_evidence_sets": [["claim"]]}
            results = [
                (["claim"], "contradicted", True),
                (["wrong"], "contradicted", False),
                (["claim", "wrong"], "contradicted", False),
                (["claim"], "supported", False),
            ]
            for citations, answer, expected in results:
                with self.subTest(citations=citations, answer=answer):
                    response = {"evidence_ids": citations, "answer": answer}
                    self.assertEqual(evidence_valid(database, question, response, key, strict=True), expected)

    def test_context_without_a_pass_receipt_is_not_an_exact_witness(self):
        question = {"id": "qualification", "query": {"type": "qualification", "subject": "study"}}
        key = {"allowed_evidence_sets": []}
        response = {"evidence_ids": ["study"], "answer": None, "reason": "missing_run_evidence"}
        with closing(sqlite3.connect(":memory:")) as database:
            self.assertFalse(evidence_valid(database, question, response, key, strict=True))


class AbstentionReportingTest(unittest.TestCase):
    def test_conclusion_correctness_and_evidence_support_are_independent(self):
        for abstained, correct, supported, expected in (
            (True, True, False, (1, 0, 0, 1)),
            (True, False, False, (0, 1, 0, 1)),
            (True, True, True, (1, 0, 1, 0)),
            (False, False, False, (0, 0, 0, 0)),
        ):
            with self.subTest(abstained=abstained, correct=correct, supported=supported):
                row = {"abstained": abstained, "answer_correct": correct, "evidence_supported": supported}
                self.assertEqual(abstention_counts([row]), dict(zip(
                    ("correct_abstention_conclusions", "incorrect_abstention_conclusions",
                     "evidence_backed_abstentions", "unsupported_abstentions"),
                    expected,
                )))


if __name__ == "__main__":
    unittest.main()
