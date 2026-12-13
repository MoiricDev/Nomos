#!/usr/bin/env python3
"""Measure simple colored objects from fixture pixels and pass trusted bindings through Rust."""

import argparse
from collections import Counter
from pathlib import Path
import subprocess
import sys

from media import HEIGHT, WIDTH, digest, input_path, read_projection, seal, wire
from reason import journal_call

VERIFIER = "rgb-components-v1"
MIN_PIXELS = 120
COLORS = ("red", "green", "blue")


def primary(pixel):
    strongest, second, _ = sorted(pixel, reverse=True)
    if strongest >= 80 and second <= strongest * 0.45:
        return COLORS[pixel.index(strongest)]
    return None


def frames(path):
    width, height = WIDTH * 2, HEIGHT * 2
    data = subprocess.check_output(["ffmpeg", "-nostdin", "-v", "error", "-i", str(path),
                                    "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
                                   timeout=30)
    if len(data) != width * height * 3:
        raise ValueError("contact image dimensions are invalid")
    for start_y, start_x in ((0, 0), (0, WIDTH), (HEIGHT, 0), (HEIGHT, WIDTH)):
        yield (data[((y*width+x)*3):((y*width+x)*3+3)]
               for y in range(start_y, start_y+HEIGHT) for x in range(start_x, start_x+WIDTH))


def positions(pixels):
    regions = {"left": Counter(), "right": Counter()}
    for index, pixel in enumerate(pixels):
        color = primary(pixel)
        if color:
            region = "left" if (index % WIDTH) < WIDTH/2 else "right"
            regions[region][color] += 1
    return {region: next((color for color, n in counts.most_common()
                          if n >= MIN_PIXELS and n >= sum(counts.values())*0.95), None)
            for region, counts in regions.items()}


def validate(projection, output, journal, world, db):
    document = read_projection(projection)
    if not document["synthetic"]:
        raise ValueError("calibration verifier is only authorized on the known simple-color fixture")
    active, measured, queries = {}, [], []
    for row in document["windows"]:
        if row["status"] != "ready":
            raise ValueError("calibration requires complete contacts")
        start, end = row["start_ms"], row["end_ms"]
        contact = input_path(projection / row["id"], row["contact"]["file"])
        per_frame = list(map(positions, frames(contact)))
        color_by_side = {side: next(iter(choice)) for side in ("left", "right")
                         if len(choice := {r[side] for r in per_frame}) == 1 and None not in choice}
        observations = {"modality": "rgb_threshold",
                        "text": wire({"colors_by_frame": per_frame,
                                      "sample_ms": row["contact"]["sample_ms"],
                                      "contact_sha256": digest(contact)}).decode().strip()}
        changed = [(side, color) for side, color in color_by_side.items()
                   if side not in active or active[side][0] != color]
        admitted, = journal_call("ingest", journal, world, db, [
            {"source": document["episode"], "start_ms": start, "end_ms": end, "observations": [observations],
             "proposals": [{"entity": side, "predicate": "color", "value": color, "scope": "observed",
                            "evidence": [0]} for side, color in changed]}])
        for (side, color), proposal in zip(changed, admitted["proposals"], strict=True):
            review = f'{proposal["id"]}.review'
            journal_call("append", journal, world, db, [
                {"id": review, "observed_ms": end, "data": {
                    "kind": "review", "proposal": proposal["id"], "verifier": VERIFIER, "accepted": True,
                    "evidence": [admitted["observations"][0]["id"]],
                    "supersedes": active[side][1] if side in active else None,
                }}])
            active[side] = (color, review)
        measured.append({"window": row["id"], "start_ms": start, "end_ms": end, "frames": per_frame,
                         "contact": digest(contact), "accepted_changes": dict(changed)})
        queries.extend({"entity": side, "predicate": "color", "scope": "observed", "at_ms": stamp,
                        "max_bytes": 4096} for side in ("left", "right") for stamp in (start, end))
    answers = journal_call("query", journal, world, db, queries)
    result = {"fixture": document["media_sha256"], "measurements": measured,
              "views": [{"query": query, "answer": answer} for query, answer in zip(queries, answers, strict=True)]}
    seal(output, wire(result))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("projection", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--journal", type=Path, required=True)
    parser.add_argument("--world", type=Path, required=True)
    parser.add_argument("--db", type=Path, required=True)
    args = parser.parse_args()
    try:
        result = validate(args.projection, args.output, args.journal, args.world, args.db)
        sys.stdout.buffer.write(wire(result["measurements"]))
    except (OSError, ValueError) as error:
        parser.exit(1, str(error) + "\n")


if __name__ == "__main__":
    main()
