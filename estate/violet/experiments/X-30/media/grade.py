#!/usr/bin/env python3
"""Grade sealed X-30 candidates against an independent, held-only answer key."""

import argparse
from collections import Counter
from pathlib import Path
import sys

from media import digest, read_json, seal, wire
from reason import ARMS


def normalized(value):
    if isinstance(value, str):
        return ("text", " ".join(value.casefold().split()).rstrip("."))
    if isinstance(value, list):
        return ("list", tuple(normalized(x) for x in value))
    if isinstance(value, dict):
        return ("object", {k: normalized(v) for k, v in value.items()})
    return (type(value).__name__, value)


def grade(candidates, roster, key, output=None):
    data = read_json(candidates)
    roster_sha = digest(roster)
    frozen = read_json(roster)
    canon = read_json(key)
    episode = data["episode"]
    questions = frozen["questions"]
    ids = {q["id"] for q in questions}
    if (data["roster_sha256"] != roster_sha or frozen["episode"] != episode or
            set(canon) != {"episode", "roster_sha256", "entries"} or canon["episode"] != episode or
            canon["roster_sha256"] != roster_sha or set(canon["entries"]) != ids or
            data["arms"] != list(ARMS) or set(data["rows"]) != {f"{q}.{arm}" for q in ids for arm in ARMS}):
        raise ValueError("grading documents are not bound to the same frozen experiment")
    summaries, details = {}, {}
    for arm in ARMS:
        totals = Counter()
        pairs = {}
        for q in questions:
            ref = q["id"]
            row = data["rows"][f"{ref}.{arm}"]
            expected = canon["entries"][ref]
            if (set(expected) != {"accepted", "supporting_ms"} or
                    not isinstance(expected["accepted"], list) or not expected["accepted"] or
                    not isinstance(expected["supporting_ms"], list) or
                    any(not (isinstance(span, list) and len(span) == 2 and
                             all(type(t) is int for t in span) and 0 <= span[0] < span[1] <= q["at_ms"])
                        for span in expected["supporting_ms"]) or
                    q["kind"] == "evidence" and not expected["supporting_ms"]):
                raise ValueError("held grading key is incomplete or uses future evidence")
            totals["enrolled"] += 1
            totals["answerable_output"] += row["status"] == "answered"
            value_ok = (row["status"] == "answered" and
                        any(normalized(row["answer"]) == normalized(alias) for alias in expected["accepted"]))
            # Each cited span must intersect a keyed supporting interval. This measures
            # temporal localization only; an independent reviewer may further assess entailment.
            timing_ok = bool(row["citations"]) and all(
                any(max(start, item["span"][0]) < min(end, item["span"][1])
                    for start, end in expected["supporting_ms"]) for item in row["citations"])
            totals["answer_correct"] += value_ok
            totals["timestamp_overlap"] += timing_ok
            totals["both"] += value_ok and timing_ok
            details[f"{ref}.{arm}"] = {"status": row["status"], "answer_correct": value_ok,
                                       "timestamp_overlap": timing_ok}
            if q["kind"] == "transfer":
                pairs.setdefault(q["pair"], []).append(value_ok)
        totals["transfer_pairs"] = len(pairs)
        totals["transfer_pairs_both_correct"] = sum(len(values) == 2 and all(values) for values in pairs.values())
        summaries[arm] = dict(totals)
    result = {"episode": episode, "candidate_sha256": digest(candidates),
              "roster_sha256": roster_sha, "key_sha256": digest(key),
              "arms": summaries, "items": details}
    if output:
        seal(output, wire(result))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidates", type=Path)
    parser.add_argument("roster", type=Path)
    parser.add_argument("held_key", type=Path)
    parser.add_argument("score", type=Path)
    args = parser.parse_args()
    try:
        result = grade(args.candidates, args.roster, args.held_key, args.score)
        sys.stdout.buffer.write(wire(result["arms"]))
    except (OSError, KeyError, TypeError, ValueError) as error:
        parser.exit(1, str(error) + "\n")


if __name__ == "__main__":
    main()
