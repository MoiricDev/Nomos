#!/usr/bin/env python3
"""Exercise the paired harness without model calls on public constructed data."""

from hashlib import sha256
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from unittest.mock import patch

import compare_claim_sources as trial


def run(binder):
    film_id, config = next(iter(trial.FILMS.items()))
    case = {
        "id": "control", "source_id": film_id, "media_sha256": config["media_sha256"],
        "window_ms": [1000, 10000], "subject": "rover distance",
        "native": [{"id": "r0", "start_ms": 1000, "end_ms": 10000,
                    "text": "Only the drone traveled 12 kilometers."}],
        "captions": [{"id": "c0", "start_ms": 1000, "end_ms": 10000,
                      "text": "The rover traveled 12 kilometers."}],
    }
    claim = ["q", "12", "kilometers", []]
    answers = {
        "control.native.free": claim,
        "control.native.cited": [claim, [["r0", "Only the drone traveled 12 kilometers."]]],
        "control.captions.free": claim,
        "control.captions.cited": [claim, [["c0", "The rover traveled 12 kilometers."]]],
        "missing.captions.free": None,
        "missing.captions.cited": [claim, [["r0", "Only the drone traveled 12 kilometers."]]],
    }
    inputs = trial.wire(case) + trial.wire({**case, "id": "missing", "native": []})

    def fake_inference(mode, requests, output):
        assert mode == "text"
        assert {r["id"] for r in requests} == set(answers)
        assert all(r["max_input_tokens"] == 1500 and r["max_new_tokens"] == 160 for r in requests)
        for request in requests:
            assert 'rule unit slot use "unspecified"' in request["prompt"]
            if ".native." in request["id"]:
                assert "drone" in request["prompt"] and "The rover" not in request["prompt"]
            else:
                assert "The rover" in request["prompt"] and "drone" not in request["prompt"]
        rows = [{"id": r["id"], "status": "delivered", "text": json.dumps(answers[r["id"]]),
                 "prompt_sha256": sha256(r["prompt"].encode()).hexdigest()} for r in requests]
        output.mkdir()
        trial.write_rows(output / "predictions.jsonl", rows)
        trial.seal(output / "receipt.json", trial.wire({"admitted": len(rows)}))
        return rows

    with TemporaryDirectory(prefix="x32-claim-control-") as directory:
        directory = Path(directory)
        path = directory / "cases.jsonl"
        path.write_bytes(inputs)
        out = directory / "attempt"
        with patch.object(trial, "inference", fake_inference):
            trial.run(path, sha256(inputs).hexdigest(), binder, out)
        proposals = {r["id"]: r for r in trial.jsonl((out / "proposals.jsonl").read_bytes())}
        assert len(proposals) == 8
        for lane in ("native", "captions"):
            assert proposals[f"control.{lane}.cited"]["status"] == "proposal"
            assert proposals[f"control.{lane}.cited"]["citation_binding"]["status"] == "bound"
        # The native quote binds even though it concerns the drone. A bound
        # receipt must keep proposal status so independent grading decides support.
        assert proposals["control.native.cited"]["claim"]["subject"] == "rover distance"
        assert proposals["missing.native.cited"]["status"] == "evidence_unavailable"
        assert proposals["missing.native.free"]["status"] == "evidence_unavailable"
        assert proposals["missing.captions.free"]["status"] == "abstained"
        assert proposals["missing.captions.cited"]["citation_binding"]["reason"] == "unknown_evidence_id"
        seal = trial.strict_decode((out / "seal.json").read_bytes())
        assert seal["candidate_input_sha256"] == sha256(inputs).hexdigest()
        assert all(trial.digest(out / path) == pin for path, pin in seal["artifacts"].items())

    for field, wrong_value in (("end_ms", 10001), ("start_ms", 999), ("text", " two spaces")):
        edited = {**case, "native": [{**case["native"][0], field: wrong_value}]}
        try:
            trial.read_cases(trial.wire(edited))
        except ValueError:
            continue
        raise AssertionError(f"bad {field} admitted")


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve())
