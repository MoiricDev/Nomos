"""Run the H2 candidate in Violet's isolated offline benchmark sandbox."""

import argparse
from collections import Counter
from hashlib import sha256
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from time import perf_counter_ns

HERE = Path(__file__).resolve().parent
OFFLINE = HERE.parent.parent / "local-benchmarks" / "run.py"
SPEC = importlib.util.spec_from_file_location("offline", OFFLINE)
runner = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(runner)
FIELDS = ("background", "given_info", "question")


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def encode(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, allow_nan=False).encode("utf-8") + b"\n"


def pairs(items):
    row = dict(items)
    if len(row) != len(items):
        raise ValueError("duplicate request key")
    return row


def requests(path):
    seen = set()
    for line in path.read_bytes().splitlines():
        row = json.loads(line, object_pairs_hook=pairs)
        if set(row) != {"id", *FIELDS} or not all(type(value) is str for value in row.values()):
            raise ValueError("request is not a legal CLadder projection")
        if row["id"] in seen or not row["id"] or any("\0" in row[field] for field in FIELDS):
            raise ValueError("invalid request identity or contents")
        seen.add(row["id"])
        data = "\0".join(row[field] for field in FIELDS).encode("utf-8")
        if not all(row[field] for field in ("background", "question")) or len(data) > 32768:
            raise ValueError("empty required field or input oversize")
        yield row["id"], data


def evaluate(input_path, output_path, check, arm_order):
    cases = list(requests(input_path))
    if not cases:
        raise ValueError("empty cohort")
    order = json.loads(arm_order.read_bytes(), object_pairs_hook=pairs) if arm_order else None
    if order is not None and (set(order) != {ident for ident, _ in cases} or not set(order.values()) <= {"causal", "association"}):
        raise ValueError("arm ordering does not match the input cohort")
    git = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=HERE, text=True, timeout=10)
    status = subprocess.check_output(["jj", "diff", "--summary"], cwd=HERE, text=True, timeout=10)
    if status.strip():
        raise ValueError("pin the candidate and runner before scoring")
    source = HERE / "candidate.rs"
    source_hash = digest(source)
    output_path.mkdir(mode=0o700)
    root = runner.toolchain_root()
    with tempfile.TemporaryDirectory(dir=output_path) as temporary:
        temporary = Path(temporary)
        version = runner.rustc_version(root)
        if check:
            unit_executable = temporary / "tests"
            subprocess.run([str(root / "bin/rustc"), "--edition=2024", "--test", str(source), "-o", str(unit_executable)], check=True, timeout=60)
            test_output = runner.run_candidate(unit_executable, b"", timeout=120)
            runner.write_new(output_path / "tests.txt", test_output)
        build_start = perf_counter_ns()
        executable = runner.compile_rust(root, temporary, "cladder-h2", source, timeout=60)
        startup_and_build_ns = perf_counter_ns() - build_start
        executable_hash = digest(executable)
        results = []
        micros = []
        for index, (ident, data) in enumerate(cases):
            first = order[ident] if order else ("causal" if index % 2 == 0 else "association")
            started = perf_counter_ns()
            try:
                status, output, diagnostic = runner.sandbox(
                    ["/candidate/program", f"{first}-first"], [(executable, "/candidate/program")],
                    stdin=data, timeout=120,
                )
                if status != 0:
                    if diagnostic.startswith("bwrap:"):
                        raise ValueError(f"offline isolation failed: {diagnostic}")
                    output = b"error:execution\nerror:execution\n\n"
            except subprocess.TimeoutExpired:
                output = b"error:timeout\nerror:timeout\n\n"
            micros.append((perf_counter_ns() - started) // 1000)
            parsed = output.decode("utf-8", errors="replace").splitlines() if len(output) <= 8192 else []
            if len(parsed) != 3 or not all(text in ("yes", "no") or text.startswith("error:") for text in parsed[:2]):
                parsed = ["error:malformed", "error:malformed", ""]
            results.append(dict(zip(("id", "causal", "association", "prior", "parse"), (ident, parsed[0], parsed[1], "no", parsed[2]))))
    prediction = output_path / "predictions.jsonl"
    runner.write_new(prediction, b"".join(map(encode, results)))
    metadata = {
        "git_revision": git.strip(), "candidate_sha256": source_hash,
        "runner_sha256": digest(Path(__file__)), "sandbox_sha256": digest(OFFLINE),
        "input_sha256": digest(input_path), "binary_sha256": executable_hash,
        "arm_order_sha256": digest(arm_order) if arm_order else None,
        "predictions_sha256": digest(prediction), "rust_version": version,
        "source_unchanged": digest(source) == source_hash,
        "cases": len(cases), "parsed": sum(bool(r["parse"]) for r in results),
        "max_input_bytes": max(len(data) for _, data in cases),
        "candidate_elapsed_us": micros, "compile_ns": startup_and_build_ns,
        "causal_submissions": dict(Counter(r["causal"] for r in results)),
        "association_submissions": dict(Counter(r["association"] for r in results)),
    }
    runner.write_new(output_path / "inference.json", encode(metadata))
    print(json.dumps(metadata, sort_keys=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--arm-order", type=Path)
    args = parser.parse_args()
    evaluate(args.input.resolve(), args.output.resolve(), args.check, args.arm_order)


if __name__ == "__main__":
    sys.exit(main())
