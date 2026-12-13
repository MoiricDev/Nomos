#!/usr/bin/python3
"""Bind native transfer grading and explicit abstentions into paired observations."""

import argparse
from collections import Counter
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import subprocess

from compatibility import public_packet
from humaneval import digest, json_write, jsonl_write
from swe import jsonl_load


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
REVISION = re.compile(r"[0-9a-f]{40}$")
NATIVE_FILES = {
    "humanevalfix": ("humaneval.py", "humaneval-Cargo.toml", "humaneval-Cargo.lock"),
    "swe": ("swe.py", "swe-container", "swe-review.json", "humaneval.py"),
}
CAPS = {"humanevalfix": 164, "swe": 32}
NATIVE_STATUS = {
    "humanevalfix": {
        "pass", "missing", "invalid", "compile_timeout", "compile_error",
        "runtime_timeout", "test_failure",
    },
    "swe": {
        "pass", "missing", "invalid", "invalid_patch", "timeout", "native_error",
        "incomplete_suite", "expected_failure",
    },
}
INVALID = {"missing", "invalid", "invalid_patch", "compile_error", "compile_timeout"}


def read(path):
    return json.loads(path.read_text())


def unique_rows(rows):
    index = {}
    for row in rows:
        case_id = row["id"]
        if case_id in index:
            raise ValueError(f"repeated attempt for {case_id}")
        index[case_id] = row
    return index


def source_hashes(revision, files):
    if not isinstance(revision, str) or not REVISION.fullmatch(revision):
        raise ValueError("grader source revision must be an immutable Git SHA")
    hashes = {}
    for name in files:
        repo_path = (HERE / name).relative_to(REPO)
        artifact = subprocess.check_output(["git", "-C", REPO, "show", f"{revision}:{repo_path}"])
        hashes[name] = sha256(artifact).hexdigest()
    return hashes


def worker_binding(stage, expected_sources, expected_results, response_path, receipts):
    covered = set()
    artifacts = []
    script = NATIVE_FILES[stage][0]
    revisions = {}
    for receipt_path in receipts:
        path = Path(receipt_path).resolve(strict=True)
        receipt = read(path)
        if (receipt["status"] != "passed" or receipt["worker_exit"] != 0
                or not receipt["cgroup"].endswith("/violet-research.service")):
            raise ValueError(f"native result was not produced by a successful bounded worker: {path.name}")
        revision = receipt["source_revision"]
        if revision not in revisions:
            revisions[revision] = source_hashes(revision, NATIVE_FILES[stage])
        if revisions[revision] != expected_sources:
            raise ValueError(f"native grader source differs from freeze: {path.name}")
        command = receipt["command"]
        index = next((n for n, arg in enumerate(command) if Path(arg).name == script), None)
        if index is None:
            raise ValueError(f"worker did not invoke the native grading entry point: {path.name}")
        cwd = Path(receipt["cwd"])
        args = command[index + 1:]
        if stage == "humanevalfix" and "grade-batch" in args:
            start = args.index("grade-batch")
            candidate = (cwd / args[start + 1]).resolve()
            results = (cwd / args[start + 2] / "results.jsonl").resolve()
        elif "grade" in args:
            start = args.index("grade")
            candidate = (cwd / args[start + 2]).resolve()
            results = (cwd / args[start + 3]).resolve()
        else:
            raise ValueError(f"worker invocation is not a native grade: {path.name}")
        if candidate != response_path or results not in expected_results or results in covered:
            raise ValueError("worker invocations must bind the response and each unique result artifact")
        covered.add(results)
        artifacts.append({"worker_sha256": digest(path), "source_revision": revision,
                          "result_sha256": digest(results)})
    if covered != expected_results:
        raise ValueError("each native result artifact requires exactly one bounded-worker receipt")
    return artifacts


def responses_at(path, manifest):
    responses = {}
    for line in path.read_bytes().splitlines():
        envelope = json.loads(line)
        case = envelope["id"]
        if case in responses or case not in manifest:
            raise ValueError("responses must contain unique frozen case IDs")
        if "file_sha256" in envelope and envelope["file_sha256"] != manifest[case]["packet_sha256"]:
            raise ValueError("response references different frozen public bytes")
        responses[case] = (sha256(line).hexdigest(), envelope)
    return responses


def load_native(stage, spec, manifest, private, source):
    response_path = Path(spec["responses"]).resolve(strict=True)
    result_path = Path(spec["results"]).resolve(strict=True)
    responses = responses_at(response_path, manifest)
    if result_path.is_dir():
        paths = {p.resolve(strict=True) for p in result_path.glob("*.json")}
        paths = {path for path in paths if path.name != "summary.json"}
        expected = {result_path / f"{case}.json" for case in manifest}
        if paths != expected:
            raise ValueError("native result directory must contain every frozen case exactly once")
        results = unique_rows(read(path) for path in sorted(paths))
    else:
        paths = {result_path}
        results = unique_rows(jsonl_load(result_path))
    if results.keys() != manifest.keys():
        raise ValueError("native result IDs differ from the frozen cohort")
    workers = worker_binding(stage, source, paths, response_path, spec["worker_receipts"])
    outcomes = {}
    for case_id, result in results.items():
        status = result["status"]
        passed = status == "pass"
        if status not in NATIVE_STATUS[stage] or result["passed"] is not passed:
            raise ValueError(f"invalid or incomplete native grading result for {case_id}: {status}")
        if result["native_grader_sha256"] != source:
            raise ValueError("native result does not bind the frozen grader source")
        if result["case_sha256"] != private[case_id]["case_sha256"]:
            raise ValueError("native result references different private grader bytes")
        response_digest, envelope = responses.get(case_id, (None, {}))
        if result["response_sha256"] != response_digest:
            raise ValueError("native result and frozen candidate response disagree")
        if (status == "missing") != (response_digest is None):
            raise ValueError("missing-response accounting disagrees with actual input")
        elapsed = envelope.get("elapsed_ms")
        if elapsed is not None and (type(elapsed) not in (int, float) or not math.isfinite(elapsed) or elapsed < 0):
            raise ValueError("invalid candidate elapsed milliseconds")
        outcomes[case_id] = {
            "first": passed, "covered": passed, "valid": status not in INVALID,
            "attempted": True, "status": status, "elapsed_ms": elapsed,
            "elapsed_available": elapsed is not None, "measurement": "native_correctness",
        }
    return outcomes, {
        "kind": "native", "responses_sha256": digest(response_path),
        "graded_artifacts_sha256": {p.name: digest(p) for p in sorted(paths)},
        "workers": workers, "statuses": dict(Counter(row["status"] for row in outcomes.values())),
        "abstentions": 0,
    }


def load_abstentions(spec, manifest, stage, manifest_path, source_digest):
    evidence = Path(spec["screen"]).resolve(strict=True)
    rows = unique_rows(jsonl_load(evidence))
    receipt_path = evidence.with_name("summary.json")
    receipt = read(receipt_path)
    if (receipt["stage"] != stage or receipt["candidate_calls"] != 0 or receipt["representable"] != 0 or
            receipt["abstentions"] != len(manifest) or receipt["denominator"] != len(manifest) or
            receipt["adapter_sha256"] != source_digest or
            receipt["public_manifest_sha256"] != digest(manifest_path) or rows.keys() != manifest.keys()):
        raise ValueError("abstention evidence must account for the complete frozen cohort")
    outcomes = {}
    for case_id, row in rows.items():
        if (row["family"] != manifest[case_id]["family"] or row["status"] != "abstain"
                or row["representable_by_frozen_x16"] is not False or not row["reason"]
                or row["packet_sha256"] != manifest[case_id]["packet_sha256"]):
            raise ValueError(f"case {case_id} was not an explicit X16 compatibility abstention")
        outcomes[case_id] = {
            "first": False, "covered": False, "valid": True, "attempted": True,
            "status": "abstain", "elapsed_available": False,
            "measurement": "typed_representability", "reason": row["reason"],
        }
    return outcomes, {
        "kind": "compatibility_abstention", "screen_sha256": digest(evidence),
        "screen_receipt_sha256": digest(receipt_path), "abstentions": len(outcomes),
        "statuses": {"abstain": len(outcomes)},
    }


def paired(root, stage, cohort_path, config_path, output):
    cohort = read(cohort_path)
    config = read(config_path)
    public_path = root / "public" / f"{stage}.jsonl"
    private_path = root / "grader" / f"{stage}.jsonl"
    accounting_path = root / "grader" / f"{stage}-accounting.json"
    public = unique_rows(jsonl_load(public_path))
    private = unique_rows(jsonl_load(private_path))
    ids = list(public)
    if (cohort["ids"] != ids or cohort["n"] != len(ids) or not 1 <= len(ids) <= CAPS[stage]
            or cohort["public_sha256"] != digest(public_path) or public.keys() != private.keys()
            or read(accounting_path)["admitted"] != len(ids)):
        raise ValueError("frozen cohort, public manifest and private manifest disagree")
    for case_id in ids:
        public_packet(stage, public_path, public[case_id])
        if digest(Path(private[case_id]["case"])) != private[case_id]["case_sha256"]:
            raise ValueError("private native case changed after freeze")
    arms = config["arms"]
    if config["schema"] != 1 or len(set(cohort["arms"])) != len(cohort["arms"]) or set(arms) != set(cohort["arms"]):
        raise ValueError("evidence requires exactly the registered arms")
    revision = cohort["source_revision"]
    sources = source_hashes(revision, NATIVE_FILES[stage] + ("compatibility.py", "paired.py"))
    if digest(Path(__file__).resolve()) != sources["paired.py"]:
        raise ValueError("paired converter differs from the immutable cohort revision")
    scores = {case_id: {} for case_id in ids}
    evidence = {}
    for name, spec in sorted(arms.items()):
        if spec["kind"] == "native":
            native_sources = {key: sources[key] for key in NATIVE_FILES[stage]}
            outcomes, evidence[name] = load_native(stage, spec, public, private, native_sources)
        elif spec["kind"] == "compatibility_abstention":
            outcomes, evidence[name] = load_abstentions(
                spec, public, stage, public_path, sources["compatibility.py"]
            )
        else:
            raise ValueError(f"unknown evidence kind for registered arm {name}")
        for case_id in ids:
            scores[case_id][name] = outcomes[case_id]
    output.mkdir(parents=True)
    score_path = output / "scores.jsonl"
    jsonl_write(score_path, [
        {"id": case_id,
         "group": private[case_id]["original_id"] if stage == "humanevalfix" else public[case_id]["family"],
         "arms": scores[case_id]}
        for case_id in ids
    ])
    json_write(output / "graded.json", {
        "schema": 1, "stage": stage, "source_revision": revision, "grader_source_sha256": sources,
        "scores_sha256": digest(score_path), "cohort_sha256": digest(cohort_path),
        "public_sha256": digest(public_path), "private_sha256": digest(private_path),
        "qualification_accounting_sha256": digest(accounting_path),
        "arm_config_sha256": digest(config_path), "denominator": len(ids), "arms": evidence,
    })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--stage", choices=CAPS, required=True)
    parser.add_argument("--cohort", type=Path, required=True)
    parser.add_argument("--arms", type=Path, required=True)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    paired(args.root.resolve(), args.stage, args.cohort, args.arms, args.output)


if __name__ == "__main__":
    main()
