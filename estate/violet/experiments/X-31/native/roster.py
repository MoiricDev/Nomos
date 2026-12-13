#!/usr/bin/env python3
"""Build the answer-free X-31 selection from pinned official validation inputs."""

import argparse
import csv
from hashlib import sha256
import json
from pathlib import Path
import re
import zipfile


PINS = {
    "cut_frame_mapping_valid.json": "3cd9ae2d56f28ba70fa80ccca04aca6481ebab1bf1099f3aabe92afad89a67f7",
    "mc_question_valid_annotations.zip": "3f3ebb388b042e35d5c07fa6e2404d78feb63e4e477740948fc92dfc83c480ad",
    "mc_question_valid_id_list.csv": "7670290c80fc227ba965c3791457eeadab661049ebc2fa550f261b1dfdb68fb6",
}
DOMAIN = "X-31 Perception Test valid v1"
N_DEV = 16
N_HELD = 64


def rank(kind, *parts):
    return sha256("\0".join([DOMAIN, kind, *map(str, parts)]).encode()).digest()


def encode(value):
    return (json.dumps(value, indent=2, sort_keys=True, ensure_ascii=False, allow_nan=False) + "\n").encode()


def freeze(source):
    for name, pin in PINS.items():
        if sha256((source / name).read_bytes()).hexdigest() != pin:
            raise ValueError(f"changed official input {name}")
    with (source / "mc_question_valid_id_list.csv").open(newline="") as handle:
        [challenge] = list(csv.reader(handle))
    with zipfile.ZipFile(source / "mc_question_valid_annotations.zip") as archive:
        if archive.namelist() != ["mc_question_valid.json"]:
            raise ValueError("unexpected label archive membership")
        annot = json.loads(archive.read("mc_question_valid.json"))
    cuts = json.loads((source / "cut_frame_mapping_valid.json").read_bytes())
    if len(challenge) != len(set(challenge)) or set(challenge) != set(annot) or not annot.keys() <= cuts.keys():
        raise ValueError("official validation sources do not agree")
    rows = []
    for index, source_id in enumerate(sorted(challenge, key=lambda item: (rank("source", item), item))[:N_DEV + N_HELD]):
        source_row = annot[source_id]
        meta = source_row["metadata"]
        questions = source_row["mc_question"]
        if (not re.fullmatch(r"video_\d+", source_id) or meta["split"] != "valid" or meta["video_id"] != source_id
                or [question["id"] for question in questions] != list(range(len(questions)))):
            raise ValueError(f"inconsistent validation record for {source_id}")
        item = min(questions, key=lambda q: (rank("question", source_id, q["id"]), q["id"]))
        if len(item["options"]) != 3 or not all(isinstance(value, str) for value in item["options"]):
            raise ValueError(f"invalid ordered options for {source_id}")
        cut = cuts[source_id]
        if type(cut) is not int or not (cut == -1 or 0 < cut <= meta["num_frames"]):
            raise ValueError(f"invalid official frame cutoff for {source_id}")
        rows.append({"split": "development" if index < N_DEV else "held", "source_id": source_id,
                     "question_id": item["id"], "question": item["question"], "options": item["options"],
                     "cut_frame": cut, "num_frames": meta["num_frames"], "frame_rate": meta["frame_rate"]})
    if len(rows) != N_DEV + N_HELD:
        raise ValueError("insufficient eligible videos")
    return {"scheme": DOMAIN, "official_sha256": PINS, "eligible_sources": len(challenge), "rows": rows}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("official", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with args.output.open("xb") as handle:
        handle.write(encode(freeze(args.official)))
    args.output.chmod(0o400)


if __name__ == "__main__":
    main()
