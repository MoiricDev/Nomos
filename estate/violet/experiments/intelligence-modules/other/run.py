"""Freeze public diagnostic predictions from the Violet offline sandbox."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "experiments/public-models/rust-tune"))
from model_run import SYSTEM_LIBS, encode, file_hash, run_sandbox, write_new
from run import safe_read
from text_bridge import BYTE_LIMITS, FORWARD_CALLS_FIELD, MAX_BATCH_SIZE, PADDED_POSITION_CAP, POSITION_CAP

XSUM = "dc7f9ff80ae930ac0efb834a01683848a2ecddbbcb12376a5b4f2dd6bc3ca90a"
CHECKPOINTS = {
    "mamba-130m": (
        "1e76775f628fbf1350fbe4dbb3d971ba64af25a1",
        {
            "config.json": "784825b6b6cdde47a1602278db0e66d6764169af4a8e662404701bc636a2686a",
            "generation_config.json": "248fa733db101c19a8e3c2f311a180fdd7c769323ec2873edf7060cec9f5ee32",
            "model.safetensors": "1a5ed29c492ef4d485df3b7c2c8109771696589855b2162ad1ba618b6067cbea",
            "tokenizer.json": "b074ad869d4f45d1265ca5c9814f78604f3d7e187acc063b15dd232b27585fcf",
            "tokenizer_config.json": "9d7016c33747c6309346e59bd7bf63bfc33c9d9366ecb7e514b3b84dc6b46acb",
        },
        "Transformers PyTorch sequential selective scan",
    ),
    "gpt2": (
        "607a30d783dfa663caf39e06633721c8d4cfcd7e",
        {
            "config.json": "0daed7749b4f02b8f76240d5444551d7b08712dab4d0adb8239c56ba823bb7b4",
            "model.safetensors": "248dfc3911869ec493c76e65bf2fcf7f615828b0254c12b473182f0f81d3a707",
            "tokenizer.json": "8414cab924d8b9b33013f0d221c5862f365ee9be39c5c2bfae8a5a9e970478a6",
            "tokenizer_config.json": "5e04eb606e3a1583530a42e36c2a6b6615c86f34fe77e44d9ddeb43ff940931f",
        },
        "Transformers PyTorch eager attention",
    ),
}


def checked_source(revision, path):
    name = str(path.relative_to(ROOT))
    pinned = subprocess.check_output(
        ["git", "-C", str(ROOT), "show", f"{revision}:{name}"], timeout=5,
    )
    digest = sha256(pinned).hexdigest()
    if file_hash(path) != digest:
        raise ValueError(f"source {name} differs from {revision}")
    return digest


def rows(data):
    return [json.loads(line) for line in data.splitlines()]


def text_input(data, case_limit=None):
    if sha256(data).hexdigest() != XSUM:
        raise ValueError("unexpected XSum source bytes")
    articles = rows(data)
    if any(row["case"]["kind"] != "article" for row in articles):
        raise ValueError("unexpected XSum case")
    eligible = [row for row in articles if len(row["case"]["text"].encode("utf-8")) >= max(BYTE_LIMITS)]
    if case_limit is not None and case_limit > len(eligible):
        raise ValueError("requested more articles than the pinned fixture provides")
    return b"".join(encode(row) for row in eligible[:case_limit])


def text_command(arm, checkpoint, venv, batch_size=1):
    revision, hashes, backend = CHECKPOINTS[arm]
    python = (venv / "bin/python").resolve(strict=True)
    python_home = python.parent.parent
    packages = (venv / "lib/python3.12/site-packages").resolve(strict=True)
    path_overrides = {
        "PYTHONHOME": "/runtime/python", "PYTHONPATH": "/runtime/packages",
        "PYTHONDONTWRITEBYTECODE": "1", "PYTHONNOUSERSITE": "1", "HOME": "/out",
        "HF_HOME": "/out", "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1",
        "HF_HUB_DISABLE_TELEMETRY": "1", "OMP_NUM_THREADS": "6", "MKL_NUM_THREADS": "6",
        "TOKENIZERS_PARALLELISM": "false", "MALLOC_ARENA_MAX": "2",
    }
    mounts = [
        (python, "/runtime/python/bin/python3.12"),
        (python_home / "lib", "/runtime/python/lib"),
        (packages, "/runtime/packages"),
        (HERE / "text_bridge.py", "/candidate/text_bridge.py"),
    ]
    for filename, digest in hashes.items():
        path = (checkpoint / filename).resolve(strict=True)
        if file_hash(path) != digest:
            raise ValueError(f"invalid checkout for {arm}: {filename}")
        mounts.append((path, f"/checkpoint/{filename}"))
    for filename in SYSTEM_LIBS:
        path = Path("/usr/lib64") / filename
        if path.is_file():
            mounts.append((path.resolve(strict=True), f"/lib64/{filename}"))
    package_record = ROOT / "experiments/composite/proposals/python-resolved.txt"
    identity = {
        "checkpoint_revision": revision,
        "checkpoint_sha256": hashes,
        "python_binary_sha256": file_hash(python),
        "python_package_lock_sha256": file_hash(package_record),
        "backend": backend,
        "runtime": {"precision": "FP32", "device": "CPU", "threads": 6,
                    "inter_op_threads": 1, "batch": batch_size,
                    "position_cap": POSITION_CAP, "use_cache": False,
                    "padded_position_cap": PADDED_POSITION_CAP,
                    "max_padding_per_real_position": 0.25,
                    "forward_ns_scope": "wall time of the containing model call"},
    }
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/text_bridge.py", arm, "/checkpoint",
               "--batch-size", str(batch_size), "--record-forward-calls"]
    return command, (mounts, path_overrides, identity)


def freeze(args):
    original = safe_read(args.records, 1024 * 1024)
    data = text_input(original, args.case_limit) if args.arm in CHECKPOINTS else original
    git_commit = subprocess.check_output(["git", "rev-parse", args.revision], cwd=ROOT, text=True).strip()
    identity = {
        "git_commit": git_commit,
        "runner_sha256": checked_source(git_commit, HERE / "run.py"),
        "sandbox_sha256": checked_source(git_commit, ROOT / "experiments/local-benchmarks/run.py"),
        "model_runner_sha256": checked_source(
            git_commit, ROOT / "experiments/public-models/rust-tune/model_run.py",
        ),
    }
    if args.arm in CHECKPOINTS:
        command, (mounts, environment, arm_identity) = text_command(
            args.arm, args.checkpoint, args.venv, args.batch_size,
        )
        identity.update(arm_identity)
        identity["entrypoint_sha256"] = checked_source(git_commit, HERE / "text_bridge.py")
        output, elapsed = run_sandbox(command, mounts, data, environment)
        *prediction_lines, timing_line = output.splitlines(keepends=True)
        timings = json.loads(timing_line)
        if (set(timings) != {FORWARD_CALLS_FIELD, "runtime_readback"}
                or not isinstance(timings[FORWARD_CALLS_FIELD], list)):
            raise ValueError("candidate did not report model-call timing")
        identity.update(timings)
        output = b"".join(prediction_lines)
    else:
        build = json.loads((args.binary.parent / "identity.json").read_text())
        digest = file_hash(args.binary)
        if build["artifacts"][args.binary.name] != digest:
            raise ValueError("candidate differs from its offline build receipt")
        identity["build"] = build
        identity["entrypoint_sha256"] = checked_source(git_commit, HERE / "controls/src/main.rs")
        command = ["/candidate/program"]
        if args.arm == "dfm-trace":
            command.append("--trace")
        output, elapsed = run_sandbox(command, [
            (args.binary.resolve(strict=True), "/candidate/program"),
        ], data)
    source_ids = [row["id"] for row in rows(data)]
    predictions = rows(output)
    if [row["id"] for row in predictions] != source_ids or len(set(source_ids)) != len(source_ids):
        raise ValueError("candidate IDs disagree with ordered unique fixture identities")
    if any(set(row) != {"id", "prediction"} for row in predictions):
        raise ValueError("candidate violated the public exchange schema")
    args.output.mkdir(mode=0o700)
    write_new(args.output / "input.jsonl", data)
    write_new(args.output / "predictions.jsonl", output)
    write_new(args.output / "identity.json", encode(identity | {
        "arm": args.arm, "source_records_sha256": sha256(original).hexdigest(),
        "input_sha256": sha256(data).hexdigest(), "predictions_sha256": sha256(output).hexdigest(),
        "cases": len(source_ids), "sandbox_total_wall_ns_including_load": elapsed,
    }))


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("arm", choices=(*CHECKPOINTS, "dfm", "control", "dfm-trace"))
    parser.add_argument("revision")
    parser.add_argument("records", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--checkpoint", type=Path)
    parser.add_argument("--venv", type=Path)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--batch-size", type=int, choices=range(1, MAX_BATCH_SIZE + 1), default=1)
    parser.add_argument("--case-limit", type=int, help="take the first N eligible public articles")
    args = parser.parse_args()
    if args.arm in CHECKPOINTS and (not args.checkpoint or not args.venv):
        parser.error("text arms require the pinned checkpoint and Python environment")
    if args.arm not in CHECKPOINTS:
        if not args.binary:
            parser.error("analytic arms require the offline-built binary")
        if args.batch_size != 1 or args.case_limit is not None:
            parser.error("batch size and case limit apply to text arms")
    if args.case_limit is not None and args.case_limit < 1:
        parser.error("case limit must be positive")
    freeze(args)


if __name__ == "__main__":
    main()
