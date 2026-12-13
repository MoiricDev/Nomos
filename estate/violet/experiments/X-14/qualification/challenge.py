#!/usr/bin/env python3
"""Blinded synthetic qualification benchmark with a separate score phase."""
import argparse
from contextlib import closing
from collections import Counter, defaultdict
import json
from pathlib import Path
import re
import sqlite3

CAP = 8
SCOPE_KEYS = {"project", "host", "gate", "revision"}
VERDICTS = {"passed", "failed"}
TOKEN = re.compile(r"[a-z0-9]+")
HERE = Path(__file__).resolve().parent


def read_rows(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def indexed(rows):
    result = {row["id"]: row for row in rows}
    if len(result) != len(rows):
        raise ValueError("duplicate identifier")
    return result


def lexical(text):
    return TOKEN.findall(text.casefold())


def text_index(corpus):
    database = sqlite3.connect(":memory:")
    database.execute("CREATE VIRTUAL TABLE docs USING fts5(identifier UNINDEXED, wire)")
    database.executemany("INSERT INTO docs VALUES (?, ?)", (
        (row["id"], json.dumps(row, sort_keys=True)) for row in corpus))
    return database


def bm25_search(database, question):
    tokens = lexical(question["question"])
    for value in question["scope"].values():
        tokens.extend(lexical(value))
    query = " OR ".join(dict.fromkeys(tokens))
    return [row[0] for row in database.execute(
        "SELECT identifier FROM docs WHERE docs MATCH ? ORDER BY bm25(docs), identifier LIMIT ?",
        (query, CAP),
    )]


def typed_search(corpus, scope):
    # Traverse exact project/host/gate/revision to its inventory and finalized receipt rows.
    return sorted(row["id"] for row in corpus if row["scope"] == scope)[:CAP]


def decide(records, scope):
    scoped = [row for row in records if row["scope"] == scope]
    inventories = [row for row in scoped if row["type"] == "inventory"]
    if len(inventories) != 1 or inventories[0]["coverage"] != "complete":
        return "unknown", []
    inventory = inventories[0]
    receipts = [row for row in scoped if row["type"] == "receipt"]
    if not receipts and inventory["receipts"] == []:
        return "unknown", [inventory["id"]]
    if len(receipts) == 1:
        receipt = receipts[0]
        if (inventory["receipts"] == [receipt["id"]] and receipt["finalized"] is True
                and receipt["verdict"] in VERDICTS):
            return receipt["verdict"], [inventory["id"], receipt["id"]]
    return "unknown", []


def candidate(corpus_file, questions_file, output):
    corpus = read_rows(corpus_file)
    records = indexed(corpus)
    questions = read_rows(questions_file)
    with closing(text_index(corpus)) as database, output.open("x") as stream:
        for question in questions:
            scope = question["scope"]
            if scope.keys() != SCOPE_KEYS:
                raise ValueError(f"invalid scope: {scope!r}")
            retrievals = {
                "typed": typed_search(corpus, scope),
                "bm25": bm25_search(database, question),
            }
            for arm, ids in retrievals.items():
                conclusion, citations = decide([records[ident] for ident in ids], scope)
                row = dict(id=question["id"], arm=arm, retrieval=ids,
                           conclusion=conclusion, evidence=citations)
                stream.write(json.dumps(row, sort_keys=True) + "\n")


def witness(citations, conclusion, scope, retrieved, corpus, expected):
    # Require exact citations and verify their meaning from the raw catalogue.
    if (len(citations) != len(set(citations)) or set(citations) != set(expected)
            or any(ident not in retrieved or ident not in corpus for ident in citations)):
        return False
    scoped = [row for row in corpus.values() if row["scope"] == scope]
    inventory = [row for row in scoped if row["type"] == "inventory"]
    receipts = [row for row in scoped if row["type"] == "receipt"]
    if len(inventory) != 1:
        return False
    entry = inventory[0]
    if entry["id"] not in citations or entry["coverage"] != "complete":
        return False
    if sorted(entry["receipts"]) != sorted(row["id"] for row in receipts):
        return False
    if conclusion == "unknown":
        return not receipts and len(citations) == 1
    return (conclusion in VERDICTS and len(citations) == 2 and len(receipts) == 1
            and receipts[0]["id"] in citations and receipts[0]["finalized"] is True
            and receipts[0]["verdict"] == conclusion)


def score(corpus_file, questions_file, predictions_file, key_file, output):
    records = indexed(read_rows(corpus_file))
    questions = indexed(read_rows(questions_file))
    key = indexed(read_rows(key_file))
    if questions.keys() != key.keys():
        raise ValueError("questions and key do not match")
    partitions = {}
    for question in questions.values():
        family, partition = question["family"], question["partition"]
        if partitions.setdefault(family, partition) != partition:
            raise ValueError(f"split family {family}")
        expected = key[question["id"]]
        if not witness(expected["evidence"], expected["conclusion"], question["scope"],
                       records, records, expected["evidence"]):
            raise ValueError(f"invalid frozen key for {question['id']}")
    predictions = {}
    for row in read_rows(predictions_file):
        idx = (row["id"], row["arm"])
        ids = row["retrieval"]
        if (idx in predictions or len(ids) != len(set(ids)) or len(ids) > CAP
                or not set(ids) <= records.keys() or row["conclusion"] not in {*VERDICTS, "unknown"}):
            raise ValueError(f"invalid prediction {idx!r}")
        predictions[idx] = row
    if set(predictions) != {(ident, arm) for ident in questions for arm in ("typed", "bm25")}:
        raise ValueError("prediction coverage or arms differ from protocol")
    counts = defaultdict(Counter)
    families = defaultdict(Counter)
    cases = []
    for (ident, arm), row in predictions.items():
        q, expected = questions[ident], key[ident]
        outcome = row["conclusion"]
        right = outcome == expected["conclusion"]
        supported = right and witness(row["evidence"], outcome, q["scope"],
                                      row["retrieval"], records, expected["evidence"])
        family_count = families[q["family"]]
        family_count[arm] += supported
        family_count[arm + "_cases"] += 1
        counts[q["partition"], arm].update(dict(
            questions=1, correct_conclusions=int(right), supported=int(supported),
            supported_abstentions=int(outcome == "unknown" and supported),
            unsupported_abstentions=int(outcome == "unknown" and not supported),
            incorrect_abstentions=int(outcome == "unknown" and not right),
            failed_to_abstain=int(outcome != "unknown" and expected["conclusion"] == "unknown"),
            unsupported_non_abstentions=int(outcome != "unknown" and not supported),
            records=len(row["retrieval"]), model_calls=0, model_tokens=0,
        ))
        cases.append(dict(id=ident, arm=arm, expected=expected["conclusion"],
                          conclusion=outcome, supported=supported))
    summary = {
        partition: {arm: dict(counts[partition, arm]) for arm in ("typed", "bm25")}
        for partition in sorted(set(partitions.values()))
    }
    family_report = {}
    for family, values in sorted(families.items()):
        if values["typed_cases"] != values["bm25_cases"]:
            raise ValueError("unpaired family")
        family_report[family] = dict(partition=partitions[family], cases=values["typed_cases"],
                                     typed=values["typed"], bm25=values["bm25"],
                                     paired_difference=(values["typed"] - values["bm25"])
                                     / values["typed_cases"])
    with output.open("x") as stream:
        json.dump(dict(summary=summary, families=family_report, cases=cases), stream,
                  indent=2, sort_keys=True)
        stream.write("\n")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    sub = cli.add_subparsers(dest="command", required=True)
    for name, paths in (("candidate", ("corpus", "questions", "output")),
                        ("score", ("corpus", "questions", "predictions", "key", "output"))):
        command = sub.add_parser(name)
        for path in paths:
            command.add_argument(path, type=Path)
    args = cli.parse_args()
    if args.command == "candidate":
        candidate(args.corpus, args.questions, args.output)
    else:
        score(args.corpus, args.questions, args.predictions, args.key, args.output)


if __name__ == "__main__":
    main()
