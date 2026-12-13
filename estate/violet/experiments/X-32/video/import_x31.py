#!/usr/bin/env python3
"""Read and replay a sealed X-31 observation without modifying the original journal."""

import argparse
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import re

from compare import (EXPERIMENTS, check_claim, digest, read_frozen, require, seal,
                     span, strict_decode, verify, wire)

PUBLISHER = EXPERIMENTS / "X-31/publisher"
LEGACY_TERMINAL = "436eb6eaf108b401628cba6e0c85238fe0ef5923e4029d778cfe4553f5b83a9b"
LEGACY_WORLD = "8c4e66d01f1257f1ecee783bc727dd5715dec25942ecb4af83ec03f8af008c4f"


def archives(attempt, terminal_sha256, film, world, world_sha256):
    verify(world, world_sha256)
    terminal = strict_decode(read_frozen(attempt / "terminal.json", terminal_sha256))
    require(terminal["attempt"] == attempt.name and terminal["status"] == "passed"
            and terminal["command_exit"] == 0, "legacy archive lacks a passed terminal")
    for name, record in terminal["files"].items():
        require(re.fullmatch(r"[a-zA-Z0-9_.-]+(?:/[a-zA-Z0-9_.-]+)*", name) and
                not {".", ".."} & set(name.split("/")), "invalid legacy artifact path")
        path = attempt / name
        verify(path, record["sha256"])
        require(path.stat().st_size == record["bytes"], "unexpected legacy artifact size")
    spec = spec_from_file_location("x31_publisher_candidate", PUBLISHER / "candidate.py")
    candidate = module_from_spec(spec)
    spec.loader.exec_module(candidate)
    config = strict_decode((PUBLISHER / "sources.json").read_bytes())[film]
    tape, bound, _, _, _, _ = candidate.bind_tape(film, config, attempt, world)
    for report in tape["reports"]:
        report.update(source_id=config["video_id"], media_sha256=config["sha256"])
    require(digest(attempt / "terminal.json") == terminal_sha256, "sealed terminal changed during replay")
    for name in ("evidence/world.sqlite", "evidence/world.sqlite-shm", "evidence/world.sqlite-wal"):
        if name in terminal["files"]:
            verify(attempt / name, terminal["files"][name]["sha256"])
    return {"schema": 1, "binding": bound, "tape": tape}


def regression_sources(attempt, world):
    imported = archives(attempt, LEGACY_TERMINAL, "kurzgesagt", world, LEGACY_WORLD)
    tape = imported["tape"]
    report, = [r for r in tape["reports"] if r["alias"] == "w0012.3"]
    require((report["modality"], report["start_ms"], report["end_ms"]) == ("vision", 360000, 390000)
            and re.search(r"\b60 doubling times\b", report["text"]), "legacy visual witness differs")
    incorrect, = [p for p in tape["proposals"] if p["evidence"] == [report["alias"]]
                  and p["claim"]["entity"] == "doubling time" and p["claim"]["value"] == "60 minutes"]
    count = {"kind": "quantity", "subject": "doubling time", "value": "60", "unit": "doubling times", "conditions": []}
    card = {"id": "x31-doublings", **span(report), "text": "60 doubling times", "claims": [count]}
    candidates = {
        "count": (count, "pass"),
        "minutes": ({**count, "unit": incorrect["claim"]["value"].split(" ", 1)[1]}, "fail"),
        "unknown_subject": ({**count, "subject": "episode length"}, "unknown"),
        "no_proposal": (None, "unknown"),
    }
    return imported, report, incorrect, card, candidates


def regression(attempt, world, verifier):
    imported, report, incorrect, card, candidates = regression_sources(attempt, world)
    outcomes = {}
    for name, (proposal, expected) in candidates.items():
        verified = check_claim(verifier, card, [span(report)], proposal)
        require(verified["verdict"] == expected, f"legacy regression did not produce {expected} for {name}")
        outcomes[name] = {"proposal": proposal, "verification": verified}
    return {"schema": 1, "binding": imported["binding"], "source_card": card, "legacy_proposal": incorrect,
            "verifier_sha256": digest(verifier), "outcomes": outcomes}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="mode", required=True)
    legacy = commands.add_parser("import")
    legacy.add_argument("attempt", type=Path)
    legacy.add_argument("terminal_sha256")
    legacy.add_argument("film")
    legacy.add_argument("world", type=Path)
    legacy.add_argument("world_sha256")
    legacy.add_argument("output", type=Path)
    test = commands.add_parser("regression")
    test.add_argument("attempt", type=Path)
    test.add_argument("world", type=Path)
    test.add_argument("verifier", type=Path)
    test.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.mode == "regression":
        payload = regression(args.attempt, args.world, args.verifier)
    else:
        payload = archives(args.attempt, args.terminal_sha256, args.film, args.world, args.world_sha256)
    seal(args.output, wire(payload))


if __name__ == "__main__":
    main()
