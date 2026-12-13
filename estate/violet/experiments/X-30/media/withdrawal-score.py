#!/usr/bin/env python3
"""Check sealed withdrawal predictions and score independent entailment reviews."""

import argparse
from collections import Counter
from hashlib import sha256
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
X31 = HERE.parents[1] / "X-31"
sys.path[:0] = [str(X31 / "publisher"), str(X31 / "verification")]
from candidate import read_response
from score import digest, exact_null, jsonl, normalized, read, span

from media import seal, wire

ARMS = ("full", "target_removed", "unrelated_removed", "prior")


def require(condition, description):
    if not condition:
        raise ValueError(description)


def by_id(rows):
    mapped = {row["id"]: row for row in rows}
    require(len(rows) == len(mapped), "duplicate answer or request")
    return mapped


def prepare(frozen, candidate, expected_terminal, expected_commitment):
    terminal_path, commitment_path = candidate / "terminal.json", frozen / "commitment.json"
    require(digest(terminal_path) == expected_terminal and digest(commitment_path) == expected_commitment,
            "candidate or preview digest differs from independent seal")
    terminal, commitment = read(terminal_path), read(commitment_path)
    paths = {
        "candidate_requests_sha256": frozen / "candidate/requests.json",
        "evaluation_roster_sha256": frozen / "evaluation/roster.json",
        "evaluation_key_sha256": frozen / "evaluation/key.json",
    }
    require(commitment["schema"] == "violet-film-withdrawal-inputs-v1"
            and terminal["schema"] == "violet-film-withdrawal-candidate-v1"
            and all(digest(path) == commitment[key] for key, path in paths.items()),
            "frozen input digest or schema differs")
    request_sha = commitment["candidate_requests_sha256"]
    require(terminal["requests_sha256"] == request_sha, "run used different requests")
    requests = by_id(read(paths["candidate_requests_sha256"]))
    roster = read(paths["evaluation_roster_sha256"])
    key = read(paths["evaluation_key_sha256"])
    require(roster["candidate_requests_sha256"] == key["candidate_requests_sha256"] == request_sha,
            "roster and key differ from candidate requests")
    receipt_path = candidate / "native/receipt.json"
    require(digest(receipt_path) == terminal["native_receipt_sha256"], "native receipt digest differs")
    native = read(receipt_path)
    predictions_path = candidate / "native/predictions.jsonl"
    if terminal["native_predictions_sha256"] is not None:
        require(digest(predictions_path) == native["predictions_sha256"] == terminal["native_predictions_sha256"]
                and native["artifacts"]["revision"] == commitment["tokenizer_revision"], "native prediction seal differs")
        predictions = by_id(jsonl(predictions_path))
    else:
        require(not predictions_path.exists() and native["status"] == "unavailable_runtime",
                "native prediction file accounting differs")
        predictions = {}
    require(set(predictions) <= set(requests) and len(predictions) == terminal["returned"] == native["admitted"]
            and len(requests) == terminal["enrolled"] == native["requested"] == commitment["requests"],
            "native outcome accounting differs")
    checked, queue = set(), []
    results = {}
    for case in roster["cases"]:
        identifier, cutoff = case["case_id"], case["cutoff_ms"]
        truth = key["cases"][identifier]
        require(set(case["arms"]) == set(ARMS), "missing arm")
        result = {}
        for arm in ARMS:
            row = case["arms"][arm]
            id = f"{identifier}.{arm}"
            request, prediction = requests[id], predictions.get(id)
            require(id not in checked and request["prompt"] == row["prompt"] and request["max_new_tokens"] == 96
                    and sha256(request["prompt"].encode()).hexdigest() == row["prompt_sha256"],
                    "request prompt or budget differs")
            checked.add(id)
            require(all(item["source_id"] == case["source_id"]
                        and 0 <= item["start_ms"] < item["end_ms"] <= cutoff
                        for item in row["available_evidence"]), "report outside its enrolled source or cutoff")
            if prediction is not None:
                require(prediction["prompt_sha256"] == row["prompt_sha256"]
                        and prediction["prompt_tokens"] == row["prompt_tokens"],
                        "native prompt identity or tokenizer length differs")
            answer = read_response(row, prediction)
            exact = answer["status"] == "answered" and normalized(answer["answer"]) in {
                normalized(alias) for alias in truth["accepted"]}
            cited = answer["citations"]
            localized = bool(cited) and all(cit["id"] in truth["verified_report_aliases"]
                                            and any(span((cit["start_ms"], cit["end_ms"]), window)
                                                    for window in truth["supporting_ms"]) for cit in cited)
            if exact and localized:
                queue.append({"id": id, "case_id": identifier, "cutoff_ms": cutoff, "source_id": case["source_id"],
                              "question_prompt": row["prompt"].split("\nReports ", 1)[0],
                              "answer": answer["answer"], "citations": cited,
                              "available_evidence": row["available_evidence"], "supporting_ms": truth["supporting_ms"]})
            result[arm] = {"id": id, "status": answer["status"], "exact": bool(exact),
                           "explicit_null": answer["status"] == "abstained" and exact_null(answer["raw_output"])}
        results[identifier] = {"source_id": case["source_id"], "arms": result}
    require(checked == set(requests) and len(results) == len(roster["cases"]) == len(key["cases"])
            and set(results) == set(key["cases"]), "response roster coverage differs")
    binding = {"candidate_terminal_sha256": expected_terminal, "input_commitment_sha256": expected_commitment,
               "scorer_sha256": digest(Path(__file__))}
    return {"binding": binding, "review_queue": queue, "cases": results, "nominations": roster["nominations"]}


def score(prepared, review):
    require(prepared["binding"] == review["binding"], "independent review differs from candidate seal")
    allowed = {item["id"] for item in prepared["review_queue"]}
    require(set(review["decisions"]) == allowed, "unresolved or extraneous entailment decisions")
    for decision in review["decisions"].values():
        require(set(decision) == {"source_entails", "retained_report_entails", "reason"}
                and type(decision["source_entails"]) is bool and type(decision["retained_report_entails"]) is bool
                and bool(decision["reason"].strip()), "invalid entailment decision")
    grounded = {id for id, item in review["decisions"].items()
                if item["source_entails"] and item["retained_report_entails"]}
    films = {}
    for case in prepared["cases"].values():
        counts = films.setdefault(case["source_id"], Counter())
        full, target, foil, prior = (case["arms"][arm] for arm in ARMS)
        eligible = full["id"] in grounded
        counts.update({"enrolled": 1, "full_grounded": eligible, "foil_grounded": foil["id"] in grounded,
                       "prior_exact": prior["exact"], "target_null_all_cases": target["explicit_null"],
                       "foil_null_all_cases": foil["explicit_null"], "conditional_cases": eligible,
                       "target_null_conditional": eligible and target["explicit_null"],
                       "foil_null_conditional": eligible and foil["explicit_null"]})
        for arm in ARMS:
            counts[f"{arm}_status_{case['arms'][arm]['status']}"] += 1
    totals = Counter()
    for film in films.values():
        totals.update(film)
    eligible_films = sum(film["conditional_cases"] > 0 for film in films.values())
    return {"schema": "violet-film-withdrawal-result-v1", "binding": prepared["binding"],
            "nominations": Counter(prepared["nominations"].values()), "films": films, "totals": totals,
            "conditional_coverage_passes": totals["conditional_cases"] >= 6 and eligible_films >= 2}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("frozen", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("terminal_sha256")
    parser.add_argument("commitment_sha256")
    parser.add_argument("output", type=Path)
    parser.add_argument("--review", type=Path)
    args = parser.parse_args()
    prepared = prepare(args.frozen, args.candidate, args.terminal_sha256, args.commitment_sha256)
    result = score(prepared, read(args.review)) if args.review else prepared
    if args.review:
        result["independent_review_sha256"] = digest(args.review)
    seal(args.output, wire(result))
    print(digest(args.output))


if __name__ == "__main__":
    main()
