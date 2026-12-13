#!/usr/bin/env python3
"""Compare the Violet Rust adapter with the actual upstream scorer on frozen controls."""

import hashlib
import json
import os
import subprocess
from pathlib import Path

from eval_rust import eval_script


MODES = {
    "pass": "OK",
    "test_failure": "Exception",
    "compile_error": "SyntaxError",
    "runtime_timeout": "Timeout",
}


def checked(path, expected):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError(f"input digest mismatch for {path.name}")
    return data


def run():
    staged = Path("/staged")
    results = Path("/results")
    manifest = json.loads((staged / "manifest.json").read_text())
    compiler = subprocess.check_output(["rustc", "--version"], text=True).strip()
    if not compiler.startswith("rustc 1.100.0 "):
        raise ValueError("expected Rust 1.100.0")
    subprocess.run(["rustc", "--edition=2024", "/pilot/adapter.rs", "-o", "/tmp/adapter"], check=True)
    records = []
    for row in manifest["selection"]:
        problem = row["id"]
        prompt = checked(staged / "candidate" / f"{problem}.rs", row["prompt_sha256"])
        tests = checked(staged / "grader" / f"{problem}.tests", row["tests_sha256"])
        for expected, upstream_status in MODES.items():
            fixture_root = Path("/pilot/fixtures")
            fixture_dir = fixture_root / str(row["number"]) if expected in ("pass", "test_failure") else fixture_root
            body = (fixture_dir / f"{expected}.body").read_bytes()
            work = results / problem / expected
            work.mkdir(parents=True)
            program = work / "program.rs"
            assembled = prompt + body + tests
            program.write_bytes(assembled)
            local = subprocess.check_output(["/tmp/adapter", str(program)], cwd=work, text=True).strip()
            upstream = eval_script(program)
            (work / "upstream.json").write_text(json.dumps(upstream, indent=2) + "\n")
            (work / "submission").unlink(missing_ok=True)
            correct = local == expected and upstream["status"] == upstream_status
            if expected == "runtime_timeout":
                # Upstream uses the same status for compilation and execution.
                correct &= upstream["stdout"] != "Compiler timeout"
            records.append({
                "problem": problem,
                "control": expected,
                "adapter": local,
                "upstream": upstream["status"],
                "matched": correct,
                "program_sha256": hashlib.sha256(assembled).hexdigest(),
            })
            print(problem, expected, local, upstream["status"], "match" if correct else "mismatch", flush=True)
    summary = {"compiler": compiler, "cells": records}
    (results / "result.json").write_text(json.dumps(summary, indent=2) + "\n")
    return 0 if len(records) == 16 and all(cell["matched"] for cell in records) else 1


if __name__ == "__main__":
    raise SystemExit(run())
