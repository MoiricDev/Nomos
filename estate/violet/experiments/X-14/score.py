#!/usr/bin/env python3
"""Score candidate outputs against the sealed key and the frozen database."""

import argparse
from collections import defaultdict
from contextlib import closing
import hashlib
import json
from pathlib import Path

from retrieve import RECORD_LIMIT, SCOPE_NODES, frozen_connection, read_jsonl


def canonical(value):
    if isinstance(value, list):
        return sorted(value)
    return value


def edges_match(connection, query, citation_ids, strict=False):
    """Independently check the citation set using the SQL graph."""
    if not citation_ids:
        return False
    source = query["subject"]
    placeholders = ",".join(["?"] * len(citation_ids))
    if query["type"] == "direct_prerequisites":
        required = connection.execute(
            "SELECT id FROM edges WHERE predicate = 'requires' AND source = ?", (source,)
        )
        return set(citation_ids) == {edge_id for (edge_id,) in required}
    if query["scope"] == "direct":
        if strict and len(citation_ids) != 1:
            return False
        return connection.execute(
            f"SELECT EXISTS(SELECT 1 FROM edges WHERE predicate='requires' AND source=? "
            f"AND target=? AND id IN ({placeholders}))",
            (source, query["target"], *citation_ids),
        ).fetchone()[0] == 1
    return connection.execute(
        f"""
        WITH RECURSIVE path(node, visited, hops) AS (
            SELECT ?, ',' || ? || ',', 0
            UNION ALL
            SELECT e.target, path.visited || e.target || ',', path.hops + 1
            FROM path JOIN edges e ON e.source = path.node
            WHERE e.predicate = 'requires' AND e.id IN ({placeholders})
              AND instr(path.visited, ',' || e.target || ',') = 0
        )
        SELECT EXISTS(SELECT 1 FROM path WHERE node = ? AND hops >= ? AND (? IS NULL OR hops = ?))
        """,
        (
            source, source, *citation_ids, query["target"], query.get("min_hops", 1),
            len(citation_ids) if strict else None, len(citation_ids),
        ),
    ).fetchone()[0] == 1


def evidence_valid(connection, question, response, key, strict=False):
    citation_ids = response["evidence_ids"]
    query = question["query"]
    subject = query["subject"]
    if strict:
        allowed = key.get("allowed_evidence_sets")
        if allowed is not None and set(citation_ids) not in [set(witness) for witness in allowed]:
            return False
        if allowed is None and query["type"] in {"claim", "source_attribution", "qualification"}:
            raise ValueError(f"strict key does not declare admissible evidence for {question['id']}")
    match query["type"]:
        case "prerequisite":
            return (not strict or response["answer"] is True) and edges_match(
                connection, query, citation_ids, strict,
            )
        case "direct_prerequisites":
            if strict:
                targets = connection.execute(
                    "SELECT DISTINCT target FROM edges WHERE predicate = 'requires' AND source = ? ORDER BY target",
                    (subject,),
                )
                if canonical(response["answer"]) != [target for (target,) in targets]:
                    return False
            return edges_match(connection, query, citation_ids, strict)
        case "claim":
            stored = connection.execute("SELECT verdict FROM claims WHERE id = ?", (subject,)).fetchone()
            return subject in citation_ids and stored is not None and response["answer"] == stored[0]
        case "source_attribution":
            sources = connection.execute(
                "SELECT source_id FROM citations WHERE record_id=? ORDER BY source_id", (subject,)
            )
            return subject in citation_ids and response["answer"] == [source for (source,) in sources]
        case "qualification":
            if response["answer"] is not None or response["reason"] != "missing_run_evidence":
                return False
            scope = SCOPE_NODES.get(subject, subject)
            relevant = {scope, *key["evidence_ids"]}
            for finding, in connection.execute(
                """SELECT f.id FROM findings f JOIN finding_subjects fs ON fs.finding_id = f.id
                   WHERE fs.subject_id = ? AND f.basis = 'local negative observation'""",
                (scope,),
            ):
                relevant.add(finding)
            return bool(citation_ids) and set(citation_ids) <= relevant
        case kind:
            raise ValueError(f"unsupported query type: {kind}")


def index(rows):
    indexed = {row["id"]: row for row in rows}
    if len(indexed) != len(rows):
        raise ValueError("duplicate evaluation ID")
    return indexed


def abstention_counts(rows):
    abstentions = [row for row in rows if row["abstained"]]
    return {
        "correct_abstention_conclusions": sum(row["answer_correct"] for row in abstentions),
        "incorrect_abstention_conclusions": sum(not row["answer_correct"] for row in abstentions),
        "evidence_backed_abstentions": sum(row["evidence_supported"] for row in abstentions),
        "unsupported_abstentions": sum(not row["evidence_supported"] for row in abstentions),
    }


def score(connection, questions, key, receipt, question_sha256, corpus_sha256, strict):
    if receipt["questions_sha256"] != question_sha256 or receipt["corpus_sha256"] != corpus_sha256:
        raise ValueError("candidate output used different source inputs")
    if receipt["record_limit"] != RECORD_LIMIT or receipt["model_calls"] or receipt["model_tokens"]:
        raise ValueError("candidate output used a different budget")
    responses = index(receipt["responses"])
    if not responses.keys() == questions.keys() == key.keys():
        raise ValueError("question, key and response IDs must match")
    valid_ids = {row[0] for row in connection.execute("SELECT id FROM records")}
    if receipt["projected_records"] != len(valid_ids):
        raise ValueError("candidate output reports a mismatched corpus size")
    rows = {}
    for identity, question in questions.items():
        expected, response = key[identity], responses[identity]
        selected = set(response["retrieved_ids"])
        cited = set(response["evidence_ids"])
        if not (cited <= selected <= valid_ids) or len(selected) != len(response["retrieved_ids"]):
            raise ValueError(f"invalid retrieval or citations for {identity}")
        if len(selected) > RECORD_LIMIT or len(cited) != len(response["evidence_ids"]):
            raise ValueError(f"invalid evidence budget or duplicate citations for {identity}")
        answer_correct = (
            json.dumps(canonical(response["answer"])) == json.dumps(canonical(expected["answer"]))
            and response["verdict"] == expected["verdict"]
        )
        evidence_supported = evidence_valid(connection, question, response, expected, strict)
        rows[identity] = {
            "answer_correct": answer_correct,
            "evidence_supported": evidence_supported,
            "joint_correct": answer_correct and evidence_supported,
            "abstained": response["answer"] is None,
            "records": len(selected),
        }
    summary = {
        "questions": len(rows),
        "answers_correct": sum(row["answer_correct"] for row in rows.values()),
        "evidence_supported": sum(row["evidence_supported"] for row in rows.values()),
        "joint_correct": sum(row["joint_correct"] for row in rows.values()),
        "unsupported_claims": sum(not row["abstained"] and not row["evidence_supported"] for row in rows.values()),
        "incorrect_nonabstentions": sum(not row["abstained"] and not row["answer_correct"] for row in rows.values()),
        **abstention_counts(rows.values()),
        "records": sum(row["records"] for row in rows.values()),
        "setup_seconds": receipt["setup_seconds"],
        "question_seconds": sum(row["elapsed_seconds"] for row in responses.values()),
        "model_calls": receipt["model_calls"],
        "model_tokens": receipt["model_tokens"],
    }
    return summary, rows


def run(corpus, questions_path, key_path, typed_path, bm25_path, output, strict):
    questions = index(read_jsonl(questions_path))
    key = index(read_jsonl(key_path))
    question_sha256 = hashlib.sha256(questions_path.read_bytes()).hexdigest()
    corpus_sha256 = hashlib.sha256(corpus.read_bytes()).hexdigest()
    summaries, scores = {}, {}
    with closing(frozen_connection(corpus)) as connection:
        for arm, path in (("typed", typed_path), ("bm25", bm25_path)):
            receipt = json.loads(path.read_text())
            if receipt["arm"] != arm:
                raise ValueError(f"wrong candidate arm in {path}")
            summaries[arm], scores[arm] = score(
                connection, questions, key, receipt, question_sha256, corpus_sha256, strict
            )
    family = defaultdict(lambda: dict(cases=0, both=0, typed_only=0, bm25_only=0, neither=0))
    for identity, question in questions.items():
        left, right = (scores[arm][identity]["joint_correct"] for arm in ("typed", "bm25"))
        profile = family[question["family"]]
        profile["cases"] += 1
        counts = {(True, True): "both", (True, False): "typed_only", (False, True): "bm25_only", (False, False): "neither"}
        profile[counts[left, right]] += 1
    result = {
        "report_schema": 2,
        "corpus_sha256": corpus_sha256,
        "questions_sha256": question_sha256,
        "key_sha256": hashlib.sha256(key_path.read_bytes()).hexdigest(),
        "evidence_policy": "exact_witness" if strict else "v1_diagnostic",
        "scores": summaries,
        "paired_by_family": dict(sorted(family.items())),
        "by_item": scores,
    }
    with output.open("x") as stream:
        json.dump(result, stream, indent=2)
        stream.write("\n")
    for arm, summary in summaries.items():
        print(arm, json.dumps(summary, sort_keys=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("corpus", "questions", "key", "typed", "bm25", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    run(args.corpus, args.questions, args.key, args.typed, args.bm25, args.output, args.strict)
