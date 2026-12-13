"""Freeze independently scored Open-dCoder and Qwen proposals from the offline worker."""

from argparse import ArgumentParser
from hashlib import sha256
import json
import math
from os import sched_getaffinity
from pathlib import Path
import subprocess
import sys


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
QWEN = ROOT / "experiments/public-models/rust-tune"
OPEN_DCODER = ROOT / "experiments/composite/proposals"
sys.path.insert(0, str(QWEN))
from model_run import (
    BASELINE_WEIGHTS, decode_rows, encode, file_hash, freeze_predictions, model_mounts,
    read_records, run_sandbox, safe_read, write_new,
)


CORPUS = "646fa0c2dd3c18cda02c41f6c9c941876e0a7ada76196204e1e934ebe7df22f8"
QWEN_REFERENCE = "ba1b58be2c689047d090e83018401b6a6ffdb418b92251f2a7def9b729102849"
PROTOCOL = {"git_commit": "d8f46215fad359b7680db8b2a587ea61ef36aaef",
            "sha256": "57e110f12b2820c971922a4db267d30d7835651a1d01750576f792857273f14e"}
PROBES = [718, 752]
DCODER_OPERATOR_IDS = {"+": 488, "-": 481, "==": 621, "!=": 961}


def checked_sources(revision, extra=()):
    paths = [Path(__file__), HERE / "models_dcoder.py", QWEN / "qwen_bridge.py", QWEN / "model_run.py",
             OPEN_DCODER / "dcoder.py", OPEN_DCODER / "checkpoint.json", OPEN_DCODER / "python-resolved.txt",
             ROOT / "experiments/local-benchmarks/run.py", *extra]
    digests = {}
    for path in paths:
        name = path.relative_to(ROOT).as_posix()
        pinned = subprocess.check_output(["git", "show", f"{revision}:{name}"], cwd=ROOT, timeout=5)
        digest = sha256(pinned).hexdigest()
        if file_hash(path) != digest:
            raise ValueError(f"source differs from {revision}: {name}")
        digests[name] = digest
    return digests


def dcoder_mounts(runtime_mounts, checkpoint):
    pin = json.loads((OPEN_DCODER / "checkpoint.json").read_bytes())
    mounts = [(path, name) for path, name in runtime_mounts
              if not name.startswith(("/candidate/", "/checkpoint/"))]
    mounts += [(HERE / "models_dcoder.py", "/candidate/models_dcoder.py"),
               (OPEN_DCODER / "dcoder.py", "/candidate/dcoder.py")]
    for name, digest in pin["files"].items():
        path = (checkpoint / name).resolve(strict=True)
        if file_hash(path) != digest:
            raise ValueError(f"unverified Open-dCoder artifact: {name}")
        mounts.append((path, f"/checkpoint/{name}"))
    return mounts, pin


def score_dcoder(path, records, data, mounts, env, *, audit):
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/models_dcoder.py"]
    if not audit:
        command.append("--skip-audit")
    output, wall = run_sandbox(command, mounts, data, env)
    *lines, footer = output.splitlines(keepends=True)
    payload = b"".join(lines)
    rows = decode_rows(payload)
    if len(rows) != len(records):
        raise ValueError("Open-dCoder did not return every case")
    readback = json.loads(footer)["readback"]
    if (readback["mask_token_id"] != 151643 or (audit and readback["audit_case"] != records[0]["id"])
            or readback["threads"] != 6 or readback["inter_op_threads"] != 1):
        raise ValueError("wrong pinned mask, audit case, or Open-dCoder threads")
    for row, scored in zip(records, rows, strict=True):
        choices = row["choices"]
        if (row["id"] != scored["id"] or set(scored["logits"]) != set(choices)
                or scored["token_ids"] != {operator: DCODER_OPERATOR_IDS[operator] for operator in choices}
                or not 0 < scored["mask_index"] < scored["tokens"] - 1 < 256
                or scored["operator"] != max(choices, key=scored["logits"].__getitem__)
                or any(not math.isfinite(value) for value in scored["logits"].values())
                or any(scored[key] <= 0 for key in ("forward_wall_ns", "forward_process_cpu_ns"))):
            raise ValueError(f"invalid Open-dCoder operator evidence for {row['id']}")
    write_new(path, payload)
    return rows, {
        "sandbox_wall_ns": wall, "readback": readback,
        "runtime": {"precision": "FP32", "threads": 6, "inter_op_threads": 1,
                    "attention": "bidirectional SDPA", "batch": 1, "context_cap": 256, "cache": False},
        "forward_wall_ns": sum(row["forward_wall_ns"] for row in rows),
        "forward_process_cpu_ns": sum(row["forward_process_cpu_ns"] for row in rows),
        "truncated_cases": sum(row["truncated"] for row in rows),
    }


def collect_dcoder(args, records, data, mounts, env):
    mounts, pin = dcoder_mounts(mounts, args.dcoder_checkpoint)
    rows, metrics = score_dcoder(args.output / "dcoder.jsonl", records, data, mounts, env, audit=True)
    return rows, {"checkpoint": pin, **metrics}


def score_qwen(destination, records, data, mounts, env, identity, weights):
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/qwen_bridge.py", "predict", "/checkpoint",
               "--probe", *map(str, PROBES)]
    output, wall = run_sandbox(command, mounts, data, env)
    if file_hash(weights) != BASELINE_WEIGHTS:
        raise ValueError("Qwen weights changed during inference")
    destination.mkdir(mode=0o700)
    identity.update({"cases": len(records), "records_sha256": sha256(data).hexdigest(),
                     "sandbox_wall_ns_including_model_load": wall, "weight_sha256_rechecked": BASELINE_WEIGHTS,
                     "runtime": {"precision": "FP32", "threads": 6, "inter_op_threads": 1,
                                 "attention": "causal SDPA", "max_batch": 8, "context_cap": 256}})
    freeze_predictions(destination, records, output, identity, PROBES)
    return safe_read(destination / "predictions.jsonl", 1024 * 1024), wall


def collect_qwen(args, records, data, mounts, env, identity, weights):
    live, wall = score_qwen(args.output / "qwen", records, data, mounts, env, identity, weights)
    archived = safe_read(args.qwen_reference, 1024 * 1024)
    if sha256(archived).hexdigest() != QWEN_REFERENCE or live != archived:
        raise ValueError("live Qwen operator choices did not reproduce pinned X-24 output")
    return decode_rows(live), wall


def jsonl(path, rows):
    write_new(path, b"".join(map(encode, rows)))


def compose(directory, cases, left, right):
    combined, typed_cases, typed_left, typed_right = [], [], [], []
    for row, proposer, critic in zip(cases, left, right, strict=True):
        ident = row["id"]
        proposal, opinion = (entry["operator"] for entry in (proposer, critic))
        agreed = proposal == opinion
        combined.append({"id": ident, "qwen": proposal, "dcoder": opinion,
                         "action": "agree" if agreed else "test_both",
                         "operator": proposal if agreed else None,
                         "ranked": [proposal] if agreed else [proposal, opinion]})
        typed_cases.append({"id": ident, "case": {"kind": "rust_operator_case",
                            **{key: row[key] for key in ("prefix", "suffix", "choices")}}})
        for replies, operator in ((typed_left, proposal), (typed_right, opinion)):
            replies.append({"id": ident, "prediction": {"kind": "rust_operator_prediction", "operator": operator}})
    for name, rows in (("solver", combined), ("typed-cases", typed_cases),
                       ("typed-qwen", typed_left), ("typed-dcoder", typed_right)):
        jsonl(directory / f"{name}.jsonl", rows)
    return combined


def main():
    parser = ArgumentParser(description=__doc__)
    for name in ("records", "qwen-checkpoint", "dcoder-checkpoint", "venv", "qwen-reference", "output"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True, timeout=5).strip()
    sources = checked_sources(revision)
    data, records = read_records(args.records, labeled=False)
    if sha256(data).hexdigest() != CORPUS or len(records) != 37:
        raise ValueError("input must be the pinned 37-row answer-free X-24 projection")
    args.output.mkdir(mode=0o700)
    mounts, env, qwen_identity, weights = model_mounts(args.venv, args.qwen_checkpoint, BASELINE_WEIGHTS)
    critic, dcoder = collect_dcoder(args, records, data, mounts, env)
    proposer, qwen_wall = collect_qwen(args, records, data, mounts, env, qwen_identity, weights)
    solver = compose(args.output, records, proposer, critic)
    identity = {"git_commit": revision, "protocol": PROTOCOL, "sources_sha256": sources,
                "records_sha256": CORPUS, "cases": len(records), "qwen_reference_sha256": QWEN_REFERENCE,
                "qwen_sandbox_wall_ns": qwen_wall, "dcoder": dcoder,
                "cpu_affinity": sorted(sched_getaffinity(0)),
                "agreement_ids": [row["id"] for row in solver if row["action"] == "agree"],
                "handoff_ids": [row["id"] for row in solver if row["action"] == "test_both"],
                "output_sha256": {path.relative_to(args.output).as_posix(): file_hash(path)
                                  for path in args.output.rglob("*") if path.is_file()}}
    write_new(args.output / "identity.json", encode(identity))


if __name__ == "__main__":
    main()
