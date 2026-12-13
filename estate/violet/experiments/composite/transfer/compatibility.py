#!/usr/bin/python3
"""Screen native public transfer packets against the frozen X16 request contract."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re

from humaneval import json_write, jsonl_write


ENTRY = re.compile(r"^Repair the behavior of `([A-Za-z_]\w*)` ")
I32_ARGUMENT = re.compile(r"(?:mut\s+)?[A-Za-z_]\w*\s*:\s*i32$")


def scalar_signature(prompt):
    entry = ENTRY.match(prompt)
    if entry is None:
        raise ValueError("HumanEvalFix packet is missing the entry declaration")
    definition = re.search(
        rf"^\s*(?:pub\s+)?fn\s+{re.escape(entry[1])}\s*\(([^)]*)\)\s*->\s*i32\s*\{{",
        prompt, re.MULTILINE,
    )
    if definition is None:
        return False
    arguments = [argument.strip() for argument in definition[1].split(",")]
    return len(arguments) == 2 and all(I32_ARGUMENT.fullmatch(value) for value in arguments)


def documentary_examples(prompt):
    """Count explicit comparable i32 example triples without deriving output from prose."""
    entry = ENTRY.match(prompt)
    docs = re.search(r"/\*(.*?)\*/", prompt, re.DOTALL)
    if entry is None or docs is None:
        return 0
    call = rf"{re.escape(entry[1])}\(\s*(-?\d+)\s*,\s*(-?\d+)\s*\)"
    examples = set()
    for a, b, result in re.findall(rf"{call}\s*(?:==|=>|=)\s*(-?\d+)\b", docs[1]):
        x, y, out = int(a), int(b), int(result)
        if -4 <= x <= 4 and -4 <= y <= 4 and -(2**31) <= out < 2**31:
            examples.add((x, y))
    return len(examples)


def public_packet(stage, manifest, row):
    stage_dir = (manifest.parent / stage).resolve(strict=True)
    path = (manifest.parent / row["packet"]).resolve(strict=True)
    if path.parent != stage_dir:
        raise ValueError("the compatibility screen reads only the public stage directory")
    data = path.read_bytes()
    if sha256(data).hexdigest() != row["packet_sha256"]:
        raise ValueError("public packet digest mismatch")
    packet = json.loads(data)
    if set(packet) != {"id", "prompt"} or packet["id"] != row["id"] or not isinstance(packet["prompt"], str):
        raise ValueError("unexpected public packet contract")
    return packet


def screen(stage, manifest, output):
    if manifest.name != stage + ".jsonl":
        raise ValueError("expected the frozen per-stage public manifest")
    rows = []
    seen = set()
    for line in manifest.read_text().splitlines():
        row = json.loads(line)
        packet = public_packet(stage, manifest, row)
        if row["id"] in seen:
            raise ValueError("unexpected duplicate public task identity")
        seen.add(row["id"])
        if stage == "swe":
            reason = "repository_diff_required"
            scalar, examples = None, None
        else:
            scalar = scalar_signature(packet["prompt"])
            examples = documentary_examples(packet["prompt"]) if scalar else None
            if not scalar:
                reason = "signature_outside_x16"
            elif examples != 4:
                reason = "missing_four_public_examples_in_x16_domain"
            else:
                # A matching signature and examples alone do not establish a typed,
                # admissible pool or preserve the benchmark's input domain.
                reason = "no_qualified_native_projection"
        rows.append({
            "id": packet["id"], "family": row["family"], "status": "abstain",
            "representable_by_frozen_x16": False, "reason": reason,
            "two_i32_inputs_and_i32_output": scalar, "documentary_example_pairs": examples,
            "packet_sha256": row["packet_sha256"],
        })
    if not rows:
        raise ValueError("screening an empty manifest does not establish transfer coverage")
    output.mkdir(parents=True)
    jsonl_write(output / "cases.jsonl", rows)
    json_write(output / "summary.json", {
        "stage": stage, "denominator": len(rows), "representable": 0,
        "abstentions": len(rows), "candidate_calls": 0,
        "reasons": dict(Counter(row["reason"] for row in rows)),
        "public_manifest_sha256": sha256(manifest.read_bytes()).hexdigest(),
        "adapter_sha256": sha256(Path(__file__).read_bytes()).hexdigest(),
    })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("humanevalfix", "swe"))
    parser.add_argument("manifest", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    screen(args.stage, args.manifest.resolve(strict=True), args.output)


if __name__ == "__main__":
    main()
