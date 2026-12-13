#!/usr/bin/env python3
"""Run NCM inference with read-only public inputs and an isolated CPU runtime."""

import argparse
from pathlib import Path
import subprocess


DEFAULT_REGISTRY = Path("/data/violet/public-models")
DEFAULT_RUNTIME = Path("/data/violet/composite-v1/proposals/upstream")
PUBLIC_REVISION = "d342ce8aaea58830eef3b8ad473664673e41f692"
NCM_REVISION = "c70274273f489abc73832b2b98584a8483b6b203"
GPT2_REVISION = "607a30d783dfa663caf39e06633721c8d4cfcd7e"
WEIGHTS = {
    "xsum": ("ncm-xsum", "xsum"),
    "tinystories": ("ncm-tinystories", "tinystories"),
    "sudoku": ("ncm-sudoku-easy", "sudoku/easy"),
}


def isolated_command(args, *, measurement=None):
    registry, runtime = args.registry, args.runtime
    identifier, model_path = WEIGHTS[args.model]
    source = registry / "implementations/HazyResearch/ncm" / NCM_REVISION
    weights = registry / "baselines" / identifier / PUBLIC_REVISION / model_path
    executable = Path(__file__).resolve().parent
    args.output_directory.mkdir(mode=0o700)
    command = [
        "/usr/bin/timeout", "--kill-after=2", str(args.timeout),
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns", "--die-with-parent",
        "--new-session", "--clearenv", "--cap-drop", "ALL",
        "--ro-bind", "/usr/lib64", "/lib64", "--dev", "/dev",
        "--size", str(16 * 1024 * 1024), "--tmpfs", "/tmp",
        "--setenv", "HOME", "/tmp", "--setenv", "LANG", "C.UTF-8",
        "--setenv", "PYTHONPATH", "/runtime/extras:/runtime/packages",
        "--setenv", "TOKENIZERS_PARALLELISM", "false",
        "--setenv", "CUDA_VISIBLE_DEVICES", "",
    ]
    mounts = [
        (runtime / "python/cpython-3.12-linux-x86_64-gnu", "/runtime/python"),
        (runtime / "venv/lib/python3.12/site-packages", "/runtime/packages"),
        (registry / "runtime/ncm-extras", "/runtime/extras"),
        (args.cases.resolve(strict=True), "/inputs/cases.jsonl"),
        (weights, "/inputs/model"),
        (executable, "/app"),
    ]
    if measurement is not None:
        script, _ = measurement
        mounts.append((script, "/measurement/runner.py"))
    for component in ("models", "tokenization", "utils", "config/eval", "scripts/eval_shard.py"):
        mounts.append((source / component, "/inputs/ncm-source/" + component))
    extra = []
    if args.model == "xsum":
        gpt2 = registry / "baselines/gpt2" / GPT2_REVISION
        for name in ("config.json", "merges.txt", "tokenizer.json", "tokenizer_config.json", "vocab.json"):
            mounts.append((gpt2 / name, "/inputs/gpt2/" + name))
        extra += ["--gpt2-tokenizer", "/inputs/gpt2"]
    for local, remote in mounts:
        command.extend(("--ro-bind", str(local), remote))
    command += ["--bind", str(args.output_directory.resolve()), "/outputs",
                "--remount-ro", "/", "--chdir", "/tmp", "--",
                "/runtime/python/bin/python3.12", "-B", "-s"]
    if measurement is not None:
        _, settings = measurement
        command += ["/measurement/runner.py", "measure", *settings]
    elif args.mode == "direct":
        command += ["/app/upstream.py", "--output", "/outputs/native.jsonl"]
    elif args.mode == "observe":
        command += ["/app/observe.py", "--output", "/outputs/observations.json"]
    else:
        command += ["/app/predict.py", "--output", "/outputs/predictions.jsonl", "--trace", "/outputs/trace.jsonl"]
    command += ["--model", args.model, "--implementation", "/inputs/ncm-source",
                "--weights", "/inputs/model", "--cases", "/inputs/cases.jsonl", *extra]
    if measurement is None:
        command += ["--batch-size", str(args.batch_size)]
    if args.threads is not None:
        command += ["--threads", str(args.threads)]
    return command


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("adapter", "direct", "observe"))
    parser.add_argument("model", choices=WEIGHTS)
    parser.add_argument("cases", type=Path)
    parser.add_argument("output_directory", type=Path, help="Fresh directory for predictions and trace")
    parser.add_argument("--registry", type=Path, default=DEFAULT_REGISTRY)
    parser.add_argument("--runtime", type=Path, default=DEFAULT_RUNTIME)
    parser.add_argument("--batch-size", type=int, default=16)
    parser.add_argument("--timeout", type=int, default=180)
    parser.add_argument("--threads", type=int, help="PyTorch intra-op CPU threads for adapter inference (default: 4)")
    args = parser.parse_args()
    if args.mode == "direct" and args.model == "sudoku":
        parser.error("Upstream direct parity is implemented for XSum and TinyStories")
    if args.timeout < 1 or args.batch_size < 1 or (args.threads is not None and args.threads < 1):
        parser.error("--timeout, --batch-size and --threads must be positive")
    if args.threads is not None and args.mode != "adapter":
        parser.error("--threads is available in adapter mode")
    command = isolated_command(args)
    return subprocess.run(command, env={}, stdin=subprocess.DEVNULL).returncode


if __name__ == "__main__":
    raise SystemExit(main())
