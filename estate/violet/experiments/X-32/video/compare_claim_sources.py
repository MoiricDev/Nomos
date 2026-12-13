#!/usr/bin/env python3
"""Run matched typed claim proposals with independent scoring after output seal."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess

from compare import FILMS, identifier, jsonl, parse_claim, proposal_prompt, read_frozen, require, write_rows
from inference import inference
from media import digest, seal, wire
from reason import generated_json, strict_decode

SOURCES = ("native", "captions")
METHODS = ("free", "cited")
INPUT_FIELDS = {"id", "source_id", "media_sha256", "window_ms", "subject", "native", "captions"}
REPORT_FIELDS = {"id", "start_ms", "end_ms", "text"}
MAX_CASES = 48


def read_cases(raw):
    cases = jsonl(raw)
    require(1 <= len(cases) <= MAX_CASES, "invalid claim case count")
    ids = set()
    for case in cases:
        require(isinstance(case, dict) and set(case) == INPUT_FIELDS, "invalid claim case fields")
        require(identifier(case["id"]) and len(case["id"]) <= 48 and case["id"] not in ids,
                "invalid or duplicate case ID")
        ids.add(case["id"])
        source = FILMS.get(case["source_id"])
        require(source is not None and case["media_sha256"] == source["media_sha256"],
                "unexpected source edition")
        window = case["window_ms"]
        require(isinstance(window, list) and len(window) == 2 and all(type(x) is int for x in window),
                "invalid matched evidence window")
        start, end = window
        require(0 <= start < end <= source["duration_ms"] and end - start <= 60000,
                "window outside source edition or over duration bound")
        subject = case["subject"]
        require(isinstance(subject, str) and subject == " ".join(subject.split())
                and 1 <= len(subject.encode()) <= 128, "invalid extraction subject")
        for lane in SOURCES:
            validate_reports(case[lane], start, end)
    return cases


def validate_reports(reports, start, end):
    require(isinstance(reports, list) and len(reports) <= 16, "invalid source report count")
    ids = set()
    clocks = []
    text_bytes = 0
    for report in reports:
        require(isinstance(report, dict) and set(report) == REPORT_FIELDS, "invalid source report fields")
        require(identifier(report["id"]) and len(report["id"]) <= 16 and report["id"] not in ids,
                "invalid or duplicate source report identity")
        ids.add(report["id"])
        lo, hi, text = report["start_ms"], report["end_ms"], report["text"]
        require(type(lo) is int and type(hi) is int and start <= lo < hi <= end,
                "source report outside matched time window")
        require(isinstance(text, str) and text == " ".join(text.split())
                and 1 <= len(text.encode()) <= 1000, "invalid canonical report text")
        clocks.append((lo, hi))
        text_bytes += len(text.encode())
    require(clocks == sorted(clocks) and text_bytes <= 4096, "unordered or oversized evidence bundle")


def make_prompt(subject, reports, method):
    original = proposal_prompt({"subject": subject, "reports": reports})
    original = original.replace(
        "Use integer for an integer unit.",
        'Use integer for an integer unit. For either rule unit slot use "unspecified" '
        "when the source gives no unit.",
        1,
    )
    if method == "free":
        return original
    instructions, _, _ = original.partition("Reports:\n")
    instructions = instructions.replace(
        "Return just JSON in one of these forms:", "The typed claim uses one of these JSON forms:", 1
    )
    source = "\n".join(
        f'[{r["id"]}] {r["start_ms"]}-{r["end_ms"]} ms: {r["text"]}' for r in reports
    )
    return (
        instructions
        + "If supported, wrap the typed list and its evidence in [claim, citations]. "
          "Citations are 1 to 4 pairs [report ID, exact copied words]. "
          "Copy the words that establish the subject, values, units and conditions. "
          "If no passage supports the complete claim, return JSON null.\n"
        + "Reports:\n" + source
    )


def interpret(case, lane, method, output, binder):
    if output["status"] != "delivered":
        return {"status": output["status"]}
    text = output["text"]
    citation = None
    if method == "cited":
        try:
            parsed = generated_json(text)
        except ValueError:
            return {"status": "malformed"}
        if parsed is None:
            return {"status": "abstained"}
        if not isinstance(parsed, list) or len(parsed) != 2:
            return {"status": "malformed"}
        claim_list, citation = parsed
        if (not isinstance(citation, list) or not 1 <= len(citation) <= 4
                or any(not isinstance(pair, list) or len(pair) != 2
                       or any(not isinstance(item, str) for item in pair) for pair in citation)):
            return {"status": "malformed"}
        text = json.dumps(claim_list, ensure_ascii=False)
    claim, malformed = parse_claim(text, case["subject"])
    if malformed:
        return {"status": "malformed"}
    if claim is None:
        return {"status": "abstained"}
    row = {"status": "proposal", "claim": claim}
    if citation is not None:
        request = {"evidence": {r["id"]: r["text"] for r in case[lane]}, "citations": citation}
        raw = subprocess.run([str(binder)], input=wire(request), stdout=subprocess.PIPE,
                             check=True, timeout=5).stdout
        row["citation_binding"] = strict_decode(raw)
        row["citations"] = citation
    return row


def run(input_path, input_sha, binder, output):
    cases = read_cases(read_frozen(input_path, input_sha))
    binder_pin = digest(binder)
    output.mkdir(mode=0o700)
    index = []
    requests = []
    for case in cases:
        for lane in SOURCES:
            for method in METHODS:
                case_id = case["id"]
                raw = {"id": f"{case_id}.{lane}.{method}", "case_id": case_id,
                       "source": lane, "method": method}
                index.append(raw)
                if case[lane]:
                    requests.append({"id": raw["id"], "prompt": make_prompt(case["subject"], case[lane], method),
                                     "max_new_tokens": 160, "max_input_tokens": 1500})
    seal(output / "requests.json", wire(requests))
    predictions = inference("text", requests, output / "model")
    require([row["id"] for row in predictions] == [request["id"] for request in requests],
            "missing or reordered inference predictions")
    for row, request in zip(predictions, requests, strict=True):
        require(row["prompt_sha256"] == sha256(request["prompt"].encode()).hexdigest(),
                "returned prompt digest differs")
    by_id = {row["id"]: row for row in predictions}
    case_index = {case["id"]: case for case in cases}
    extracted = []
    for row in index:
        prediction = by_id.get(row["id"])
        if prediction is None:
            result = {"status": "evidence_unavailable"}
        else:
            result = interpret(case_index[row["case_id"]], row["source"], row["method"], prediction, binder)
        extracted.append({**row, **result})
    write_rows(output / "proposals.jsonl", extracted)
    inputs = ("requests.json", "model/predictions.jsonl", "model/receipt.json", "proposals.jsonl")
    artifacts = {name: digest(output / name) for name in inputs if (output / name).is_file()}
    seal(output / "seal.json", wire({"schema": "violet-x32-source-claim-proposals-v1",
                                     "candidate_input_sha256": input_sha,
                                     "binding_executable_sha256": binder_pin, "artifacts": artifacts}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("expected_sha256")
    parser.add_argument("citation_binder", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    run(args.input, args.expected_sha256, args.citation_binder.resolve(), args.output)


if __name__ == "__main__":
    main()
