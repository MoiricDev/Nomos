#!/usr/bin/env python3
"""Run the bounded selector with only the frozen claim and source text on stdin."""

import argparse
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryFile

EXPERIMENTS = Path(__file__).resolve().parents[2]
spec = spec_from_file_location("violet_benchmark", EXPERIMENTS / "local-benchmarks/run.py")
offline = module_from_spec(spec)
spec.loader.exec_module(offline)


def run(executable, path, expected, output, command):
    candidate = offline.safe_read(path, 4 * 1024 * 1024)
    if sha256(candidate).hexdigest() != expected:
        raise ValueError("candidate projection changed")
    executable = executable.resolve(strict=True)
    program = offline.safe_read(executable, offline.PROGRAM_LIMIT)
    mounted = "/candidate/select-evidence"
    arguments = offline.sandbox_argv([mounted, *command], [(executable, mounted)])
    with TemporaryFile() as response:
        subprocess.run(arguments, input=candidate, stdout=response, env={}, timeout=30, check=True)
        response.seek(0)
        predictions = response.read(1024 * 1024 + 1)
    if len(predictions) > 1024 * 1024:
        raise ValueError("selector response exceeds its bound")
    inputs = [json.loads(row)["id"] for row in candidate.splitlines()]
    returned = [json.loads(row)["id"] for row in predictions.splitlines()]
    if not inputs or len(set(inputs)) != len(inputs) or inputs != returned:
        raise ValueError("selector results differ from the enrolled input order")
    output.mkdir(mode=0o700)
    offline.write_new(output / "predictions.jsonl", predictions)
    offline.write_new(output / "seal.json", (json.dumps({
        "schema": "violet-evidence-selection-v1",
        "selector_sha256": sha256(program).hexdigest(),
        "candidate_sha256": expected,
        "predictions_sha256": sha256(predictions).hexdigest(),
        "phase": "train" if command[0] == "calibration" else "held",
        "command": command,
        "cases": len(inputs),
    }, sort_keys=True) + "\n").encode())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("input", type=Path)
    parser.add_argument("expected_sha256")
    parser.add_argument("output", type=Path)
    parser.add_argument("phase", choices=("calibration", "held"))
    parser.add_argument("coverage_arm", nargs="?")
    args = parser.parse_args()
    command = [args.phase]
    if args.coverage_arm is not None:
        command.append(args.coverage_arm)
    run(args.executable, args.input, args.expected_sha256, args.output, command)


if __name__ == "__main__":
    main()
