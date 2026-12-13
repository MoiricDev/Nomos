#!/usr/bin/env python3
"""Check the SVG and raster against the closed, answer-free film packets."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess
import tempfile
from time import monotonic_ns
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
MAGICK = Path("/usr/bin/magick")
SVG = "{http://www.w3.org/2000/svg}"
PNG = b"\x89PNG\r\n\x1a\n"


def checked(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def jsonl(path):
    return [json.loads(line) for line in path.read_bytes().splitlines()]


def expected_labels(proposals):
    labels = ["Proposed claims"]
    for proposal in proposals:
        item = proposal["claim"]
        columns = [
            ("Entity", item["entity"]),
            ("Relation", item["predicate"]),
            ("Value", item["value"]),
            ("Scope/time", f"{item['scope']} · {item['effective_ms']} ms"),
            ("Report", ", ".join(proposal["evidence"])),
        ]
        for label, value in columns:
            labels.append(label)
            labels.extend(value[i:i + 44] for i in range(0, len(value), 44))
    return labels


def audit(args):
    registrations = json.loads((HERE / "full-film-evidence.json").read_bytes())["creator_films"]
    registered = next(row for row in registrations if row["source"] == args.source)
    original = args.original
    terminal = original / "terminal.json"
    packets_path = original / "evidence/comparison/packets.jsonl"
    checked(digest(terminal) == registered["comparison_terminal_sha256"]
            and digest(packets_path) == registered["packet_sha256"], "unregistered comparison inputs")
    paths = args.output
    manifest = json.loads((paths / "manifest.json").read_bytes())
    checked(manifest["source_id"] == args.source
            and manifest["original_terminal_sha256"] == digest(terminal)
            and manifest["packets_sha256"] == digest(packets_path)
            and manifest["renderer_sha256"] == digest(args.renderer)
            and manifest["rasterizer_sha256"] == digest(MAGICK), "diagram manifest differs from audit pins")
    typed = [p for p in jsonl(packets_path) if p["arm"] == "typed"]
    views = jsonl(paths / "views.jsonl")
    checked(len(typed) == len(views) == 23, "unexpected packet or diagram denominator")
    verified = []
    render_ns = raster_ns = 0
    with tempfile.TemporaryDirectory(prefix="raster-replay-", dir=args.scratch) as tmp:
        raster = Path(tmp) / "replay.png"
        for packet, view in zip(typed, views, strict=True):
            cid = packet["case_id"]
            checked(re.fullmatch(r"[a-z0-9-]+", cid) and cid == view["case_id"], "case mismatch")
            svg_path, png_path = (f"views/{cid}.{ext}" for ext in ("svg", "png"))
            checked(view["svg"] == svg_path and view["png"] == png_path, "unstable artifact name")
            selected = packet["available_proposals"][-2:]
            checked(view["proposal_ids"] == [p["id"] for p in selected], "different diagram proposals")
            visible = {row["alias"]: row for row in packet["available_evidence"]}
            for proposal in selected:
                claim = proposal["claim"]
                checked(claim["effective_ms"] <= packet["cutoff_ms"] and proposal["evidence"],
                        "future or unattributed proposal")
                for alias in proposal["evidence"]:
                    cited = visible[alias]
                    checked(cited["source_id"] == args.source
                            and 0 <= cited["start_ms"] < cited["end_ms"] <= packet["cutoff_ms"]
                            and all(cited["end_ms"] <= lo or hi <= cited["start_ms"]
                                    for lo, hi in packet["withheld_ms"]), "withheld or future diagram evidence")
            svg, png = paths / svg_path, paths / png_path
            parsed = ElementTree.parse(svg).getroot()
            checked(all(node.tag in {SVG + tag for tag in ("svg", "rect", "g", "text")}
                        for node in parsed.iter()), "unexpected SVG markup")
            checked([node.text for node in parsed.iter(SVG + "text")] == expected_labels(selected),
                    "rendered text differs from literal packet values")
            header = png.read_bytes()[:24]
            checked(header[:16] == PNG + b"\x00\x00\x00\x0dIHDR", "unexpected raster header")
            dimensions = struct.unpack(">II", header[16:])
            checked(dimensions == (int(parsed.get("width")), int(parsed.get("height")))
                    and dimensions[0] == 512 and 1 <= dimensions[1] <= 512, "image dimensions differ")
            checked(digest(svg) == view["svg_sha256"] == manifest["artifacts"][svg_path]
                    and digest(png) == view["png_sha256"] == manifest["artifacts"][png_path],
                    "diagram file hash differs")
            start = monotonic_ns()
            replay = subprocess.check_output([args.renderer], input=json.dumps(selected).encode(), timeout=5)
            render_ns += monotonic_ns() - start
            checked(replay == svg.read_bytes(), "fresh Rust render differs")
            start = monotonic_ns()
            subprocess.run([MAGICK, "-limit", "thread", "1", "-background", "white",
                            str(svg), "-strip", f"PNG24:{raster}"], check=True, timeout=15)
            raster_ns += monotonic_ns() - start
            checked(raster.read_bytes() == png.read_bytes(), "fresh raster differs")
            verified.append({"case_id": cid, "cutoff_ms": packet["cutoff_ms"],
                             "proposal_ids": view["proposal_ids"],
                             "svg_sha256": digest(svg), "png_sha256": digest(png)})
    return {"schema": "violet-full-film-render-audit-v1", "source_id": args.source,
            "candidate_manifest_sha256": digest(paths / "manifest.json"),
            "original_terminal_sha256": digest(terminal), "input_packets_sha256": digest(packets_path),
            "audit_sha256": digest(Path(__file__)), "diagram_count": len(verified),
            "all_rasters_reproduced": True, "replay_render_ns": render_ns, "replay_raster_ns": raster_ns,
            "diagrams": verified}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source")
    parser.add_argument("original", type=Path)
    parser.add_argument("renderer", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("scratch", type=Path)
    parser.add_argument("receipt", type=Path)
    args = parser.parse_args()
    result = audit(args)
    with args.receipt.open("x") as file:
        json.dump(result, file, indent=2, sort_keys=True)
        file.write("\n")


if __name__ == "__main__":
    main()
