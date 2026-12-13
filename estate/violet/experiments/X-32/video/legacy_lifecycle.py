#!/usr/bin/env python3
"""Replay X-31 witnesses through the durable X-32 verification lifecycle."""

import argparse
from pathlib import Path

from compare import check_claim, digest, require, seal, span, strict_decode, wire
from import_x31 import regression_sources


def exercise(attempt, world, core, verifier, journal):
    from host import Store

    imported, vision, original, vision_card, candidates = regression_sources(attempt, world)
    speech, = [report for report in imported["tape"]["reports"] if report["alias"] == "w0012.1"]
    phrase = "about 60 doubling times"
    require(speech["modality"] == "speech" and phrase in speech["text"], "speech witness differs from the sealed report")
    speech_claim = {**vision_card["claims"][0], "conditions": ["approximate"]}
    speech_card = {"id": "x31-doublings-speech", **span(speech), "text": phrase, "claims": [speech_claim]}
    controls = {
        "legacy-count": (vision_card, vision, *candidates["count"]),
        "legacy-minutes": (vision_card, vision, *candidates["minutes"]),
        "legacy-no-proposal": (vision_card, vision, *candidates["no_proposal"]),
        "legacy-speech-count": (speech_card, speech, speech_claim, "pass"),
    }

    store = Store(journal, core)
    require(not store.snapshot()["cases"], "legacy lifecycle check needs a new journal")
    card_hashes = {card["id"]: store.put(wire(card)) for card in (vision_card, speech_card)}
    for case_id, (card, report, claim, _) in controls.items():
        source = {"report": span(report), "claim": claim}
        store.admit(case_id, "video", store.put(wire(source)), ["x31_archived_control"], "x32_video_source_card",
                    dependencies=[card_hashes[card["id"]]])

    def callback(effect):
        card, _, _, _ = controls[effect["case_id"]]
        source = strict_decode(store.get(effect["input_sha256"]))
        if effect["role"] == "propose":
            return {"status": "delivered", "output_sha256": store.put(wire(source))}
        receipt = check_claim(verifier, card, [source["report"]], source["claim"])
        return {"status": "delivered", "verdict": receipt["verdict"], "output_sha256": store.put(wire(receipt))}

    while pending := store.pending():
        for effect in pending:
            store.run(effect["id"], callback)

    before = store.snapshot()
    outcomes = {}
    expected_states = {"pass": "accepted", "fail": "rejected", "unknown": "unresolved"}
    for case_id, (_, _, claim, expected) in controls.items():
        case = before["cases"][case_id]
        completion = case["slots"][0]["verify"]["completion"]
        receipt = strict_decode(store.get(completion["output_sha256"]))
        require(completion["verdict"] == receipt["verdict"] == expected
                and case["resolution"]["status"] == expected_states[expected], "legacy control resolution differs")
        outcomes[case_id] = {"claim": claim, "verification": receipt, "resolution": case["resolution"]}
    require(not before["running"] and not before["pending"], "unsettled legacy effects before withdrawal")

    withdrawn = card_hashes[vision_card["id"]]
    store.invalidate(withdrawn, "Independent lifecycle regression withdraws the visual source card")
    after = store.snapshot()
    dependent = {case_id for case_id, case in before["cases"].items() if withdrawn in case["dependencies"]}
    invalidated = {case_id for case_id, case in after["cases"].items()
                   if case["resolution"]["status"] == "evidence_invalidated"}
    require(dependent == invalidated == {"legacy-count", "legacy-minutes", "legacy-no-proposal"}
            and before["cases"]["legacy-speech-count"] == after["cases"]["legacy-speech-count"]
            and not after["running"] and not after["pending"], "legacy withdrawal escaped its dependent cases")
    historical = store.snapshot(at=before["seq"])
    require(historical == before, "legacy withdrawal changed historical replay")
    return {"schema": 1, "legacy_binding": imported["binding"], "legacy_proposal": original,
            "card_sha256": card_hashes, "withdrawn_sha256": withdrawn, "outcomes": outcomes,
            "before": before, "after": after, "historical_equal": True,
            "core_sha256": digest(core), "verifier_sha256": digest(verifier)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("attempt", "world", "core", "verifier", "journal", "receipt"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    seal(args.receipt, wire(exercise(args.attempt, args.world, args.core, args.verifier, args.journal)))


if __name__ == "__main__":
    main()
