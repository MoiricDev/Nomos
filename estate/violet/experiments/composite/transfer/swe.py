#!/usr/bin/python3
"""Project reviewed Multi-SWE-bench Rust issues and replay pinned native tests."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path, PurePosixPath
import re
import subprocess

from humaneval import digest, grader_hashes, json_write, jsonl_write, worker_required


TRANSFER = Path(__file__).resolve().parent
REVIEW = TRANSFER / "swe-review.json"
COMMITPACK_SHA256 = "5611f3701026acf3c43ba64da50f4f65a078e84fba56e2bf313e8f2996b0cc68"
PATCH_BYTES = 32_768
PACKET_BYTES = 24_000
PASS_LINE = re.compile(r"^test (\S+) \.\.\. ok$", re.MULTILINE)
FAIL_LINE = re.compile(r"^test (\S+) \.\.\. FAILED$", re.MULTILINE)


def jsonl_load(path):
    with path.open() as stream:
        return [json.loads(line) for line in stream]


def overlap(row, spec, history):
    repository = f"{row['org']}/{row['repo']}".lower()
    revisions = {spec["base"], spec["upstream_pr_head"], spec["upstream_merge"]}
    issue_numbers = [row["number"], *(i["number"] for i in row["resolved_issues"])]
    references = re.compile(r"#(?:" + "|".join(map(str, issue_numbers)) + r")\b")
    for prior in history:
        if prior["commit"] in revisions:
            return True
        repos = [value.strip().lower() for value in prior["repos"].split(",")]
        if repository in repos and references.search(prior["subject"] + "\n" + prior["message"]):
            return True
    return False


def source_context(repo, windows):
    blocks = []
    for name, ranges in windows.items():
        path = (repo / name).resolve(strict=True)
        if not path.is_relative_to(repo) or path.suffix != ".rs":
            raise ValueError("invalid reviewed base source path")
        lines = path.read_text().splitlines()
        for start, end in ranges:
            if not 1 <= start <= end <= len(lines):
                raise ValueError(f"context line range outside base source: {name}:{start}-{end}")
            source = "\n".join(f"{i:4}  {lines[i - 1]}" for i in range(start, end + 1))
            blocks.append(f"{name} (base lines {start}–{end})\n{source}")
    return "\n\n".join(blocks)


def stage(root, commitpack):
    review = json.loads(REVIEW.read_text())
    raw = root / "raw"
    rows = {}
    for filename, expected in review["dataset_sha256"].items():
        dataset = raw / filename
        if digest(dataset) != expected:
            raise ValueError(f"unexpected upstream file bytes: {filename}")
        for row in jsonl_load(dataset):
            case_id = row["instance_id"]
            if case_id in rows:
                raise ValueError(f"repeated upstream issue {case_id}")
            rows[case_id] = row
    if len(rows) != review["total_rust"] or len(rows) != 239:
        raise ValueError("published Rust cohort size changed")
    for case_id, expected in review["prior"].items():
        if rows[case_id]["base"]["sha"] != expected:
            raise ValueError(f"unexpected prior task revision {case_id}")
    if digest(commitpack) != COMMITPACK_SHA256:
        raise ValueError("unexpected CommitPackFT history")
    history = jsonl_load(commitpack)
    task_dir = root / "grader" / "swe"
    task_dir.mkdir(parents=True)
    staged, exclusions = [], []
    for case_id, row in sorted(rows.items()):
        base = row["base"]["sha"]
        spec = review["reviewed"].get(case_id)
        repository = f"{row['org']}/{row['repo']}"
        if case_id in review["prior"] or base in review["prior"].values():
            exclusions.append({"id": case_id, "repository": repository, "reason": "previously_exposed"})
            continue
        if spec is None:
            exclusions.append({"id": case_id, "repository": repository, "reason": "outside_reviewed_scope"})
            continue
        if base != spec["base"] or len(row["resolved_issues"]) != 1 or not row["f2p_tests"]:
            raise ValueError(f"incompatible upstream issue metadata: {case_id}")
        if overlap(row, spec, history):
            exclusions.append({"id": case_id, "repository": repository, "reason": "commitpack_overlap"})
            continue
        archives = raw / "repository"
        if digest(archives / f"{case_id}.tar.gz") != spec["archive_sha256"]:
            raise ValueError(f"unexpected upstream repository tarball: {case_id}")
        context = source_context((archives / case_id).resolve(strict=True), spec["context"])
        issue = row["resolved_issues"][0]
        prompt = (
            f"Repository: {repository}\nUpstream issue #{issue['number']}: {issue['title']}\n\n"
            f"{spec['summary']}\n\n"
            "Return one git-style unified diff against the exact base source below. "
            "Edit only the supplied Rust files. The line numbers in this listing are for reference "
            "and are not part of the source.\n\n" + context
        )
        if len(prompt.encode()) > PACKET_BYTES:
            raise ValueError(f"public issue packet exceeds {PACKET_BYTES} bytes: {case_id}")
        merged_test_names = sorted({
            name for group in ("p2p_tests", "f2p_tests", "n2p_tests", "s2p_tests")
            for name in row[group]
        })
        task = {
            "id": case_id, "family": repository, "repo": row["repo"], "base": base,
            "prompt": prompt, "issue": issue["number"], "paths": sorted(spec["context"]),
            "image": spec["image"], "cargo_lock_sha256": spec["cargo_lock_sha256"],
            "suite_names": merged_test_names, "f2p_names": sorted(row["f2p_tests"]),
            "p2p_names": sorted(row["p2p_tests"]),
            "gold_sha256": sha256(row["fix_patch"].encode()).hexdigest(),
            "test_sha256": sha256(row["test_patch"].encode()).hexdigest(),
            "archive_sha256": spec["archive_sha256"],
        }
        path = task_dir / f"{case_id}.json"
        json_write(path, task)
        staged.append({"id": case_id, "case": str(path), "case_sha256": digest(path)})
    jsonl_write(root / "grader" / "swe-staged.jsonl", staged)
    jsonl_write(root / "grader" / "swe-exclusions.jsonl", exclusions)


def check_diff(diff, allowed):
    if not isinstance(diff, str) or not diff or len(diff.encode()) > PATCH_BYTES or "\0" in diff:
        return False
    changed = set()
    if not diff.startswith("diff --git "):
        return False
    for line in diff.splitlines():
        if line.startswith("diff --git"):
            match = re.fullmatch(r"diff --git a/(\S+) b/(\S+)", line)
            if not match or match[1] != match[2] or match[1] not in allowed:
                return False
            path = PurePosixPath(match[1])
            if path.is_absolute() or ".." in path.parts or match[1] in changed:
                return False
            changed.add(match[1])
        elif line.startswith(("new file mode", "deleted file mode", "old mode", "new mode",
                              "rename ", "copy ", "similarity index", "GIT binary patch")):
            return False
        elif line.startswith(("--- ", "+++ ")):
            if line[4:] not in {f"a/{path}" for path in changed} | {f"b/{path}" for path in changed}:
                return False
    return bool(changed)


def native(task, mode, log, diff=None):
    cgroup = Path("/proc/self/cgroup").read_text().strip()
    if "@" not in task["image"]:
        raise ValueError("native image must be pinned by digest")
    command = [
        "/usr/bin/timeout", "--kill-after=3", "180", "/usr/bin/podman", "run", "--rm",
        "--interactive", "--pull=never", "--network=none", "--cgroups=disabled",
        "--cgroupns=host", "--cap-drop=all", "--security-opt=no-new-privileges",
        "--env", f"VIOLET_CGROUP={cgroup}", "--entrypoint", "/bin/bash", task["image"],
        "-c", (TRANSFER / "swe-container").read_text(), "violet-run", mode, task["repo"],
        task["base"], task["test_sha256"], task["gold_sha256"], task["cargo_lock_sha256"],
    ]
    with log.open("w") as output:
        result = subprocess.run(command, input=diff or "", text=True, stdout=output, stderr=subprocess.STDOUT)
    content = log.read_text(errors="replace")
    _, started, test_log = content.partition("\nVIOLET_NATIVE_TESTS_BEGIN\n")
    passed = set(PASS_LINE.findall(test_log))
    failed = set(FAIL_LINE.findall(test_log))
    expected = set(task["p2p_names"] if mode == "base" else task["suite_names"])
    if not started:
        if mode == "candidate" and result.returncode == 65:
            status = "invalid_patch"
        else:
            status = "timeout" if result.returncode == 124 else "setup_error"
    elif result.returncode == 124:
        status = "timeout"
    elif failed & set(task["f2p_names"]):
        status = "expected_failure"
    elif result.returncode:
        status = "native_error"
    elif failed or expected - passed:
        status = "incomplete_suite"
    else:
        status = "pass"
    return {
        "status": status, "exit": result.returncode, "passed_test_names": len(passed),
        "failed_test_names": sorted(failed), "missing_expected_test_names": sorted(expected - passed),
        "log_sha256": digest(log),
    }


def load_case(row):
    path = Path(row["case"])
    if digest(path) != row["case_sha256"]:
        raise ValueError(f"grader case digest mismatch {row['id']}")
    return json.loads(path.read_text())


def qualify(root, case_id, mode, output):
    worker_required()
    staged = jsonl_load(root / "grader" / "swe-staged.jsonl")
    row = next((row for row in staged if row["id"] == case_id), None)
    if row is None:
        raise ValueError("native controls need a staged issue")
    task = load_case(row)
    folder = output / case_id
    folder.mkdir(exist_ok=True, parents=True)
    outcome = folder / f"{mode}.json"
    if outcome.exists():
        raise FileExistsError(outcome)
    protected = "diff --git a/tests/hidden.rs b/tests/hidden.rs\n"
    if check_diff(protected, task["paths"]):
        raise RuntimeError("the grader accepted an edit outside the declared surface")
    result = native(task, mode, folder / f"{mode}.log")
    json_write(outcome, {
        "id": case_id, "case_sha256": row["case_sha256"], "mode": mode,
        "protected_path_control": "rejected", **result,
    })


def qualification_records(staged, folder):
    records = []
    for row in staged.values():
        case_id = row["id"]
        record = {"id": case_id, "protected_path_control": "rejected"}
        for mode in ("base", "broken", "gold"):
            path = folder / case_id / f"{mode}.json"
            if not path.exists():
                record[mode] = {"status": "unrun"}
                continue
            result = json.loads(path.read_text())
            if result["id"] != case_id or result["mode"] != mode or result["case_sha256"] != row["case_sha256"]:
                raise ValueError("control did not use the frozen private input")
            if result["protected_path_control"] != "rejected":
                raise ValueError("the unauthorized-path negative control did not reject")
            record[mode] = result
        records.append(record)
    return records


def freeze(root, output):
    staged = {row["id"]: row for row in jsonl_load(root / "grader" / "swe-staged.jsonl")}
    output.mkdir(exist_ok=True, parents=True)
    results = qualification_records(staged, output)
    qualification = output / "qualification.jsonl"
    jsonl_write(qualification, results)
    qualified = [
        row for row in results
        if row["base"]["status"] == row["gold"]["status"] == "pass"
        and row["broken"]["status"] == "expected_failure"
        and row["protected_path_control"] == "rejected"
    ]
    public = root / "public" / "swe"
    public.mkdir(parents=True)
    public_records, private_records = [], []
    counts = Counter()
    for outcome in sorted(qualified, key=lambda row: row["id"]):
        row = staged[outcome["id"]]
        task = load_case(row)
        family = task["family"]
        if counts[family] == 2:
            continue
        case_id = task["id"]
        packet = public / f"{case_id}.json"
        json_write(packet, {"id": case_id, "prompt": task["prompt"]})
        public_records.append({
            "id": case_id, "family": family, "packet": str(packet), "packet_sha256": digest(packet),
        })
        private_records.append({
            **row, "family": family, "image": task["image"],
            "qualification": {key: outcome[key]["status"] for key in ("base", "broken", "gold")},
        })
        counts[family] += 1
    jsonl_write(root / "public" / "swe.jsonl", public_records)
    jsonl_write(root / "grader" / "swe.jsonl", private_records)
    json_write(root / "grader" / "swe-accounting.json", {
        "source_tasks": 239, "reviewed_and_nonoverlapping_tasks": len(staged),
        "admitted": len(public_records), "by_repository": counts,
        "qualification_sha256": digest(qualification), "review_sha256": digest(REVIEW),
    })


def response_for_case(response, case_id):
    if not response.is_file():
        return None, None
    if response.suffix == ".jsonl":
        matched = []
        for line in response.read_bytes().splitlines():
            envelope = json.loads(line)
            if envelope["id"] == case_id:
                matched.append((line, envelope))
        if len(matched) > 1:
            raise ValueError("provider responses contain repeated attempts")
        return matched[0] if matched else (None, None)
    raw = response.read_bytes()
    try:
        return raw, json.loads(raw)
    except (ValueError, UnicodeError):
        return raw, None


def grade(root, case_id, response, output):
    worker_required()
    rows = jsonl_load(root / "grader" / "swe.jsonl")
    row = next((row for row in rows if row["id"] == case_id), None)
    if row is None:
        raise ValueError("task is outside the frozen denominator")
    task = load_case(row)
    raw, envelope = response_for_case(response, case_id)
    if isinstance(envelope, dict):
        if envelope.get("id", case_id) != case_id:
            raise ValueError("candidate response belongs to a different task")
        public_digest = digest(root / "public" / "swe" / f"{case_id}.json")
        if envelope.get("file_sha256", public_digest) != public_digest:
            raise ValueError("provider response references different public bytes")
        result = envelope.get("result", envelope)
    else:
        result = None
    diff = result.get("diff") if isinstance(result, dict) else None
    if output.exists():
        raise FileExistsError(output)
    output.parent.mkdir(exist_ok=True, parents=True)
    classification = (
        native(task, "candidate", output.with_suffix(".native.log"), diff)
        if check_diff(diff, task["paths"]) else {"status": "missing" if raw is None else "invalid"}
    )
    with output.open("x") as stream:
        json.dump({
            "id": case_id, "case_sha256": row["case_sha256"],
            "response_sha256": sha256(raw).hexdigest() if raw is not None else None,
            "passed": classification["status"] == "pass",
            "native_grader_sha256": grader_hashes(
                TRANSFER / name for name in ("swe.py", "swe-container", "swe-review.json", "humaneval.py")
            ),
            **classification,
        }, stream)
        stream.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    subs = parser.add_subparsers(dest="command", required=True)
    stage_parser = subs.add_parser("stage")
    stage_parser.add_argument("commitpack", type=Path)
    qualify_parser = subs.add_parser("qualify")
    qualify_parser.add_argument("id")
    qualify_parser.add_argument("mode", choices=("base", "broken", "gold"))
    qualify_parser.add_argument("output", type=Path)
    freeze_parser = subs.add_parser("freeze")
    freeze_parser.add_argument("qualification", type=Path)
    grade_parser = subs.add_parser("grade")
    grade_parser.add_argument("id")
    grade_parser.add_argument("response", type=Path)
    grade_parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.command == "stage":
        stage(args.root, args.commitpack)
    elif args.command == "qualify":
        qualify(args.root, args.id, args.mode, args.output)
    elif args.command == "freeze":
        freeze(args.root, args.qualification)
    else:
        grade(args.root, args.id, args.response, args.output)


if __name__ == "__main__":
    main()
