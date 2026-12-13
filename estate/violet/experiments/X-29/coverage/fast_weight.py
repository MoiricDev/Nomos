#!/usr/bin/env python3
"""Run the authored additive and delta recall models at a fixed development budget."""

import argparse
from pathlib import Path
import subprocess
import sys
import time

from arc_vsa import RUNTIME, digest, git_tree_digests, save

REVISION = "ebe13ea2e6409da91d12d22175f4f6efe8bf2f0a"
MODULES = ("lib", "linearAttention", "associativeRetrievalDataset")
STEPS = 512
SEQUENCES = 8


def native(output):
    import numpy as np
    import torch
    from associativeRetrievalDataset import DataLoader
    from linearAttention import PrefixSumLinearAttentionModel

    # NumPy 1.17's np.int was an alias of int and was used for vocabulary indices.
    np.int = int
    torch.set_num_threads(2)
    loader = DataLoader(seq_len=40, n_keys=20, n_values=20, replace=True)
    np.random.seed(20261120)
    development = [loader.get_all_queries("cpu") for _ in range(SEQUENCES)]
    source_cases = []
    truth = []
    for source, queries, target in development:
        keys, values = source[0].tolist()
        latest = dict(zip(keys, values, strict=True))
        observed = [latest[key] for key in queries.flatten().tolist()]
        assert observed == target.flatten().tolist()
        truth.append(observed)
        source_cases.append({"keys": keys, "values": values, "queries": queries.flatten().tolist()})
    save(output / "cases.json", source_cases)
    rows = []
    fingerprints = {}
    for rule in ("sum", "ours"):
        torch.manual_seed(1)
        np.random.seed(1)
        model = PrefixSumLinearAttentionModel(44, 64, 20, 20, "dpfp", rule, arg=1)
        optimizer = torch.optim.Adam(model.parameters(), lr=0.001)
        started = time.perf_counter()
        for step in range(STEPS):
            source, queries, target = loader.get_batch(32, "cpu")
            loss = 0.5 * (model(source, queries) - model.embeddingV(target[:, 0] - 20)).square().sum(dim=1).mean()
            if not torch.isfinite(loss):
                raise RuntimeError(f"Non-finite {rule} training loss at step {step + 1}")
            optimizer.zero_grad()
            loss.backward()
            optimizer.step()
        training_seconds = time.perf_counter() - started
        model.eval()
        predictions = []
        with torch.no_grad():
            for source, queries, _ in development:
                predictions.append(model(source, queries).tolist())
        path = output / f"{rule}-predictions.json"
        save(path, predictions)
        fingerprints[rule] = digest(path)
        for index, (answers, raw) in enumerate(zip(truth, predictions, strict=True)):
            scores = torch.tensor(raw)
            assert torch.isfinite(scores).all()
            expected = torch.tensor(answers) - 20
            target = model.embeddingV(expected)
            rows.append({"arm": rule, "sequence": index, "queries": len(answers),
                         "exact": int((scores.argmax(dim=1) == expected).sum()),
                         "half_sse": float((0.5 * (scores - target).square().sum()).detach()),
                         "training_seconds": training_seconds})
    save(output / "result.json", {"prediction_sha256": fingerprints,
                                 "control_exact": sum(map(len, truth)), "rows": rows,
                                 "training_steps_per_arm": STEPS,
                                 "training_sequence_length": loader.seq_len,
                                 "evaluation_sequence_length": len(source_cases[0]["keys"])})


def main():
    if sys.argv[1:] == ["native"]:
        native(Path("/outputs"))
        return 0
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(mode=0o700)
    source = args.inputs / "fastweight-src"
    tree_file = args.inputs / "sources/fastweight-tree.json"
    files = (source / "synthetic" / f"{name}.py" for name in MODULES)
    staged = git_tree_digests(tree_file, source, files, REVISION)
    invocation = [
        "/usr/bin/timeout", "--kill-after=2", "150", "/usr/bin/bwrap",
        "--unshare-all", "--unshare-user", "--disable-userns", "--die-with-parent",
        "--new-session", "--clearenv", "--cap-drop", "ALL", "--dev", "/dev",
        "--tmpfs", "/tmp", "--setenv", "HOME", "/tmp", "--setenv", "CUDA_VISIBLE_DEVICES", "",
        "--setenv", "PYTHONPATH", "/packages:/source:/app", "--setenv", "OMP_NUM_THREADS", "2",
        "--ro-bind", "/usr/lib64", "/lib64",
        "--ro-bind", str(RUNTIME / "python/cpython-3.12-linux-x86_64-gnu"), "/runtime",
        "--ro-bind", str(RUNTIME / "venv/lib/python3.12/site-packages"), "/packages",
        "--ro-bind", str(source / "synthetic"), "/source",
        "--ro-bind", str(Path(__file__).resolve().parent), "/app",
        "--bind", str(args.output), "/outputs", "--remount-ro", "/", "--chdir", "/tmp",
        "--", "/runtime/bin/python3.12", "-Bs", "/app/fast_weight.py", "native",
    ]
    save(args.output / "inputs.json", {"source_revision": REVISION, "source_sha256": staged,
                                     "runner_sha256": digest(Path(__file__)), "command": invocation})
    return subprocess.run(invocation, env={}, stdin=subprocess.DEVNULL).returncode


if __name__ == "__main__":
    sys.exit(main())
