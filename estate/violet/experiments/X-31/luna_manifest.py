#!/usr/bin/env python3
"""Freeze exact, answer-free transfer prompts for isolated Luna low sessions."""

import argparse
from collections import Counter
from hashlib import sha256
import json
import os
from pathlib import Path
import re


def digest(payload):
    return sha256(payload).hexdigest()


def write(path, content):
    with path.open("xb") as stream:
        stream.write(content)
        stream.flush()
        os.fsync(stream.fileno())
    path.chmod(0o400)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("panel", choices=("publisher", "creator"))
    parser.add_argument("revision", help="immutable revision that produced the packets")
    parser.add_argument("output", type=Path)
    parser.add_argument("packets", type=Path, nargs=3)
    args = parser.parse_args()
    os.umask(0o077)
    if not re.fullmatch("[0-9a-f]{40}", args.revision):
        raise ValueError("expected the Git revision of the projection")
    roster = json.loads(Path(__file__).with_name("sources.json").read_bytes())
    sources = {row["slot"]: row["video_id"] for row in roster[args.panel]}
    expected = dict.fromkeys(sources.values(), 8)
    accepted = sources.keys() | expected.keys()
    rows = []
    ids = set()
    for packet in args.packets:
        film = [json.loads(line) for line in packet.read_bytes().splitlines()]
        for row in film:
            if (set(row) != {"id", "source_id", "prompt"}
                    or not re.fullmatch(r"[A-Za-z0-9_-]{1,100}", row["id"])
                    or row["id"] in ids or not 1 <= len(row["prompt"].encode()) <= 8192
                    or row["source_id"] not in accepted):
                raise ValueError("invalid transfer packet")
            ids.add(row["id"])
            row["source_id"] = sources.get(row["source_id"], row["source_id"])
        if len(film) != 8 or len({row["source_id"] for row in film}) != 1:
            raise ValueError("expected one film per eight-item packet")
        rows.extend(film)
    if Counter(row["source_id"] for row in rows) != expected:
        raise ValueError("expected eight distinct transfer questions per frozen source")
    args.output.mkdir(mode=0o700)
    projection = args.output.resolve() / "projection.jsonl"
    payload = "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows).encode()
    write(projection, payload)
    manifest = {
        "revision": 1, "study": "X-31", "lane": args.panel,
        "model": "gpt-6-luna", "reasoning_effort": "low", "cli_version": "codex-cli 0.167.1",
        "input_kind": "x31_transfer", "source_revision": args.revision,
        "projection_path": str(projection), "projection_sha256": digest(payload),
        "call_count": len(rows), "request_byte_limit": 8192, "response_byte_limit": 4096,
        "call_deadline_seconds": 90,
        "calls": [
            {"call_id": f"{args.panel}-{i + 1:02d}", "input_id": row["id"],
             "prompt_sha256": digest(row["prompt"].encode())}
            for i, row in enumerate(rows)
        ],
    }
    write(args.output / "manifest.json", (json.dumps(manifest, indent=2) + "\n").encode())


if __name__ == "__main__":
    main()
