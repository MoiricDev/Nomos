#!/usr/bin/env python3
"""Project verified public releases into disjoint candidate and grader directories."""

import argparse
import hashlib
import json
import sys
import tarfile
from pathlib import Path

import pyarrow.parquet as parquet


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def stage(raw, output):
    for entry in Path(__file__).with_name("sources.tsv").read_text().splitlines():
        filename, expected, _ = entry.split("\t")
        if digest(raw / filename) != expected:
            raise ValueError(f"checksum mismatch: {filename}")

    output.mkdir(mode=0o700)
    candidate = output / "candidate"
    grader = output / "grader"
    candidate.mkdir()
    grader.mkdir(mode=0o700)

    clrs = next(parquet.ParquetFile(raw / "clrs-test-1.parquet")
                .iter_batches(batch_size=21)).to_pylist()[20]
    if (clrs["algo_name"], clrs["length"]) != ("bfs", 24):
        raise ValueError("unexpected CLRS-Text record")
    (candidate / "clrs-bfs.txt").write_text(clrs["question"])
    (grader / "clrs-bfs.answer").write_text(clrs["answer"])

    [mp] = parquet.read_table(raw / "mp.parquet", filters=[
        ("name", "=", "HumanEval_0_has_close_elements")
    ]).to_pylist()
    (candidate / "multipl-e.rs").write_text(mp["prompt"])
    (grader / "multipl-e.tests").write_text(mp["tests"])

    [swe] = [row for line in (raw / "bytes.jsonl").read_text().splitlines()
             if (row := json.loads(line))["instance_id"] == "tokio-rs__bytes-543"]
    base = "f514bd38dac85695e9053d990b251643e9e4ef92"
    if swe["base"]["sha"] != base:
        raise ValueError("unexpected Multi-SWE-bench base revision")
    # The PR body and linked discussion can refer to solution material.
    # The candidate sees the release title and an API requirement summary.
    (candidate / "bytes-task.md").write_text(
        f"# {swe['title']}\n\nBase revision `{base}`.\n\n"
        "Support consuming a BytesMut as Vec<u8>, with the vector containing "
        "the bytes visible in the buffer. Preserve any other live handles "
        "to shared backing storage. The linked issue also asks about "
        "reusing uniquely owned allocations.\n"
    )
    with tarfile.open(raw / "bytes-base.tar.gz") as archive:
        archive.extractall(candidate, filter="data")
    expected_tests = sorted(swe["n2p_tests"])
    if len(expected_tests) != 99 or any(swe[key] for key in ("f2p_tests", "p2p_tests", "s2p_tests")):
        raise ValueError("unexpected Multi-SWE-bench test grouping")
    (grader / "bytes-test-names.json").write_text(json.dumps(expected_tests) + "\n")
    for path in sorted(output.rglob("*")):
        if path.is_file():
            print(f"{digest(path)}  {path.relative_to(output)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("raw", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        stage(args.raw, args.output)
    except (ValueError, OSError) as error:
        sys.exit(str(error))
