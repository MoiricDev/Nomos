"""Freeze independently gradeable Rust proposals from the two released checkpoints."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryFile
from time import monotonic_ns


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "experiments/inference-cpu/composition"))
import models_run as released
from run import sandbox_argv

QWEN = "qwen-coder-instruct"
DCODER = "opendcoder"
MODELS = (QWEN, DCODER)
QWEN_REV = "ea3f2471cf1b1f0db85067f1ef93848e38e88c25"
DCODER_REV = "d0d86d5b99960c05258bb1f8265dd91564dbac67"
GENERATION_CAP = {"function": 192, "program": 320}
PROMPT_CAP = 768
ID = re.compile(r"[A-Za-z0-9_-]{1,120}")
FENCE = re.compile(r"\A[ \t\r\n]*```(?:rust|rs)?[ \t]*\r?\n")
FENCE_END = re.compile(r"^[ \t]*```[ \t]*\r?$", re.M)


def digest(data):
    return sha256(data).hexdigest()


def encode(value):
    return released.encode(value)


def read_public(path, expected):
    data = released.safe_read(path, 256 * 1024)
    if digest(data) != expected:
        raise ValueError("frozen public coding projection changed")
    cases = released.decode_rows(data)
    seen = set()
    for case in cases:
        if (type(case) is not dict or set(case) != {"id", "kind", "prompt"}
                or any(type(value) is not str for value in case.values())
                or not ID.fullmatch(case["id"]) or case["id"] in seen
                or case["kind"] not in GENERATION_CAP or not case["prompt"].strip()
                or (case["kind"] == "function" and not case["prompt"].rstrip().endswith("{"))):
            raise ValueError("invalid or duplicate public coding case")
        seen.add(case["id"])
    return cases


def code_from(model, case, text):
    opening = FENCE.match(text)
    if opening:
        text = text[opening.end():]
        closing = FENCE_END.search(text)
        if closing:
            text = text[:closing.start()]
    if model == DCODER and case["kind"] == "function":
        # Match the published MultiPL-E completion stop at the first unindented closing brace.
        body = text.split("\n}", 1)[0]
        return case["prompt"] + body + "\n}\n"
    return text


def mounts_for(model, registry, venv):
    qwen = registry / "baselines" / QWEN / QWEN_REV
    mounts, env, runtime, weights = released.model_mounts(venv, qwen, released.BASELINE_WEIGHTS)
    pin = {"revision": QWEN_REV, "files": runtime["checkpoint_sha256"]}
    if model == DCODER:
        checkpoint = registry / "baselines" / DCODER / DCODER_REV
        mounts, pin = released.dcoder_mounts(mounts, checkpoint)
        if pin["revision"] != DCODER_REV:
            raise ValueError("Open-dCoder checkpoint revision changed")
        weights = checkpoint / "model.safetensors"
    mounts.append((HERE / "model_bridge.py", "/candidate/x32_bridge.py"))
    runtime_identity = {key: runtime[key] for key in ("python_binary_sha256", "python_package_lock_sha256")}
    return mounts, env, pin, weights, runtime_identity


def run_native(command, mounts, public, environment):
    argv = sandbox_argv(command, mounts, environment=environment, dev_null=True)
    argv[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
    start = monotonic_ns()
    with TemporaryFile() as stdout, TemporaryFile() as stderr:
        result = subprocess.run(argv, input=public, stdout=stdout, stderr=stderr, env={}, timeout=600)
        elapsed = monotonic_ns() - start
        stderr.seek(0)
        diagnostic = stderr.read(16384).decode(errors="replace")
        if result.returncode:
            raise ValueError(f"offline native model exited {result.returncode}: {diagnostic}")
        stdout.seek(0)
        output = stdout.read(1024 * 1024 + 1)
    if len(output) > 1024 * 1024:
        raise ValueError("offline native model exceeded its output byte limit")
    return output, elapsed


def run_model(model, cases, registry, venv, output):
    output.mkdir(mode=0o700)
    mounts, environment, pin, weights, runtime_identity = mounts_for(model, registry, venv)
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/x32_bridge.py", model]
    public = b"".join(map(encode, cases))
    released.write_new(output / "public.jsonl", public)
    raw, wall = run_native(command, mounts, public, environment)
    released.write_new(output / "native.jsonl", raw)
    if released.file_hash(weights) != pin["files"]["model.safetensors"]:
        raise ValueError("checkpoint weights changed during proposal generation")
    *rows, footer = released.decode_rows(raw)
    runtime = footer["runtime"]
    if runtime["model"] != model or (runtime["threads"], runtime["interop_threads"]) != (6, 1):
        raise ValueError("model sandbox runtime differs from its registered settings")
    candidates = output / "candidates"
    candidates.mkdir(mode=0o700)
    index = {}
    for case, row in zip(cases, rows, strict=True):
        case_id, kind = case["id"], case["kind"]
        if (row["id"] != case_id or row["kind"] != kind
                or row["prompt_sha256"] != digest(case["prompt"].encode())):
            raise ValueError(f"model response does not match public case {case_id}")
        if row["status"] == "prompt_token_cap" and row["prompt_tokens"] > PROMPT_CAP:
            index[case_id] = {"status": "unavailable", "reason": row["status"], "prompt_tokens": row["prompt_tokens"]}
            continue
        tokens = row["generated_token_ids"]
        if (row["status"] != "generated" or not 0 < row["prompt_tokens"] <= PROMPT_CAP
                or not 0 < len(tokens) <= GENERATION_CAP[kind]
                or (model == DCODER and len(tokens) != GENERATION_CAP[kind])
                or any(type(token) is not int or not 0 <= token < 151936 for token in tokens)
                or not 0 <= row["remaining_masks"] <= row["decoded_token_count"] <= len(tokens)
                or not isinstance(row["text"], str)
                or any(row[key] <= 0 for key in ("generation_wall_ns", "generation_cpu_ns"))):
            raise ValueError(f"malformed native generation trace for {case_id}")
        source = code_from(model, case, row["text"])
        payload = encode({"id": case_id, "kind": kind, "source": source})
        released.write_new(candidates / f"{case_id}.json", payload)
        index[case_id] = {
            "status": "delivered", "candidate_sha256": digest(payload), "source_sha256": digest(source.encode()),
            "generated_tokens": len(tokens), "prompt_tokens": row["prompt_tokens"],
            "decoded_token_count": row["decoded_token_count"], "remaining_masks": row["remaining_masks"],
            "generation_wall_ns": row["generation_wall_ns"], "generation_cpu_ns": row["generation_cpu_ns"],
        }
    return {
        "checkpoint": pin, "runtime": runtime | runtime_identity, "native_sha256": digest(raw),
        "inference_input_sha256": digest(public), "model_requests": len(cases), "checkpoint_loads": 1,
        "sandbox_wall_ns": wall, "cases": index,
    }


def freeze(args):
    cases = read_public(args.public, args.public_sha256)
    revision = subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip()
    sources = released.checked_sources(revision, extra=(HERE / "propose.py", HERE / "model_bridge.py"))
    args.output.mkdir(mode=0o700)
    models = MODELS if args.model == "both" else (args.model,)
    arms = {}
    for model in models:
        arm = run_model(model, cases, args.registry, args.venv, args.output / model)
        released.write_new(args.output / model / "receipt.json", encode(arm))
        arms[model] = arm
        print(f"{model}: {arm['model_requests']} requests, {arm['sandbox_wall_ns'] / 1e9:.2f}s sandbox wall", flush=True)
    receipt = {
        "schema": "violet/x32-coding-proposals/v1", "git_commit": revision, "source_sha256": sources,
        "public_sha256": args.public_sha256, "ordered_ids": [case["id"] for case in cases], "arms": arms,
        "generation_policy": {"prompt_cap": PROMPT_CAP, "new_tokens": GENERATION_CAP,
                              "qwen": "greedy autoregressive with KV cache",
                              "opendcoder": "entropy diffusion, 16 steps, temperature 0, top-k 500"},
    }
    released.write_new(args.output / "receipt.json", encode(receipt))


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--model", choices=(*MODELS, "both"), default="both")
    parser.add_argument("--public-sha256", required=True)
    for name in ("public", "registry", "venv", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    freeze(parser.parse_args())


if __name__ == "__main__":
    main()
