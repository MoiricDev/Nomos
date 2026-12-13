"""Bind direct Qwen predictions to the pinned model and public CLadder input."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

from run_offline import requests, encode

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "experiments/inference-cpu/composition"))
import models_run as released

INSTRUCT_PINS = HERE / "qwen-instruct-pins.json"
INSTRUCTION = "Answer the question using only the hypothetical world and supplied evidence. Answer Yes or No."


def run(source, venv, model, output, instruct):
    revision = subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip()
    sources = released.checked_sources(revision, extra=(HERE / "direct.py", HERE / "direct_bridge.py", HERE / "run_offline.py", INSTRUCT_PINS))
    cases = list(requests(source))
    prompts = []
    for ident, packet in cases:
        text = "\n\n".join((INSTRUCTION, *packet.decode().split("\0")))
        if len(text.encode()) > 32768:
            raise ValueError(f"request exceeds cap: {ident}")
        prompts.append(text)
    data = b"".join(map(encode, prompts))
    if not data:
        raise ValueError("empty panel")
    output.mkdir(mode=0o700)
    mounts, environment, identity, weights = released.model_mounts(venv, model, released.BASELINE_WEIGHTS)
    weight_hash = released.BASELINE_WEIGHTS
    mounts.append((HERE / "direct_bridge.py", "/candidate/direct_bridge.py"))
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/direct_bridge.py"]
    if instruct:
        pin = json.loads(INSTRUCT_PINS.read_bytes())
        inputs = {name: (instruct / name).resolve(strict=True) for name in pin["files"]}
        if any(released.file_hash(path) != pin["files"][name] for name, path in inputs.items()):
            raise ValueError("checkpoint file differs from its frozen Qwen2.5-1.5B-Instruct identity")
        mounts = [(path, target) for path, target in mounts if not target.startswith("/checkpoint/")]
        mounts.extend((path, f"/checkpoint/{name}") for name, path in inputs.items())
        identity.update(checkpoint_revision=pin["revision"], checkpoint_sha256=pin["files"])
        weights, weight_hash = inputs["model.safetensors"], pin["files"]["model.safetensors"]
        command.append("instruct")
    raw, wall = released.run_sandbox(command, mounts, data, environment)
    load, *predictions = [json.loads(row) for row in raw.splitlines()]
    if released.file_hash(weights) != weight_hash or len(predictions) != len(cases):
        raise ValueError("checkpoint identity or input denominator changed")
    rows = []
    for (ident, _packet), prompt, record in zip(cases, prompts, predictions, strict=True):
        if record["prompt_sha256"] != sha256(prompt.encode()).hexdigest() or record["direct"] not in ("yes", "no", "error:context", "error:timeout"):
            raise ValueError("invalid direct prediction")
        rows.append(encode({"id": ident, **record}))
    frozen = b"".join(rows)
    released.write_new(output / "predictions.jsonl", frozen)
    result = {**identity, "sources": sources, "projection_sha256": released.file_hash(source),
              "predictions_sha256": sha256(frozen).hexdigest(), "sandbox_wall_ns": wall,
              "model_setup": load, "cases": len(cases), "max_request_bytes": max(len(prompt.encode()) for prompt in prompts)}
    released.write_new(output / "inference.json", encode(result))
    print(json.dumps(result, sort_keys=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("source", "venv", "model", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--instruct", type=Path)
    args = parser.parse_args()
    run(args.source, args.venv, args.model, args.output, args.instruct)


if __name__ == "__main__":
    main()
