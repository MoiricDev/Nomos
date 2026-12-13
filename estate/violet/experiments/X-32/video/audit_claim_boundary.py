#!/usr/bin/env python3
"""Replay the sealed X-32 proposal receipts and probe the report trust boundary."""

import argparse
from collections import Counter
from pathlib import Path

from compare import (
    FILMS,
    check_claim,
    jsonl,
    load_cards,
    load_roster,
    native_reports,
    proposals_plan,
    read_frozen,
    require,
    span,
)
from media import digest, seal, wire
from reason import strict_decode

STUDY = Path(__file__).resolve().parents[1]
ATTEMPTS = {
    "collatz": (
        "094y1Z2wpJg",
        "3b56d62ff90daced84d31a6980aea483454995f4da4123b46ff060d55fb43571",
    ),
    "stellar": (
        "v3y8AIEX_dU",
        "b4ea1ab556cbb73439cfc2104b7a2ded5a7ec03fe4a63249589bd0f5c39c40d0",
    ),
    "fourier": (
        "spUNpyF58BY",
        "21aaf349c0b121ad230997787528370b0700c6ab976dc3b0224c92f4d9ca30a4",
    ),
}
ROSTER = "0723213c91a848d511816a7f2a20d5930ac0b3df4e88afa1e254edb47df7bb98"
CARDS = "7796b5cebd47588076682c88e24377362f695c1c5bcaea0c99ceb6de77606c50"


def terminal(attempt, expected=None):
    index = attempt / "terminal.json"
    data = strict_decode(read_frozen(index, expected) if expected else index.read_bytes())
    require(
        data["attempt"] == attempt.name and data["status"] == "passed" and data["command_exit"] == 0,
        f"unusable terminal receipt for {attempt.name}",
    )
    require(
        all(digest(attempt / file) == entry["sha256"] for file, entry in data["files"].items()),
        f"changed archive for {attempt.name}",
    )
    return data["files"]


def boundary_probe(verifier):
    film = ATTEMPTS["collatz"][0]
    claim = {
        "kind": "quantity",
        "subject": "test container capacity",
        "value": "17",
        "unit": "liter",
        "conditions": ["when sealed"],
    }
    card = {
        "source_id": film,
        "media_sha256": FILMS[film]["media_sha256"],
        "start_ms": 12000,
        "end_ms": 16000,
        "modality": "speech",
        "text": "The test container capacity is 17 liters when sealed.",
        "id": "synthetic-boundary-control",
        "claims": [claim],
    }
    report = span(card)
    unrelated = {**report, "text": "Today the crew opened a blue door."}
    disjoint = {**report, "start_ms": card["end_ms"], "end_ms": 20000}
    probes = {
        "supporting_report": (report, claim, "trusted_card_match"),
        "unrelated_overlapping_report": (unrelated, claim, "trusted_card_match"),
        "contradicting_overlapping_report": (
            {**report, "text": "The test container capacity is 3 drums when unsealed."},
            claim,
            "trusted_card_match",
        ),
        "nonoverlapping_report": (disjoint, claim, "observation_span_mismatch"),
        "removed_condition": (report, {**claim, "conditions": []}, "trusted_card_disagrees"),
        "wrong_unit": (report, {**claim, "unit": "minute"}, "trusted_card_disagrees"),
    }
    results = {}
    for name, (test_report, proposal, expected) in probes.items():
        result = check_claim(verifier, card, [test_report], proposal)
        require(result["reason"] == expected, f"unexpected boundary verdict for {name}")
        results[name] = {key: result[key] for key in ("reason", "verdict")}
    return results


def audit(archive):
    method = archive / "attempts/x32-video-method-checks-01"
    terminal(method)
    verifier = method / "evidence/x32-video-verifier"
    roster_raw = read_frozen(archive / "verification/video-roster.jsonl", ROSTER)
    cards_raw = read_frozen(archive / "verification/video-cards.jsonl", CARDS)
    original = strict_decode((STUDY / "result.json").read_bytes())
    totals = Counter()
    counts = {}
    pins = {}
    for name, (film, compared_pin) in ATTEMPTS.items():
        comparison = archive / f"attempts/x32-video-{name}-compare-01"
        terminal(comparison, compared_pin)
        observation = archive / f"attempts/x32-video-{name}-observe-01"
        observation_path = "evidence/observation/native/observations.json"
        observation_pin = terminal(observation)[observation_path]["sha256"]
        reports = native_reports(
            (observation / observation_path).parents[1],
            film,
            observation_pin,
            original["video"]["films"][name]["cutoff_ms"],
        )
        plans = proposals_plan(load_roster(roster_raw, film), load_cards(cards_raw, film), reports)
        rows = jsonl((comparison / "evidence/comparison/claim-checks.jsonl").read_bytes())
        require(
            {row["case_id"] for row in rows} == set(plans) and len(rows) == len(plans),
            f"proposal roster changed for {name}",
        )
        reasons = Counter()
        for row in rows:
            plan = plans[row["case_id"]]
            proposal = row["proposal"]
            require(
                row["card_id"] == plan["card"]["id"] and proposal is not None,
                "receipt does not match planned proposal",
            )
            require(
                bool(plan["reports"]) == (proposal["model"] is not None),
                "eligible report and retained inference disagree",
            )
            result = check_claim(
                verifier, plan["card"], plan["reports"], proposal["claim"], proposal["malformed"]
            )
            require(result == row["verification"], "sealed claim verification did not replay")
            reasons[result["reason"]] += 1
        totals.update(reasons)
        counts[name] = {"attempts": len(rows), "native_reports": len(reports), "reasons": dict(reasons)}
        pins[name] = {"comparison_terminal": compared_pin, "observation_terminal": digest(observation / "terminal.json")}
    return {
        "schema": "violet-x32-claim-boundary-audit-v1",
        "archived": {
            "by_film": counts,
            "reasons": dict(totals),
            "receipts_replayed": totals.total(),
            "inputs": {"roster": ROSTER, "cards": CARDS, "archive_terminals": pins},
        },
        "synthetic_held_claim_probes": boundary_probe(verifier),
        "verifier_sha256": digest(verifier),
        "verifier_terminal_sha256": digest(method / "terminal.json"),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path)
    options = parser.parse_args()
    seal(options.output, wire(audit(options.archive)))


if __name__ == "__main__":
    main()
