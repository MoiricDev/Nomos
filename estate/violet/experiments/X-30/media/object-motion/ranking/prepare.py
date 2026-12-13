"""Freeze the detector's raw category boxes for an isolated ranker."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re


def pinned(path, expected, limit):
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    if len(raw) > limit or sha256(raw).hexdigest() != expected:
        raise ValueError(f"commitment differs from the source: {path}")
    return raw


def prepare(source, manifest_pin, detector, receipt_pin, output):
    binding = json.loads(pinned(source / "manifest.json", manifest_pin, 64 * 1024))
    receipt = json.loads(pinned(detector / "receipt.json", receipt_pin, 2 * 1024**2))
    if (binding["schema"] != "violet-referring-expression-input-v1"
            or receipt["schema"] != "violet-referring-expression-inference-v1"
            or receipt["status"] != "passed" or receipt["manifest_sha256"] != manifest_pin):
        raise ValueError("the input and detector receipt must describe the same finished dispatch")
    detector_pin = receipt["lane"]["prediction_sha256"]
    raw = pinned(detector / "predictions.jsonl", detector_pin, 2 * 1024**2)
    rank_inputs = []
    for case, line in zip(binding["cases"], raw.splitlines(), strict=True):
        result = json.loads(line)
        if result["id"] != case["id"] or result["image_sha256"] != case["image_sha256"]:
            raise ValueError("image identity differs from the frozen detector input")
        selections = {p["id"]: p["detections"] for p in result["predictions"]}
        texts = {p["id"]: p["text"] for p in case["prompts"]}
        if len(selections) != 3 or selections.keys() != texts.keys():
            raise ValueError("prompt identities differ from the frozen detector input")
        [category] = [op for op, text in texts.items() if len(text.split()) <= 2]
        shortlisted = [det["box_ppm"] for det in selections[category]]
        if len(shortlisted) > 5 or len({tuple(box) for box in shortlisted}) != len(shortlisted):
            raise ValueError("category proposal count or identity differs")
        if re.fullmatch(r"case-[0-9]{3}", case["id"]) is None:
            raise ValueError("invalid input image ID")
        rank_inputs.append(case | {"boxes_ppm": shortlisted})
    if len(rank_inputs) != receipt["lane"]["count"]:
        raise ValueError("missing detector predictions")
    for case in rank_inputs:
        pinned(source / (case["id"] + ".jpg"), case["image_sha256"], 3 * 1024**2)
    output.mkdir(mode=0o700)
    for case in rank_inputs:
        name = case["id"] + ".jpg"
        os.link(source / name, output / name, follow_symlinks=False)
    raw = (json.dumps({"schema": "violet-referring-rank-input-v1", "cases": rank_inputs},
                      sort_keys=True, separators=(",", ":")) + "\n").encode()
    rank_manifest = output / "manifest.json"
    with rank_manifest.open("xb") as stream:
        stream.write(raw)
    rank_manifest.chmod(0o400)
    output.chmod(0o500)
    return {"manifest_sha256": sha256(raw).hexdigest(), "detector_candidates_sha256": detector_pin,
            "cases": len(rank_inputs), "boxes": sum(len(row["boxes_ppm"]) for row in rank_inputs)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("manifest_sha256")
    parser.add_argument("detector", type=Path)
    parser.add_argument("receipt_sha256")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(json.dumps(prepare(args.source, args.manifest_sha256, args.detector, args.receipt_sha256, args.output),
                     sort_keys=True))
