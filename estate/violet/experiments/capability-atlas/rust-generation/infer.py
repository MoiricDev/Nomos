"""Bind one native generation's answer-free inputs, checkpoints and token outputs."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "experiments/inference-cpu/composition"))
import models_run as released

QWEN = "qwen-coder-instruct"
DCODER = "opendcoder"
QWEN_REV = "ea3f2471cf1b1f0db85067f1ef93848e38e88c25"
DCODER_REV = "d0d86d5b99960c05258bb1f8265dd91564dbac67"


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("model", choices=(QWEN, DCODER))
    for name in ("public", "registry", "venv", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    revision = subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip()
    sources = released.checked_sources(revision, extra=tuple(HERE / name for name in
                                       ("bridge.py", "infer.py", "grade.py", "cohort.json", "protocol.md")))
    cohort = json.loads((HERE / "cohort.json").read_bytes())
    data = released.safe_read(args.public, 65536)
    questions = released.decode_rows(data)
    if (sha256(data).hexdigest() != cohort["public_sha256"]
            or [row["id"] for row in questions] != cohort["ordered_case_ids"]
            or any(set(row) != {"id", "prompt"} for row in questions)):
        raise ValueError("public source differs from the frozen cohort")
    qwen_checkpoint = args.registry / "baselines" / QWEN / QWEN_REV
    mounts, env, identity, weights = released.model_mounts(args.venv, qwen_checkpoint, released.BASELINE_WEIGHTS)
    pin = {"revision": QWEN_REV, "files": identity["checkpoint_sha256"]}
    if args.model == DCODER:
        checkpoint = args.registry / "baselines" / DCODER / DCODER_REV
        mounts, pin = released.dcoder_mounts(mounts, checkpoint)
        weights = checkpoint / "model.safetensors"
    args.output.mkdir(mode=0o700)
    mounts.append((HERE / "bridge.py", "/candidate/bridge.py"))
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/bridge.py", args.model]
    raw, wall = released.run_sandbox(command, mounts, data, env)
    released.write_new(args.output / "native-output.jsonl", raw)
    *predictions, footer = released.decode_rows(raw)
    readback = footer["readback"]
    if readback["model"] != args.model or (readback["threads"], readback["interop_threads"]) != (6, 1):
        raise ValueError("unexpected native runtime identity")
    for row, item in zip(questions, predictions, strict=True):
        token_ids = item["generated_token_ids"]
        if (item["id"] != row["id"] or item["source_prompt_sha256"] != sha256(row["prompt"].encode()).hexdigest()
                or not 0 < item["prompt_tokens"] <= 256 or not 0 < len(token_ids) <= 128
                or any(type(token) is not int or not 0 <= token < 151936 for token in token_ids)
                or not isinstance(item["text"], str) or not 0 <= item["remaining_masks"] <= len(token_ids)):
            raise ValueError(f"invalid native completion evidence for {row['id']}")
    if released.file_hash(weights) != pin["files"]["model.safetensors"]:
        raise ValueError("native execution changed stored weights")
    decoder = ({"algorithm": "autoregressive greedy", "max_new_tokens": 128, "cache": True}
               if args.model == QWEN else {"algorithm": "released masked diffusion (entropy)", "tail_tokens": 128,
                                         "steps": 16, "temperature": 0.0, "alg_temp": 0.0, "top_k": 500})
    receipt = {"git_commit": revision, "sources_sha256": sources, "checkpoint": pin, "readback": readback,
               "public_sha256": cohort["public_sha256"], "predictions_sha256": sha256(raw).hexdigest(),
               "sandbox_seconds_including_load": wall / 1e9, "decoder": decoder}
    released.write_new(args.output / "receipt.json", released.encode(receipt))


if __name__ == "__main__":
    main()
