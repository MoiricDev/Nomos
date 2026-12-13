#!/usr/bin/env python3
"""Project and replay the exact sealed X-32 claim prompts on Luna Low."""

import argparse
from collections import Counter
from hashlib import sha256
import os
from pathlib import Path
import re
import sys
from types import SimpleNamespace

import compare_claim_sources as trial

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import hosted

QWEN_SEAL = "54e37a4bff12dbe0648c3dba4b8fa47034a0e16f0ed48d4eb7cb908033259679"
INPUT_PIN = "67fa175f50e50863b502cdda7122475b7570191a62d0594788b8dd32387adeda"
ARTIFACTS = {"requests.json", "model/predictions.jsonl", "model/receipt.json", "proposals.jsonl"}


def cohort(original):
    comparison = original / "comparison"
    terminal = trial.strict_decode(trial.read_frozen(comparison / "seal.json", QWEN_SEAL))
    trial.require(terminal["candidate_input_sha256"] == INPUT_PIN, "different archived cohort")
    trial.require(terminal["artifacts"].keys() == ARTIFACTS, "unexpected archived artifact inventory")
    for relative, pin in terminal["artifacts"].items():
        trial.require(trial.digest(comparison / relative) == pin, f"changed archive member: {relative}")
    cases = trial.read_cases(trial.read_frozen(original / "inference-input/candidate.jsonl", INPUT_PIN))
    requests = trial.strict_decode((comparison / "requests.json").read_bytes())
    predictions = trial.jsonl((comparison / "model/predictions.jsonl").read_bytes())
    cells = [(case, lane, method) for case in cases for lane in trial.SOURCES for method in trial.METHODS]
    trial.require(len(cells) == len(requests) == len(predictions) == 60, "incomplete archived comparison")
    packets = []
    for (case, lane, method), request, prediction in zip(cells, requests, predictions, strict=True):
        ident = f'{case["id"]}.{lane}.{method}'
        prompt = trial.make_prompt(case["subject"], case[lane], method)
        trial.require(bool(case[lane]) and request == {
            "id": ident, "prompt": prompt, "max_input_tokens": 1500, "max_new_tokens": 160,
        }, "original request differs from the reconstructed paired cell")
        trial.require(prediction["id"] == ident
                      and prediction["prompt_sha256"] == sha256(prompt.encode()).hexdigest(),
                      "archived Qwen prompt hash mismatch")
        packets.append({"id": ident, "source_id": case["source_id"], "prompt": request["prompt"]})
    return terminal, cells, packets


def freeze(args):
    _, _, packets = cohort(args.original)
    trial.require(re.fullmatch(r"[0-9a-f]{40}", args.revision) is not None, "expected immutable source revision")
    trial.read_frozen(args.scorer, args.scorer_sha256)
    trial.read_frozen(args.contract, args.contract_sha256)
    args.output.mkdir(mode=0o700)
    output = args.output.resolve(strict=True)
    projection = b"".join(trial.wire(row) for row in packets)
    projection_hash = sha256(projection).hexdigest()
    hosted.write(output / "projection.jsonl", projection)
    manifest = {
        "revision": 1, "study": "X-32", "lane": "claim-sources", "model": "gpt-6-luna",
        "reasoning_effort": "low", "cli_version": "codex-cli 0.167.1", "input_kind": "x32_claim_sources",
        "source_revision": args.revision, "projection_path": str(output / "projection.jsonl"),
        "projection_sha256": projection_hash, "call_count": len(packets),
        "request_byte_limit": 8192, "response_byte_limit": 4096, "call_deadline_seconds": 90,
        "calls": [{"call_id": f"x32-claims-{ordinal:02}", "input_id": row["id"],
                   "prompt_sha256": sha256(row["prompt"].encode()).hexdigest()}
                  for ordinal, row in enumerate(packets, 1)],
    }
    raw = trial.wire(manifest)
    hosted.write(output / "manifest.json", raw)
    addendum = {
        "study": "X-32", "base_manifest_sha256": sha256(raw).hexdigest(),
        "scorer_path": str(args.scorer.resolve(strict=True)), "scorer_sha256": args.scorer_sha256,
        "scoring_specification": {
            "scope": "same-input retrospective claim diagnosis",
            "input_sha256": projection_hash, "qwen_terminal_sha256": QWEN_SEAL,
            "candidate_input_sha256": INPUT_PIN,
            "contract_path": str(args.contract.resolve(strict=True)), "contract_sha256": args.contract_sha256,
        },
    }
    hosted.write(output / "addendum.json", trial.wire(addendum))


def extract(args):
    terminal, cells, packets = cohort(args.original)
    frozen = args.frozen
    projected = (frozen / "projection.jsonl").read_bytes()
    trial.require(projected == b"".join(trial.wire(row) for row in packets), "provider prompts differ from Qwen")
    manifest = trial.strict_decode((frozen / "manifest.json").read_bytes())
    addendum = trial.strict_decode((frozen / "addendum.json").read_bytes())
    contract = addendum["scoring_specification"]
    trial.read_frozen(Path(contract["contract_path"]), contract["contract_sha256"])
    trial.read_frozen(Path(addendum["scorer_path"]), addendum["scorer_sha256"])
    manifest_pin = trial.digest(frozen / "manifest.json")
    addendum_pin = trial.digest(frozen / "addendum.json")
    trial.require((args.archive / "protocol-addendum.json").read_bytes() == (frozen / "addendum.json").read_bytes(),
                  "scoring addendum differs from dispatch archive")
    trial.require(addendum["base_manifest_sha256"] == manifest_pin
                  and contract["qwen_terminal_sha256"] == QWEN_SEAL
                  and contract["candidate_input_sha256"] == INPUT_PIN, "invalid provider binding")
    journal = trial.jsonl((args.archive / "reservations.jsonl").read_bytes())
    expected = {row["call_id"] for row in manifest["calls"]}
    for event in ("reserved", "attempt_started", "attempt_finished"):
        observed = [row["call_id"] for row in journal if row["event"] == event]
        trial.require(len(observed) == len(set(observed)) and set(observed) <= expected, "unstable dispatch journal")
        if event == "reserved":
            trial.require(set(observed) == expected, "incomplete reservation")
    trial.require(trial.digest(args.binder) == terminal["binding_executable_sha256"], "literal binder changed")
    args.output.mkdir(mode=0o700)
    response_path = args.output / "responses.jsonl"
    hosted.extract(SimpleNamespace(frozen=frozen, archive=args.archive, output=response_path))
    responses = trial.jsonl(response_path.read_bytes())
    trial.require([row["case_id"] for row in responses] == [pkt["id"] for pkt in packets],
                  "incomplete provider extraction")
    proposals = []
    for (case, lane, method), response in zip(cells, responses, strict=True):
        status = response["status"]
        interpreted = (
            trial.interpret(case, lane, method, {"status": status, "text": response["raw"]}, args.binder)
            if status == "delivered" else {"status": "provider_unavailable"}
        )
        proposals.append({"id": response["case_id"], "case_id": case["id"],
                          "source": lane, "method": method, **interpreted})
    trial.write_rows(args.output / "proposals.jsonl", proposals)
    trial.seal(args.output / "seal.json", trial.wire({
        "schema": "violet-x32-luna-claim-proposals-v1", "candidate_input_sha256": INPUT_PIN,
        "qwen_terminal_sha256": QWEN_SEAL, "exact_qwen_prompt_matches": len(packets),
        "manifest_sha256": manifest_pin, "addendum_sha256": addendum_pin,
        "binding_executable_sha256": terminal["binding_executable_sha256"],
        "reservations_sha256": trial.digest(args.archive / "reservations.jsonl"),
        "delivery": dict(Counter(row["status"] for row in responses)),
        "artifacts": {name: trial.digest(args.output / name) for name in ("proposals.jsonl", "responses.jsonl")},
    }))


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    setter = commands.add_parser("freeze")
    setter.add_argument("revision")
    for name in ("original", "scorer", "contract", "output"):
        setter.add_argument(name, type=Path)
    setter.add_argument("--scorer-sha256", required=True)
    setter.add_argument("--contract-sha256", required=True)
    getter = commands.add_parser("extract")
    for name in ("original", "frozen", "archive", "binder", "output"):
        getter.add_argument(name, type=lambda s: Path(s).resolve())
    args = parser.parse_args()
    {"freeze": freeze, "extract": extract}[args.command](args)


if __name__ == "__main__":
    main()
