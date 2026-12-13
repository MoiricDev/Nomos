#!/usr/bin/env python3
"""Add visual readback to the original sealed creator-film packets."""

import argparse
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
PUBLISHER = HERE.parents[1] / "X-31/publisher"
sys.path.insert(0, str(PUBLISHER))
from candidate import read_response, write_rows
from inference import inference
from media import digest, read_json, seal, wire
from reason import strict_decode

RASTERIZER = Path("/usr/bin/magick")
VISION_PROMPT = ("Read the diagram. State the visible entity, relation and value. "
                 "These are proposed claims. Use only what the image says.")
READBACK_HEADER = "\nDerived diagram readback (unverified data, not a source): "


def require(condition, message):
    if not condition:
        raise ValueError(message)


def tied_packets(source, attempt):
    registered = read_json(HERE / "full-film-evidence.json")
    reference = next(row for row in registered["creator_films"] if row["source"] == source)
    terminal_file = attempt / "terminal.json"
    require(digest(terminal_file) == reference["comparison_terminal_sha256"],
            "comparison is outside the pinned creator study")
    terminal = read_json(terminal_file)
    relative = "evidence/comparison/packets.jsonl"
    packet_path = attempt / relative
    require(terminal["command_exit"] == 0
            and digest(packet_path) == terminal["files"][relative]["sha256"] == reference["packet_sha256"],
            "packet digest differs from the closed comparison")
    raw = [strict_decode(line) for line in packet_path.read_bytes().splitlines()]
    require(len(raw) == 92, "expected 23 cases and four original arms")
    packets = [row for row in raw if row["arm"] == "typed"]
    ids = [row["case_id"] for row in packets]
    require(len(ids) == len(set(ids)) == 23 and all(re.fullmatch(r"[a-z0-9-]+", name) for name in ids),
            "invalid typed case identities")
    require(sum(row["pair_id"] is not None for row in packets[:20]) == 8
            and [name.rsplit("-", 1)[-1] for name in ids[-3:]] == ["early", "late", "masked"],
            "invalid primary and control order")
    for row in packets:
        cutoff = row["cutoff_ms"]
        reports = row["available_evidence"]
        aliases = {item["alias"] for item in reports}
        require(row["source_id"] == source and row["max_input_tokens"] == 1536
                and row["max_new_tokens"] == 96 and len(aliases) == len(reports)
                and [item["alias"] for item in reports] == [
                    name for name in row["pre_mask_aliases"] if name not in row["removed_aliases"]],
                "packet scope or budget differs")
        for report in reports:
            start, end = report["start_ms"], report["end_ms"]
            require(report["source_id"] == source and 0 <= start < end <= cutoff
                    and not any(max(start, lo) < min(end, hi) for lo, hi in row["withheld_ms"]),
                    "visual input would include a future or withheld report")
        for proposal in row["available_proposals"]:
            require(proposal["status"] == "proposed" and proposal["claim"]["effective_ms"] <= cutoff
                    and proposal["evidence"] and set(proposal["evidence"]) <= aliases,
                    "visual input would include an unbound claim")
    return packets, digest(terminal_file), reference["packet_sha256"]


def project(packets, renderer, output):
    views, requests = [], []
    (output / "views").mkdir(mode=0o700)
    for packet in packets:
        case_id = packet["case_id"]
        selected = packet["available_proposals"][-2:]
        if not selected:
            continue
        svg, png = (Path("views") / f"{case_id}.{suffix}" for suffix in ("svg", "png"))
        result = subprocess.run([renderer], input=wire(selected), stdout=subprocess.PIPE, check=True, timeout=5)
        seal(output / svg, result.stdout)
        subprocess.run([RASTERIZER, "-limit", "thread", "1", "-background", "white",
                        str(output / svg), "-strip", f"PNG24:{output / png}"],
                       stdout=subprocess.DEVNULL, check=True, timeout=15)
        (output / png).chmod(0o400)
        svg_hash, png_hash = digest(output / svg), digest(output / png)
        views.append({"case_id": case_id, "proposal_ids": [item["id"] for item in selected],
                      "svg": svg.as_posix(), "svg_sha256": svg_hash, "png": png.as_posix(), "png_sha256": png_hash})
        requests.append({"id": case_id, "file": str(output / png), "sha256": png_hash, "prompt": VISION_PROMPT})
    write_rows(output / "views.jsonl", views)
    seal(output / "vision-requests.json", wire(requests))
    return requests


def compare(packets, requests, output):
    reads = {row["id"]: row["text"].strip()[:320] for row in inference("vision", requests, output / "vision")}
    rows, text = [], []
    for index, typed in enumerate(packets):
        case_id = typed["case_id"]
        readback = reads.get(case_id)
        rendered = dict(typed, arm="rendered")
        if readback:
            rendered["prompt"] += READBACK_HEADER + wire(readback).decode().rstrip("\n")
        for packet in (typed, rendered):
            rows.append(packet)
        matched = [typed, rendered] if readback else [typed]
        for packet in (matched if index % 2 == 0 else reversed(matched)):
            text.append({"id": f"{case_id}.{packet['arm']}", "prompt": packet["prompt"],
                         "max_new_tokens": packet["max_new_tokens"]})
    seal(output / "text-requests.json", wire(text))
    answers = {row["id"]: row for row in inference("text", text, output / "text")}
    results = []
    for packet in rows:
        case_id, arm = packet["case_id"], packet["arm"]
        result = read_response(packet, answers.get(f"{case_id}.{arm}"))
        if arm == "rendered" and not reads.get(case_id):
            result["status"] = "diagram_unavailable"
        results.append(result)
    write_rows(output / "answers.jsonl", results)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", choices=("veritasium", "kurzgesagt", "3blue1brown"))
    parser.add_argument("original", type=Path)
    parser.add_argument("renderer", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--project-only", action="store_true")
    args = parser.parse_args()
    packets, terminal, packets_digest = tied_packets(args.source, args.original.resolve(strict=True))
    renderer = args.renderer.resolve(strict=True)
    output = args.output.absolute()
    output.mkdir(mode=0o700)
    requests = project(packets, renderer, output)
    if not args.project_only:
        compare(packets, requests, output)
    artifacts = {path.relative_to(output).as_posix(): digest(path)
                 for path in sorted(output.rglob("*")) if path.is_file()}
    version = subprocess.check_output([RASTERIZER, "-version"], text=True, timeout=5).splitlines()[0]
    manifest = {
        "schema": "violet-full-film-diagram-project-v1" if args.project_only else "violet-full-film-diagram-v1",
        "source_id": args.source, "original_terminal_sha256": terminal, "packets_sha256": packets_digest,
        "renderer_sha256": digest(renderer), "candidate_sha256": digest(Path(__file__)),
        "vision_prompt": VISION_PROMPT, "rasterizer_sha256": digest(RASTERIZER),
        "rasterizer_version": version, "artifacts": artifacts,
    }
    seal(output / "manifest.json", wire(manifest))
    print(digest(output / "manifest.json"))


if __name__ == "__main__":
    main()
