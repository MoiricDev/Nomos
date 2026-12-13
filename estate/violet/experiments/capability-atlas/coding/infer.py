"""Freeze coding-atlas predictions using the existing offline model sandbox."""

from argparse import ArgumentParser
from hashlib import sha256
import json
import math
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "experiments/inference-cpu/composition"))
import models_run as released

QWEN_REV = "ea3f2471cf1b1f0db85067f1ef93848e38e88c25"
DCODER_REV = "d0d86d5b99960c05258bb1f8265dd91564dbac67"
PROBE_INDICES = [718, 752]
QWEN_ARMS = {
    "parent": (released.BASELINE_WEIGHTS, None, None),
    "target": ("8407f78bac2de3c2838ae8d828a728ccfb29298212c66fbacfd73e4d7ea0b685", 718, 988097468),
    "sham": ("6687ece8b35030e711ac97ab1920b7ba66d4fc21391e6b0e27ff0c188d26dbc5", 752, 988097536),
}
DCODER_ARMS = ("real", "neutral", "seam-real", "seam-neutral", "zero-real", "zero-neutral", "restored")


def verify_checkpoint_delta(parent, edited, offset):
    block = 8 * 1024 * 1024
    with parent.open("rb") as original, edited.open("rb") as variant:
        position = 0
        checked_patch = False
        while left := original.read(block):
            right = variant.read(block)
            if position <= offset < position + len(left):
                i = offset - position
                if left[i:i + 2] != b"\xe5\x40" or right[i:i + 2] != b"\x00\x00":
                    raise ValueError("unexpected original or modified BF16 word")
                left = left[:i] + b"\x00\x00" + left[i + 2:]
                checked_patch = True
            if right != left:
                raise ValueError("edited checkpoint differs outside its registered BF16 word")
            position += len(left)
        if not checked_patch or variant.read(1):
            raise ValueError("checkpoint layout or length changed")


def qwen_checkpoint(registry, arm):
    if arm == "parent":
        return registry / "baselines/qwen-coder-instruct" / QWEN_REV
    return registry / "variants/qwen-coder-instruct" / f"rust-operator-{arm}-01"


def qwen(args, data, records, identity):
    parent = qwen_checkpoint(args.registry, "parent") / "model.safetensors"
    for arm, (expected, index, offset) in QWEN_ARMS.items():
        checkpoint = qwen_checkpoint(args.registry, arm)
        mounts, env, receipt, weights = released.model_mounts(args.venv, checkpoint, expected)
        if offset is not None:
            verify_checkpoint_delta(parent, weights, offset)
        if released.file_hash(parent) != released.BASELINE_WEIGHTS:
            raise ValueError("parent weight digest changed")
        command = ["/runtime/python/bin/python3.12", "-s", "/candidate/qwen_bridge.py", "predict",
                   "/checkpoint", "--probe", *map(str, PROBE_INDICES)]
        result, wall = released.run_sandbox(command, mounts, data, env)
        if released.file_hash(weights) != expected:
            raise ValueError("checkpoint changed during inference")
        receipt.update(identity, arm=arm, coordinate=index, bf16_byte_offset=offset,
                       parent_sha256=released.BASELINE_WEIGHTS, weight_sha256_rechecked=expected,
                       sandbox_wall_ns_including_model_load=wall,
                       runtime={"precision": "FP32", "threads": 6, "inter_op_threads": 1,
                                "attention": "causal SDPA", "max_batch": 8, "context_cap": 256, "cache": False})
        destination = args.output / arm
        destination.mkdir(mode=0o700)
        released.freeze_predictions(destination, records, result, receipt, PROBE_INDICES)


def dcoder(args, data, records, identity):
    parent = qwen_checkpoint(args.registry, "parent")
    mounts, env, _, _ = released.model_mounts(args.venv, parent, released.BASELINE_WEIGHTS)
    checkpoint = args.registry / "baselines/opendcoder" / DCODER_REV
    mounts, pin = released.dcoder_mounts(mounts, checkpoint)
    mounts.append((HERE / "dcoder_bridge.py", "/candidate/dcoder_bridge.py"))
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/dcoder_bridge.py"]
    raw, wall = released.run_sandbox(command, mounts, data, env)
    released.write_new(args.output / "native-raw.jsonl", raw)
    *rows, footer = released.decode_rows(raw)
    audit = footer["readback"]
    if (pin["revision"] != DCODER_REV or audit["threads"] != 6 or audit["inter_op_threads"] != 1
            or audit["observed_seam_attention_layers"] != list(range(24))
            or audit["audit_case"] != records[0]["id"] or audit["projection_zero_nonzero"] != 0
            or audit["projection_original_sha256"] != audit["projection_restored_sha256"]):
        raise ValueError("Open-dCoder intervention runtime readback was inconsistent")
    for question, row in zip(records, rows, strict=True):
        choices = question["choices"]
        if (row["id"] != question["id"] or tuple(row["arms"]) != DCODER_ARMS
                or not 0 < row["slot_index"] < row["tokens"] - 1 < 256
                or not 0 < row["changed_right_tokens"] <= row["retained_right_tokens"]
                or row["seam_max_logit_difference"] > 1e-4 or row["restore_max_logit_difference"] > 1e-4):
            raise ValueError(f"Open-dCoder structural control failed for {question['id']}")
        for arm in row["arms"].values():
            if (set(arm["logits"]) != set(choices) or any(not math.isfinite(x) for x in arm["logits"].values())
                    or arm["operator"] != max(choices, key=arm["logits"].__getitem__) or arm["forward_wall_ns"] <= 0):
                raise ValueError(f"invalid score for {question['id']}")
    if released.file_hash(checkpoint / "model.safetensors") != pin["files"]["model.safetensors"]:
        raise ValueError("Open-dCoder weights changed")
    released.write_new(args.output / "receipt.json", released.encode({
        **identity, "native_raw_sha256": sha256(raw).hexdigest(), "sandbox_wall_ns": wall, "checkpoint": pin,
        "readback": audit, "runtime": {"precision": "FP32", "threads": 6, "inter_op_threads": 1,
                                     "attention": "bidirectional SDPA", "context_cap": 256, "cache": False},
    }))


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("module", choices=("qwen", "dcoder"))
    for key in ("records", "registry", "venv", "output"):
        parser.add_argument("--" + key, required=True, type=Path)
    args = parser.parse_args()
    revision = subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip()
    sources = released.checked_sources(revision, extra=tuple(HERE / name for name in
                                       ("infer.py", "dcoder_bridge.py", "cohort.json", "protocol.md")))
    cohort = json.loads((HERE / "cohort.json").read_bytes())
    data, records = released.read_records(args.records, labeled=False)
    if sha256(data).hexdigest() != cohort["cases_sha256"] or [row["id"] for row in records] != cohort["ordered_case_ids"]:
        raise ValueError("candidate input disagrees with the frozen cohort")
    identity = {"git_commit": revision, "sources_sha256": sources, "records_sha256": cohort["cases_sha256"],
                "cases": len(records)}
    args.output.mkdir(mode=0o700)
    (qwen if args.module == "qwen" else dcoder)(args, data, records, identity)


if __name__ == "__main__":
    main()
