#!/usr/bin/env python3
"""Stage matched contact sheets and attach frozen vision reports on one development clip."""

import argparse
from importlib import import_module
import json
from pathlib import Path
import sys
from time import monotonic

from inference import VISION_PROMPT, check_prediction, inference
from media import (contact_sheet, digest, input_path, probe, read_json, read_projection,
                   seal, source_manifest, verify, wire)


HERE = Path(__file__).resolve().parent
SOURCE = "nextgqa-6413546609"
MEDIA_SHA256 = "04a8a40fca7b7aee55b84324e3c4bcfbf84ce2dc7a154b87e95e1412cfb72a6b"
CLOCK_MS = 47000
CONTACT_SCHEMA = "violet-nextgqa-temporal-contact-v1"
REPORT_SCHEMA = "violet-nextgqa-temporal-report-packet-v1"
SOURCE_IDENTITY = {"source_id": SOURCE, "source_media_sha256": MEDIA_SHA256,
                   "source_clock_ms": CLOCK_MS}
COARSE = ((0, 30000), (30000, CLOCK_MS))
MULTISCALE = tuple(sorted({(start, min(start + width, CLOCK_MS))
                           for width in (4000, 16000) for start in range(0, CLOCK_MS, width)}))
ROSTER = [(arm, lo, hi) for arm, intervals in (("coarse", COARSE), ("multiscale", MULTISCALE))
          for lo, hi in intervals]


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def stage(source_path, original_projection, output):
    started = monotonic()
    document, source = source_manifest(source_path, intake=True)
    require((document["id"], document["media_sha256"]) == (SOURCE, MEDIA_SHA256), "wrong source")
    require(probe(source)[1] >= CLOCK_MS, "source is shorter than the declared clock")
    original = read_projection(original_projection)
    require((original["episode"], original["media_sha256"], original["duration_ms"])
            == (SOURCE, MEDIA_SHA256, CLOCK_MS), "original projection differs from frozen source")
    require(all(row["status"] == "ready" for row in original["windows"]), "prior contact was unavailable")
    sys.path.insert(0, str(HERE.parents[1] / "X-31/publisher"))
    decode = import_module("trim-projection").read_frames
    output.mkdir(mode=0o700)
    frames = decode(source, 0, CLOCK_MS, output)
    rows = []
    for index, (arm, lo, hi) in enumerate(ROSTER):
        name = f"w{index:04d}"
        path = output / f"{name}.png"
        visible = [(stamp, frame) for stamp, frame in frames if lo <= stamp < hi]
        require(visible, f"no frame covers {name}")
        selected = [min(visible, key=lambda row: abs(row[0] - (lo + (hi-lo)*n//8)))
                    for n in (1, 3, 5, 7)]
        sheet = contact_sheet([frame for _, frame in selected])
        seal(path, sheet)
        rows.append({"id": name, "arm": arm, "start_ms": lo, "end_ms": hi,
                     "sample_ms": [stamp for stamp, _ in selected],
                     "file": path.name, "sha256": digest(path), "bytes": len(sheet)})
    verify(source, MEDIA_SHA256)
    manifest = {"schema": CONTACT_SCHEMA, **SOURCE_IDENTITY, "rows": rows, "prompt": VISION_PROMPT}
    seal(output / "manifest.json", wire(manifest))
    counts = {"media_sha256": MEDIA_SHA256, "manifest_sha256": digest(output / "manifest.json"),
              "seconds": monotonic() - started, "decoded_frames": len(frames),
              "contact_count": len(rows), "contact_bytes": sum(row["bytes"] for row in rows),
              "coarse_contacts_identical_to_legacy":
                  sum(row["sha256"] == prior["contact"]["sha256"]
                      for row, prior in zip(rows[:len(COARSE)], original["windows"], strict=True))}
    seal(output / "cost.json", wire(counts))
    return counts


def projection(path):
    manifest = read_json(path / "manifest.json")
    require(manifest["schema"] == CONTACT_SCHEMA
            and all(manifest.get(key) == value for key, value in SOURCE_IDENTITY.items())
            and manifest["prompt"] == VISION_PROMPT, "contact identity differs")
    rows = manifest["rows"]
    require([(row["arm"], row["start_ms"], row["end_ms"]) for row in rows] == ROSTER,
            "contact schedule differs")
    for i, row in enumerate(rows):
        name = f"w{i:04d}"
        require(row["id"] == name and row["file"] == f"{name}.png", "contact name differs")
        file = input_path(path, row["file"])
        verify(file, row["sha256"])
        require(file.stat().st_size == row["bytes"] and len(row["sample_ms"]) == 4
                and all(row["start_ms"] <= tick < row["end_ms"] for tick in row["sample_ms"]),
                "contact is outside the frozen interval")
    return rows


def requests(path, rows):
    return [{"id": row["id"], "sha256": row["sha256"], "prompt": VISION_PROMPT,
             "file": str(input_path(path, row["file"]))} for row in rows]


def attach(contacts, vision, original_projection, observations, output):
    rows = projection(contacts)
    original = read_projection(original_projection)
    observed = read_json(observations)
    require((original["episode"], original["media_sha256"], original["duration_ms"])
            == (SOURCE, MEDIA_SHA256, CLOCK_MS)
            and observed["episode"] == SOURCE and observed["intake_only"] is True
            and observed["projection_sha256"] == digest(original_projection / "manifest.json"),
            "speech observations differ from frozen source")
    receipt = read_json(vision / "receipt.json")
    if receipt.get("schema") == "x30-nextgqa-temporal-vision-receipt-v1":
        require(receipt.get("experiment") == "x30-nextgqa-temporal-v1"
                and receipt.get("projection_sha256") == digest(contacts / "manifest.json"),
                "GPU observation belongs to a different experiment or projection")
    else:
        require(receipt.get("mode") == "vision", "unexpected observation receipt")
    predictions_path = vision / "predictions.jsonl"
    verify(predictions_path, receipt["predictions_sha256"])
    predictions = [json.loads(line) for line in predictions_path.read_bytes().splitlines()]
    check_prediction(requests(contacts, rows), predictions, "vision")
    require(receipt["requested"] == receipt["admitted"] == len(rows)
            and len(predictions) == len(rows) and all(row["text"].strip() for row in predictions),
            "one or more scheduled vision reports were unavailable")
    text = {row["id"]: row["text"].strip() for row in predictions}
    shared_speech = []
    for window in original["windows"]:
        current = observed["windows"][window["id"]]
        clips = {(item["start_ms"], item["end_ms"], item["sha256"]) for item in window["audio"]}
        for item in current["speech_segments"]:
            require((item["start_ms"], item["end_ms"], item["sha256"]) in clips,
                    "speech report differs from projected audio")
            if item["text"].strip():
                shared_speech.append({"alias": f"S{len(shared_speech)+1}", "source_id": SOURCE,
                                      "start_ms": item["start_ms"], "end_ms": item["end_ms"],
                                      "modality": "speech", "text": item["text"].strip()})
    arms = {arm: list(shared_speech) for arm in ("coarse", "multiscale")}
    for row in rows:
        arms[row["arm"]].append({"alias": f"V{row['id'][1:]}", "source_id": SOURCE,
                                 "start_ms": row["start_ms"], "end_ms": row["end_ms"],
                                 "modality": "vision", "text": text[row["id"]]})
    seal(output, wire({"schema": REPORT_SCHEMA, **SOURCE_IDENTITY, "arms": arms}))
    return {"report_sha256": digest(output), "vision_receipt_sha256": digest(vision / "receipt.json"),
            "speech_observations_sha256": digest(observations),
            "reports": {arm: len(items) for arm, items in arms.items()}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    operations = parser.add_subparsers(dest="operation", required=True)
    operations_to_paths = {
        "stage": ("source", "original_projection", "output"),
        "observe-cpu": ("contacts", "output"),
        "attach": ("contacts", "vision", "original_projection", "observations", "output"),
    }
    for name, paths in operations_to_paths.items():
        operation = operations.add_parser(name)
        for path in paths:
            operation.add_argument(path, type=Path)
    args = parser.parse_args()
    if args.operation == "stage":
        result = stage(args.source, args.original_projection, args.output)
    elif args.operation == "observe-cpu":
        rows = projection(args.contacts)
        observed = inference("vision", requests(args.contacts, rows), args.output)
        require(len(observed) == len(rows), "incomplete CPU observation")
        result = {"reports": len(observed), "receipt_sha256": digest(args.output / "receipt.json")}
    else:
        result = attach(args.contacts, args.vision, args.original_projection, args.observations, args.output)
    print(wire(result).decode(), end="")


if __name__ == "__main__":
    main()
