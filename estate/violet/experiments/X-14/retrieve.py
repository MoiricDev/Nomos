#!/usr/bin/env python3
"""Run either deterministic retrieval arm on public questions and the frozen corpus."""

import argparse
from collections import defaultdict, deque
from contextlib import closing
import hashlib
import json
from pathlib import Path
import re
import sqlite3
from time import perf_counter


CORPUS_SHA256 = "46504c60d56d4dcb2585d771f4c329fac8752d9a1f3cd516035c976c8101589c"
RECORD_LIMIT = 8
SCOPE_NODES = {"GPU-hard-cap": "HW-ENFORCE"}
STOP_WORDS = frozenset("a an are as at be by did do does for from give has is it of on or that the to was what which with".split())
TOKEN = re.compile(r"[a-z0-9]+(?:[-_][a-z0-9]+)*", re.IGNORECASE)


def read_jsonl(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def frozen_connection(path):
    if hashlib.sha256(path.read_bytes()).hexdigest() != CORPUS_SHA256:
        raise ValueError(f"corpus differs from frozen pilot input: {path}")
    connection = sqlite3.connect(f"{path.resolve().as_uri()}?mode=ro&immutable=1", uri=True)
    connection.row_factory = sqlite3.Row
    return connection


def project(connection):
    """Retain structured fields once, before either retrieval representation is built."""
    records = {}
    for table in ("nodes", "edges", "findings"):
        for row in connection.execute(f"SELECT * FROM {table} ORDER BY id"):
            record = dict(row)
            record["table"] = table
            record["citations"] = []
            if record["id"] in records:
                raise ValueError(f"duplicate projected ID: {record['id']}")
            records[record["id"]] = record
    for table in ("claims", "sources"):
        for row in connection.execute(f"SELECT * FROM {table} ORDER BY id"):
            records[row["id"]][table] = dict(row)
    for record_id, source_id in connection.execute("SELECT * FROM citations ORDER BY 1, 2"):
        records[record_id]["citations"].append(source_id)
    for finding_id, subject_id in connection.execute("SELECT * FROM finding_subjects ORDER BY 1, 2"):
        records[finding_id].setdefault("subjects", []).append(subject_id)
    expected = {row[0] for row in connection.execute("SELECT id FROM records")}
    if records.keys() != expected:
        raise ValueError("projection does not cover the frozen record registry")
    return records


def prerequisite_edges(records):
    outgoing = defaultdict(list)
    for record in records:
        if record.get("predicate") == "requires":
            outgoing[record["source"]].append(record)
    for links in outgoing.values():
        links.sort(key=lambda row: row["id"])
    return outgoing


def path_witness(outgoing, query):
    """Return a shortest simple path that meets the declared hop constraint."""
    subject, target = query["subject"], query["target"]
    if query["scope"] == "direct":
        return [record for record in outgoing[subject] if record["target"] == target][:1]
    minimum = query.get("min_hops", 1)
    pending = deque([(subject, frozenset({subject}), [])])
    while pending:
        node, visited, path = pending.popleft()
        for edge in outgoing[node]:
            following = edge["target"]
            if following in visited:
                continue
            extended = path + [edge]
            if following == target and len(extended) >= minimum:
                return extended
            if following != target and len(extended) < RECORD_LIMIT:
                pending.append((following, visited | {following}, extended))
    return []


def qualification_records(records, subject):
    scope = SCOPE_NODES.get(subject, subject)
    for record in records:
        if record["id"] == scope or (
            scope in record.get("subjects", [])
            and record.get("basis") == "local negative observation"
        ):
            yield record


class Typed:
    def __init__(self, records):
        self.records = records
        self.outgoing = prerequisite_edges(records.values())

    def retrieve(self, public_question):
        query = public_question["query"]
        subject = query["subject"]
        match query["type"]:
            case "direct_prerequisites":
                candidates = self.outgoing[subject]
            case "prerequisite":
                candidates = path_witness(self.outgoing, query)
            case "claim" | "source_attribution":
                anchor = self.records[subject]
                candidates = [anchor] + [self.records[key] for key in anchor["citations"]]
            case "qualification":
                candidates = list(qualification_records(self.records.values(), subject))
            case kind:
                raise ValueError(f"unsupported public query type: {kind}")
        return candidates[:RECORD_LIMIT]


class BM25:
    def __init__(self, records):
        self.records = records
        self.search = sqlite3.connect(":memory:")
        self.search.execute("CREATE VIRTUAL TABLE facts USING fts5(id UNINDEXED, body)")
        self.search.executemany(
            "INSERT INTO facts VALUES (?, ?)",
            (
                (key, json.dumps(record, sort_keys=True, ensure_ascii=False))
                for key, record in sorted(records.items())
            ),
        )

    def retrieve(self, public_question):
        query = public_question["query"]
        subject = query["subject"]
        entity_ids = [subject, SCOPE_NODES.get(subject, subject)]
        if "target" in query:
            entity_ids.append(query["target"])
        terms = TOKEN.findall(" ".join([public_question["question"], *entity_ids]).lower())
        terms = sorted(set(terms) - STOP_WORDS)
        match = " OR ".join(f'"{term}"' for term in terms)
        rows = self.search.execute(
            "SELECT id FROM facts WHERE facts MATCH ? ORDER BY bm25(facts), id LIMIT ?",
            (match, RECORD_LIMIT),
        )
        return [self.records[key] for (key,) in rows]


def respond(question, records):
    """Use only retrieved records. Missing positive evidence yields abstention."""
    query = question["query"]
    by_id = {record["id"]: record for record in records}
    subject = query["subject"]
    anchor = by_id.get(subject)
    answer, evidence, verdict, reason = None, [], "unknown", "insufficient_evidence"
    match query["type"]:
        case "prerequisite":
            path = path_witness(prerequisite_edges(records), query)
            if path:
                answer, evidence, verdict = True, path, "supported"
        case "direct_prerequisites":
            links = prerequisite_edges(records)[subject]
            if links:
                answer = sorted({record["target"] for record in links})
                evidence, verdict = links, "supported"
        case "claim":
            if anchor and "claims" in anchor:
                answer = anchor["claims"]["verdict"]
                evidence = [anchor]
                verdict = "contradicted" if answer == "contradicted" else "supported"
        case "source_attribution":
            if anchor and anchor["citations"]:
                answer = anchor["citations"]
                evidence, verdict = [anchor], "supported"
        case "qualification":
            evidence = list(qualification_records(records, subject))
            if evidence:
                reason = "missing_run_evidence"
        case kind:
            raise ValueError(f"unsupported public query type: {kind}")
    if verdict != "unknown":
        reason = "retrieved_evidence"
    return {
        "answer": answer,
        "verdict": verdict,
        "evidence_ids": [record["id"] for record in evidence],
        "reason": reason,
    }


def run(corpus, questions_path, output, arm):
    setup_start = perf_counter()
    with closing(frozen_connection(corpus)) as connection:
        records = project(connection)
    retriever = Typed(records) if arm == "typed" else BM25(records)
    setup_seconds = perf_counter() - setup_start
    questions = read_jsonl(questions_path)
    ids = [question["id"] for question in questions]
    if len(ids) != len(set(ids)):
        raise ValueError("duplicate question ID")
    responses = []
    for question in questions:
        start = perf_counter()
        selected = retriever.retrieve(question)
        result = respond(question, selected)
        responses.append({
            "id": question["id"],
            "retrieved_ids": [record["id"] for record in selected],
            "elapsed_seconds": perf_counter() - start,
            **result,
        })
    receipt = {
        "arm": arm,
        "corpus_sha256": CORPUS_SHA256,
        "questions_sha256": hashlib.sha256(questions_path.read_bytes()).hexdigest(),
        "record_limit": RECORD_LIMIT,
        "projected_records": len(records),
        "sqlite_version": sqlite3.sqlite_version,
        "setup_seconds": setup_seconds,
        "model_calls": 0,
        "model_tokens": 0,
        "responses": responses,
    }
    with output.open("x") as stream:
        json.dump(receipt, stream, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arm", choices=["typed", "bm25"])
    parser.add_argument("corpus", type=Path)
    parser.add_argument("questions", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    run(args.corpus, args.questions, args.output, args.arm)
