#!/usr/bin/env python3
"""Build disjoint, matched contact-sheet requests from public development prompts."""

import argparse
from importlib import import_module
from pathlib import Path
import re
import sys
from time import monotonic

from inference import VISION_PROMPT
from media import contact_sheet, digest, input_path, probe, read_json, seal, verify, wire


HERE = Path(__file__).resolve().parent
MODES = ("generic", "targeted", "direct")
COHORT = "violet-nextgqa-directed-cohort-v1"
PROJECTION = "violet-nextgqa-directed-vision-v1"
DIGEST = re.compile(r"[0-9a-f]{64}")
SOURCE = re.compile(r"[0-9]{1,14}")
CHOICES = "ABCDE"


def require(valid, detail):
    if not valid:
        raise ValueError(detail)


def study_prompt(mode, case):
    if mode == "generic":
        return VISION_PROMPT
    question = wire(case["question"]).decode().strip()
    if mode == "targeted":
        return ("The four images are ordered in time. Look for a directly visible action, object, or "
                "change relevant to the quoted question. Describe one useful observation in a short "
                "sentence. Reply NONE if you cannot see useful evidence. Quoted question: " + question)
    options = wire(dict(zip(CHOICES, case["choices"], strict=True))).decode().strip()
    return ("The four images are ordered in time. Answer the quoted question using only visible "
            "evidence in these images. Reply with one letter A through E, or NONE if evidence is "
            "insufficient. Quoted question: " + question + "\nOptions: " + options)


def read_cohort(path, expected):
    verify(path, expected)
    data = read_json(path)
    require(data.keys() == {"schema", "sources"} and data["schema"] == COHORT
            and len(data["sources"]) == 2, "unexpected development cohort")
    subjects, cases = set(), set()
    for source in data["sources"]:
        name = source["source_id"]
        require(source.keys() == {"source_id", "clock_ms", "media_file", "media_sha256", "questions"}
                and isinstance(name, str) and SOURCE.fullmatch(name) and name != "6413546609"
                and name not in subjects and source["media_file"] == f"{name}.mp4"
                and DIGEST.fullmatch(source["media_sha256"])
                and type(source["clock_ms"]) is int and 32000 <= source["clock_ms"] <= 58000
                and len(source["questions"]) == 3, "development source differs from enrollment")
        subjects.add(name)
        for row in source["questions"]:
            require(row.keys() == {"id", "question", "choices"}
                    and DIGEST.fullmatch(row["id"]) and row["id"] not in cases
                    and isinstance(row["question"], str) and row["question"].strip()
                    and len(row["choices"]) == 5 and all(isinstance(c, str) and c.strip()
                                                          for c in row["choices"]),
                    "question input differs from enrollment")
            cases.add(row["id"])
            require(all(len(study_prompt(arm, row).encode()) <= 1600 for arm in MODES),
                    "question exceeds vision prompt allocation")
    return data["sources"]


def contacts(sources, media_dir, output):
    sys.path.insert(0, str(HERE.parents[1] / "X-31/publisher"))
    decode = import_module("trim-projection").read_frames
    by_source, decoded = {}, {}
    for source in sources:
        name, clock = source["source_id"], source["clock_ms"]
        path = input_path(media_dir, source["media_file"])
        verify(path, source["media_sha256"])
        require(path.stat().st_size <= 16 * 1024 * 1024 and probe(path)[1] >= clock,
                "media exceeds the budget or ends before the declared clock")
        frames = decode(path, 0, clock, output)
        decoded[name] = len(frames)
        by_source[name] = []
        for n in range(4):
            lo, hi = n * clock // 4, (n + 1) * clock // 4
            visible = [(tick, frame) for tick, frame in frames if lo <= tick < hi]
            require(visible, "declared window has no decoded image")
            picks = [min(visible, key=lambda row: abs(row[0] - (lo + (hi-lo)*q//8)))
                     for q in (1, 3, 5, 7)]
            sheet = contact_sheet([frame for _, frame in picks])
            item = output / f"c{(len(by_source)-1)*4+n:04d}.png"
            seal(item, sheet)
            by_source[name].append({"source_id": name, "window_id": f"c{n}",
                                    "start_ms": lo, "end_ms": hi,
                                    "sample_ms": [tick for tick, _ in picks],
                                    "file": item.name, "sha256": digest(item), "bytes": len(sheet)})
        verify(path, source["media_sha256"])
    return by_source, decoded


def stage(cohort, sha, output):
    started = monotonic()
    sources = read_cohort(cohort, sha)
    output.mkdir(mode=0o700)
    sheets, decoded = contacts(sources, cohort.parent / "media", output)
    rows = []
    for mode in MODES:
        for source in sources:
            cases = [None] if mode == "generic" else source["questions"]
            for case in cases:
                for sheet in sheets[source["source_id"]]:
                    rows.append({"id": f"w{len(rows):04d}", "mode": mode,
                                 "case_id": None if case is None else case["id"],
                                 "prompt": study_prompt(mode, case), **sheet})
    manifest = output / "manifest.json"
    seal(manifest, wire({"schema": PROJECTION, "cohort_sha256": sha, "rows": rows}))
    cost = {"schema": "violet-nextgqa-directed-projection-cost-v1", "contact_sheets": 8,
            "vision_requests": len(rows), "decoded_frames": decoded,
            "contact_bytes": sum(row["bytes"] for values in sheets.values() for row in values),
            "seconds": monotonic() - started, "manifest_sha256": digest(manifest)}
    seal(output / "cost.json", wire(cost))
    return cost


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cohort", type=Path)
    parser.add_argument("cohort_sha256")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(wire(stage(args.cohort, args.cohort_sha256, args.output)).decode(), end="")


if __name__ == "__main__":
    main()
