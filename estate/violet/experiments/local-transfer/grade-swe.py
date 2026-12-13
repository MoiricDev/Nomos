#!/usr/bin/env python3
"""Check the offline image replay against the pinned instance test names."""

import argparse
import json
import re
from pathlib import Path


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("stage", type=Path)
parser.add_argument("log", type=Path)
args = parser.parse_args()
log = args.log.read_text()
baseline, marker, candidate = log.partition("Official test patch and Violet candidate\n")
if not marker or "error[E0277]: the trait bound `Vec<u8>: From<BytesMut>` is not satisfied" not in baseline:
    parser.exit(1, "Missing expected base conversion compile failure\n")

expected = set(json.loads((args.stage / "grader" / "bytes-test-names.json").read_text()))
passed = set(re.findall(r"^test (\S+) \.\.\. ok$", candidate, flags=re.MULTILINE))
results = re.findall(r"^test result: ok\. (\d+) passed; 0 failed;", candidate, flags=re.MULTILINE)
if not results or expected - passed:
    parser.exit(1, f"Missing expected candidate test passes: {sorted(expected - passed)}\n")
print(f"Multi-SWE-bench image replay passed all {len(expected)} recorded test names "
      f"with {sum(map(int, results))} total Cargo passes including doc tests")
