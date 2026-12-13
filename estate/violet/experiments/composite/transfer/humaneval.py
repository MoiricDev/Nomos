#!/usr/bin/python3
"""Stage HumanEvalFixDocs Rust and replay its native Cargo assertions."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory


PARQUET_SHA256 = "02570ed6a11d8801d26a9aae0db87cdc0fc6f4a7eb68adb3a9e37fb4f752da57"
UPSTREAM_CARGO = Path(__file__).resolve().with_name("humaneval-Cargo.toml")
UPSTREAM_LOCK = UPSTREAM_CARGO.with_name("humaneval-Cargo.lock")
HISTORICAL_IDS = frozenset(range(5))
BODY_BYTES = 24_576
CASE_IDS = re.compile(r"humanevalfix-(\d{3})$")
PASSED = re.compile(r"^test (tests::[^ ]+) \.\.\. ok$", re.MULTILINE)
TEST_NAME = re.compile(r"#\[test\]\s*(?://[^\n]*\n\s*)*fn\s+(\w+)\s*\(")


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def json_write(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, sort_keys=True) + "\n")


def jsonl_write(path, records):
    with path.open("w") as out:
        for record in records:
            out.write(json.dumps(record, ensure_ascii=False, sort_keys=True) + "\n")


def strip_closure(source):
    source = source.rstrip()
    if not source.endswith("}"):
        raise ValueError("upstream Rust body does not close its function")
    return source[:-1]


def stage(root):
    # DuckDB is used only to read the content-addressed Parquet source.
    import duckdb

    source = root / "raw" / "humanevalpack-rust.parquet"
    if digest(source) != PARQUET_SHA256:
        raise ValueError("unexpected HumanEvalPack bytes")
    fields = "task_id, prompt, buggy_solution, canonical_solution, test, entry_point"
    rows = duckdb.connect().execute(
        f"SELECT {fields} FROM read_parquet(?)", [str(source)]
    ).fetchall()
    ordered = sorted(rows, key=lambda row: int(row[0].removeprefix("Rust/")))
    if [row[0] for row in ordered] != [f"Rust/{n}" for n in range(164)]:
        raise ValueError("unexpected Rust task identities")
    task_dir = root / "grader" / "humanevalfix"
    task_dir.mkdir(parents=True)
    records = []
    for original, prefix, buggy, reference, assertions, entry in ordered:
        number = int(original.split("/")[1])
        case_id = f"humanevalfix-{number:03}"
        if number in HISTORICAL_IDS:
            continue
        names = TEST_NAME.findall(assertions)
        if len(names) != 1 or not prefix.rstrip().endswith("{"):
            raise ValueError(f"unexpected native test or declaration for {original}")
        prompt = (
            f"Repair the behavior of `{entry}` according to its documentation.\n"
            "Return the complete replacement function body, omitting its outer braces. "
            "You can define helpers inside the function body.\n\n"
            + prefix + buggy
        )
        if len(prompt.encode()) > 4096:
            raise ValueError(f"Oversized public function task: {original}")
        task = {
            "id": case_id, "original_id": original, "family": "HumanEvalPack Rust",
            "prefix": prefix, "buggy": buggy, "reference": reference, "tests": assertions,
            "expected_test": f"tests::{names[0]}", "prompt": prompt,
        }
        path = task_dir / f"{case_id}.json"
        json_write(path, task)
        records.append({"id": case_id, "grader": str(path), "grader_sha256": digest(path)})
    jsonl_write(root / "grader" / "humanevalfix-staged.jsonl", records)


def sandbox(toolchain=None, mounts=()):
    cmd = [
        "/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv",
        "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin",
        "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
        "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp",
        "--setenv", "HOME", "/tmp", "--setenv", "LC_ALL", "C",
    ]
    for source, target, writable in mounts:
        cmd += ["--bind" if writable else "--ro-bind", str(source), target]
    if toolchain:
        cmd += [
            "--ro-bind", str(toolchain), "/toolchain",
            "--setenv", "PATH", "/toolchain/bin:/usr/bin",
        ]
    return cmd


def run(cmd, log, timeout, *, file_limit=16_777_216):
    with log.open("w") as output:
        result = subprocess.run([
            "/usr/bin/timeout", "--kill-after=1", str(timeout),
            "/usr/bin/prlimit", f"--fsize={file_limit}:{file_limit}", "--core=0:0", "--",
            *cmd,
        ], stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT)
    return result.returncode


class NativeCargo:
    def __init__(self, root, toolchain, scratch):
        self.root = root
        self.toolchain = toolchain
        self.scratch = scratch
        self.source = scratch / "src" / "bin"
        self.source.mkdir(parents=True)
        self.target = scratch / "target"
        self.target.mkdir()
        self.logs = scratch / "logs"
        self.logs.mkdir()
        shutil.copyfile(UPSTREAM_CARGO, scratch / "Cargo.toml")
        shutil.copyfile(UPSTREAM_LOCK, scratch / "Cargo.lock")
        (scratch / ".cargo").mkdir()
        (scratch / ".cargo" / "config.toml").write_text(
            '[source.crates-io]\nreplace-with = "vendored"\n'
            '[source.vendored]\ndirectory = "/vendor"\n'
        )
        self.build = sandbox(toolchain, (
            (scratch / "Cargo.toml", "/work/Cargo.toml", False),
            (scratch / "Cargo.lock", "/work/Cargo.lock", False),
            (scratch / ".cargo", "/work/.cargo", False),
            (scratch / "src", "/work/src", False),
            (self.target, "/work/target", True),
            (root / "deps" / "vendor", "/vendor", False),
        )) + ["--setenv", "CARGO_HOME", "/tmp/cargo", "--chdir", "/work"]

    def evaluate(self, task, body, label, *, original=False):
        if not isinstance(body, str) or len(body.encode()) > BODY_BYTES or "\0" in body:
            return "invalid"
        if original:
            source = task["prefix"] + body
        else:
            # The input is parsed as one Rust block expression inside the fixed function.
            (self.source.parent / "body.rs").write_text("{\n" + body + "\n}\n")
            source = task["prefix"] + '\ninclude!("../body.rs")\n}\n'
        source += "\n\n" + task["tests"]
        (self.source / "test.rs").write_text(source)

        cargo = self.build + ["/toolchain/bin/cargo"]
        options = ["--bin", "test", "--offline", "--locked", "--jobs", "1"]
        code = run(cargo + ["check", *options], self.logs / f"{label}.check", 40)
        if code:
            return "compile_timeout" if code == 124 else "compile_error"
        build_log = self.logs / f"{label}.build"
        code = run(cargo + ["test", "--no-run", "--message-format=json", *options], build_log, 40, file_limit=536_870_912)
        if code:
            return "compile_timeout" if code == 124 else "compile_error"
        binaries = []
        for line in build_log.read_text().splitlines():
            if line.startswith("{"):
                message = json.loads(line)
                if message.get("reason") == "compiler-artifact" and message.get("executable"):
                    binaries.append(message["executable"])
        if len(binaries) != 1:
            raise ValueError("Cargo did not produce exactly one native harness")
        relative = Path(binaries[0]).relative_to("/work/target")
        binary = (self.target / relative).resolve(strict=True)
        if not binary.is_relative_to(self.target):
            raise ValueError("native test harness escaped its Cargo output directory")
        command = sandbox(mounts=((binary, "/native-test", False),))
        log = self.logs / f"{label}.test"
        code = run(command + ["/native-test", "--test-threads=1"], log, 5)
        if code == 124:
            return "runtime_timeout"
        if code:
            return "test_failure"
        return "pass" if PASSED.findall(log.read_text()) == [task["expected_test"]] else "test_failure"


def worker_required():
    if not Path("/proc/self/cgroup").read_text().strip().endswith("/violet-research.service"):
        raise RuntimeError("Run native builds and tests through Violet's bounded CPU worker")


def qualify(root, toolchain, output, jobs):
    worker_required()
    task_dir = root / "grader" / "humanevalfix"
    paths = sorted(task_dir.glob("*.json"))
    if len(paths) != 164 - len(HISTORICAL_IDS):
        raise ValueError("stage the complete eligible HumanEvalPack input first")
    output.mkdir(parents=True)
    batches = [paths[offset::jobs] for offset in range(jobs)]

    def qualify_batch(batch):
        runner = NativeCargo(root, toolchain, output / batch[0].stem)
        results = []
        for path in batch:
            task = json.loads(path.read_text())
            case = task["id"]
            reference = runner.evaluate(task, task["reference"], case + "-reference", original=True)
            broken = runner.evaluate(task, task["buggy"], case + "-broken", original=True)
            wrapped = (
                runner.evaluate(task, strip_closure(task["reference"]), case + "-wrapped")
                if reference == "pass" and broken != "pass" else None
            )
            results.append({"id": case, "reference": reference, "broken": broken, "wrapped": wrapped})
        return results

    with ThreadPoolExecutor(max_workers=jobs) as pool:
        results = sorted(
            (result for batch in pool.map(qualify_batch, batches) for result in batch),
            key=lambda row: row["id"],
        )
    jsonl_write(output / "qualification.jsonl", results)
    good = next(
        (row["id"] for row in results
         if row["reference"] == row["wrapped"] == "pass" and row["broken"] == "test_failure"),
        None,
    )
    if good is None:
        raise RuntimeError("no functioning native base/reference pair")
    task = json.loads((task_dir / f"{good}.json").read_text())
    runner = NativeCargo(root, toolchain, output / "controls")
    controls = {
        name: runner.evaluate(task, body, name)
        for name, body in {
            "compile_error": "let replacement = ;",
            "runtime_timeout": "loop { std::hint::spin_loop(); }",
            "early_exit": "std::process::exit(0)",
        }.items()
    }
    json_write(output / "negative-controls.json", {"id": good, **controls})
    if controls != {
        "compile_error": "compile_error", "runtime_timeout": "runtime_timeout",
        "early_exit": "test_failure",
    }:
        raise RuntimeError("native controls disagreed with the grading contract")


def freeze(root, qualification):
    records = [json.loads(line) for line in qualification.read_text().splitlines()]
    expected = {f"humanevalfix-{n:03}" for n in range(164) if n not in HISTORICAL_IDS}
    if len(records) != len(expected) or {row["id"] for row in records} != expected:
        raise ValueError("qualification did not account for every staged task")
    controls_path = qualification.with_name("negative-controls.json")
    controls = json.loads(controls_path.read_text())
    if (controls["compile_error"], controls["runtime_timeout"], controls["early_exit"]) != (
        "compile_error", "runtime_timeout", "test_failure",
    ):
        raise ValueError("negative controls did not qualify")
    public = root / "public" / "humanevalfix"
    public.mkdir(parents=True)
    tasks = root / "grader" / "humanevalfix"
    public_results, private_results = [], []
    for row in sorted(records, key=lambda row: row["id"]):
        case_id = row["id"]
        task_path = tasks / f"{case_id}.json"
        task = json.loads(task_path.read_text())
        if row["reference"] != "pass" or row["wrapped"] != "pass" or row["broken"] not in (
            "compile_error", "test_failure",
        ):
            continue
        packet = public / f"{case_id}.json"
        json_write(packet, {"id": case_id, "prompt": task["prompt"]})
        public_results.append({
            "id": case_id, "family": task["family"], "packet": str(packet),
            "packet_sha256": digest(packet),
        })
        private_results.append({
            "id": case_id, "case": str(task_path), "case_sha256": digest(task_path),
            "original_id": task["original_id"], "qualification": row,
        })
    jsonl_write(root / "public" / "humanevalfix.jsonl", public_results)
    jsonl_write(root / "grader" / "humanevalfix.jsonl", private_results)
    json_write(root / "grader" / "humanevalfix-accounting.json", {
        "source_sha256": PARQUET_SHA256, "source_tasks": 164,
        "previously_exposed_original_ids": sorted(HISTORICAL_IDS), "admitted": len(public_results),
        "qualification_sha256": digest(qualification), "negative_controls_sha256": digest(controls_path),
    })


def frozen_rows(root):
    manifest = root / "grader" / "humanevalfix.jsonl"
    return [json.loads(line) for line in manifest.read_text().splitlines()]


def grader_hashes(paths):
    return {path.name: digest(path) for path in paths}


def grade_one(runner, row, response_bytes, output):
    case_id = row["id"]
    path = Path(row["case"])
    if digest(path) != row["case_sha256"]:
        raise ValueError("grader case digest changed after freeze")
    if response_bytes is not None:
        response_sha256 = sha256(response_bytes).hexdigest()
        try:
            envelope = json.loads(response_bytes)
        except (ValueError, UnicodeError):
            envelope = None
        if isinstance(envelope, dict) and envelope.get("id", case_id) != case_id:
            raise ValueError("candidate response belongs to a different task")
        result = envelope.get("result", envelope) if isinstance(envelope, dict) else None
        body = result.get("body") if isinstance(result, dict) else None
        status = runner.evaluate(json.loads(path.read_text()), body, case_id)
    else:
        response_sha256, status = None, "missing"
    with output.open("x") as out:
        json.dump({
            "id": case_id, "status": status, "passed": status == "pass",
            "response_sha256": response_sha256, "case_sha256": row["case_sha256"],
            "native_grader_sha256": grader_hashes(
                (Path(__file__).resolve(), UPSTREAM_CARGO, UPSTREAM_LOCK)
            ),
        }, out)
        out.write("\n")


def grade(root, toolchain, case_id, response, output):
    worker_required()
    if not CASE_IDS.fullmatch(case_id):
        raise ValueError("invalid task ID")
    row = next((row for row in frozen_rows(root) if row["id"] == case_id), None)
    if row is None:
        raise ValueError("task is outside the frozen denominator")
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output.parent, prefix="humaneval-grade-") as work:
        data = response.read_bytes() if response.is_file() else None
        grade_one(NativeCargo(root, toolchain, Path(work)), row, data, output)


def grade_batch(root, toolchain, responses, output, jobs):
    worker_required()
    rows = frozen_rows(root)
    if not rows:
        raise ValueError("batch grading needs a nonempty frozen cohort")
    by_case = {}
    if responses.is_file():
        expected = {row["id"] for row in rows}
        packets = root / "public" / "humanevalfix"
        for line in responses.read_bytes().splitlines():
            envelope = json.loads(line)
            case_id = envelope["id"]
            if case_id in by_case or case_id not in expected:
                raise ValueError("candidate attempts must have unique frozen task identities")
            packet_digest = digest(packets / f"{case_id}.json")
            if envelope.get("file_sha256", packet_digest) != packet_digest:
                raise ValueError("provider response references different public bytes")
            by_case[case_id] = line
    elif responses.is_dir():
        for row in rows:
            path = responses / f"{row['id']}.json"
            if path.is_file():
                by_case[row["id"]] = path.read_bytes()
    else:
        raise ValueError("batch grading needs JSONL responses or a response directory")
    output.mkdir(parents=True)
    batches = [rows[offset::jobs] for offset in range(jobs)]

    def grade_partition(batch):
        if not batch:
            return
        with TemporaryDirectory(dir=output, prefix="humaneval-grade-") as work:
            runner = NativeCargo(root, toolchain, Path(work))
            for row in batch:
                filename = row["id"] + ".json"
                grade_one(runner, row, by_case.get(row["id"]), output / filename)

    with ThreadPoolExecutor(max_workers=jobs) as pool:
        list(pool.map(grade_partition, batches))
    outcomes = [
        json.loads((output / f"{row['id']}.json").read_text())
        for row in rows
    ]
    jsonl_write(output / "results.jsonl", outcomes)
    json_write(output / "summary.json", {
        "passed": sum(row["passed"] for row in outcomes),
        "missing": sum(row["status"] == "missing" for row in outcomes),
        "denominator": len(outcomes),
    })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--toolchain", type=Path)
    subs = parser.add_subparsers(dest="command", required=True)
    subs.add_parser("stage")
    qualify_parser = subs.add_parser("qualify")
    qualify_parser.add_argument("output", type=Path)
    qualify_parser.add_argument("--jobs", type=int, choices=range(1, 9), default=4)
    freeze_parser = subs.add_parser("freeze")
    freeze_parser.add_argument("qualification", type=Path)
    grade_parser = subs.add_parser("grade")
    grade_parser.add_argument("id")
    grade_parser.add_argument("response", type=Path)
    grade_parser.add_argument("output", type=Path)
    batch_parser = subs.add_parser("grade-batch")
    batch_parser.add_argument("responses", type=Path)
    batch_parser.add_argument("output", type=Path)
    batch_parser.add_argument("--jobs", type=int, choices=range(1, 9), default=4)
    args = parser.parse_args()
    if args.command in {"qualify", "grade", "grade-batch"} and args.toolchain is None:
        parser.error("--toolchain is required for native execution")
    if args.command == "stage":
        stage(args.root)
    elif args.command == "qualify":
        qualify(args.root, args.toolchain, args.output, args.jobs)
    elif args.command == "freeze":
        freeze(args.root, args.qualification)
    elif args.command == "grade":
        grade(args.root, args.toolchain, args.id, args.response, args.output)
    else:
        grade_batch(args.root, args.toolchain, args.responses, args.output, args.jobs)


if __name__ == "__main__":
    main()
