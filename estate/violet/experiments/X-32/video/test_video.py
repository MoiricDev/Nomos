#!/usr/bin/env python3
"""Check frozen caption spans, condition preservation, and matched prompt controls."""

from copy import deepcopy
from pathlib import Path
import sys

from compare import (FILMS, answer_packet, answer_prompt, check_claim, load_cards, load_roster,
                     parse_answer, read_frozen, require, seal, span, validate_captions, wire)


def main():
    verifier, root, roster_path, cards_path = map(Path, sys.argv[1:5])
    roster = read_frozen(roster_path, sys.argv[5])
    card_rows = read_frozen(cards_path, sys.argv[6])
    for source_id in FILMS:
        require(len(load_roster(roster, source_id)) == 8, "unexpected film denominator")
        validate_captions(load_cards(card_rows, source_id), root / source_id)

    source_id = "094y1Z2wpJg"
    cases = load_roster(roster, source_id)
    cards = load_cards(card_rows, source_id)
    odd, = [card for card in cards if card["id"] == "c-odd"]
    correct, = odd["claims"]
    report = {"alias": "test-collatz", **span(odd)}
    controls = (('exact_odd', correct, "pass"),
                ('omitted_odd', {**correct, "conditions": []}, "fail"),
                ('wrong_multiplier', {**correct, "parameters": {"multiplier": "2", "offset": "1"}}, "fail"),
                ('wrong_input_unit', {**correct, "input_unit": "years"}, "fail"),
                ('unknown_subject', {**correct, "subject": "different subject"}, "unknown"))
    results = {}
    for name, claim, expected in controls:
        receipt = check_claim(verifier, odd, [span(report)], claim)
        require(receipt["verdict"] == expected, "conditional arithmetic control failed")
        results[name] = {"proposal": claim, "verification": receipt}
    disjoint = {**span(report), "start_ms": odd["end_ms"], "end_ms": odd["end_ms"] + 1}
    disjoint_receipt = check_claim(verifier, odd, [disjoint], correct)
    require(disjoint_receipt["verdict"] == "fail", "right-side boundary observation was treated as overlapping")
    results["disjoint_seal"] = {"proposal": correct, "verification": disjoint_receipt, "source_report": disjoint}

    case = cases[0]
    receipt = check_claim(verifier, odd, [span(report)], correct)
    checks = [{"status": "accepted", "verification": receipt}]
    raw, additions = answer_packet(case, cards, [report], checks)
    require(len(additions) == 1 and additions[0]["cite"] == odd["id"], "checked claim missing")
    flat = answer_prompt(case, raw, [])
    checked = answer_prompt(case, raw, additions)
    require(checked.startswith(flat + "\nChecked claims"), "raw evidence differs between arms")

    masked_case = deepcopy(case)
    masked_case["withheld_ms"] = [[odd["start_ms"], odd["end_ms"]]]
    masked, additions = answer_packet(masked_case, cards, [report], checks)
    require(not additions and {row["alias"] for row in masked}.isdisjoint({odd["id"], report["alias"]}),
            "masked card or model report appeared in checked prompt")
    require(answer_prompt(masked_case, masked, []) == answer_prompt(masked_case, masked, additions),
            "empty checked arm changed the prompt")
    parsed = parse_answer({"status": "delivered", "text": '{"answer":"28","evidence":["c-odd"]}'}, flat, raw)
    require(parsed["status"] == "answered" and parsed["citations"][0]["end_ms"] == odd["end_ms"],
            "citation did not bind its exact source span")
    require(parse_answer({"status": "delivered", "text": '{"answer":"28","evidence":["wrong"]}'},
                         flat, raw)["status"] == "invalid", "out-of-context source was accepted")
    seal(Path(sys.argv[7]), wire({"source_card": odd, "outcomes": results, "caption_cards_bound": 8,
                                 "matched_prompts": True, "mask_preserved": True}))
    print("video method checks passed")


if __name__ == "__main__":
    main()
