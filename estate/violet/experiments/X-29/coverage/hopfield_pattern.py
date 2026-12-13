#!/usr/bin/env python3
"""Compare the official Hopfield bit-pattern notebook configurations on CPU."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import time

from arc_vsa import RUNTIME, digest, git_tree_digests, save

REVISION = "f56f929c95b77a070ae675ea4f56b6d54d36e730"
EPOCHS = 8


def native(output):
    import torch
    from hflayers import Hopfield, HopfieldLayer, HopfieldPooling
    from hflayers.auxiliary.data import BitPatternSet
    from torch.nn import Flatten, Linear, Sequential, functional
    from torch.utils.data import DataLoader, SubsetRandomSampler

    torch.set_num_threads(2)
    dataset = BitPatternSet(num_bags=2048, num_instances=16, num_signals=8,
                            num_signals_per_bag=1, num_bits=8)
    train_ids = range(256, 1792)
    dev_ids = (0, 1, 2, 3, 1792, 1793, 1794, 1795)
    data = torch.stack([dataset[index]["data"] for index in dev_ids])
    target = torch.stack([dataset[index]["target"] for index in dev_ids])
    training_bags = dataset.bags[256:1792]
    training_labels = dataset.targets[256:1792]
    patterns = training_bags.view(-1, 8).unique(dim=0).float()
    observed = [{tuple(pattern) for pattern in training_bags[training_labels == label].view(-1, 8).tolist()}
                for label in (0, 1)]
    signals = observed[1] - observed[0]
    control = [int(any(tuple(pattern) in signals for pattern in bag)) for bag in data.tolist()]
    save(output / "cases.json", [{"bag": key, "instances": bag}
                                 for key, bag in zip(dev_ids, data.tolist(), strict=True)])
    options = {"hidden_size": 8, "num_heads": 8, "update_steps_max": 3, "scaling": 0.25, "dropout": 0.5}
    builders = {
        "hopfield": lambda: Hopfield(input_size=8),
        "hopfield_adapted": lambda: Hopfield(input_size=8, **options),
        "pooling": lambda: HopfieldPooling(input_size=8),
        "pooling_adapted": lambda: HopfieldPooling(input_size=8, **options),
        "lookup": lambda: HopfieldLayer(input_size=8, quantity=len(patterns)),
        "lookup_adapted": lambda: HopfieldLayer(
            input_size=8, quantity=len(patterns), lookup_weights_as_separated=True,
            lookup_targets_as_trainable=False, normalize_stored_pattern_affine=True,
            normalize_pattern_projection_affine=True,
        ),
    }
    metrics = {}
    for arm, build in builders.items():
        torch.manual_seed(42)
        layer = build()
        if arm == "lookup_adapted":
            with torch.no_grad():
                layer.lookup_weights[:] = patterns.unsqueeze(0)
        per_instance = not arm.startswith("pooling")
        projection = Linear(layer.output_size * (dataset.num_instances if per_instance else 1), 1)
        tail = (Flatten(), projection) if per_instance else (projection,)
        model = Sequential(layer, *tail, Flatten(start_dim=0))
        optimizer = torch.optim.AdamW(model.parameters(), lr=0.001)
        sampler = SubsetRandomSampler(train_ids, generator=torch.Generator().manual_seed(42))
        train = DataLoader(dataset=dataset, batch_size=32, sampler=sampler)
        started = time.perf_counter()
        for _ in range(EPOCHS):
            for batch in train:
                optimizer.zero_grad()
                loss = functional.binary_cross_entropy_with_logits(model(batch["data"]), batch["target"])
                assert torch.isfinite(loss)
                loss.backward()
                torch.nn.utils.clip_grad_norm_(model.parameters(), max_norm=1.0, norm_type=2)
                optimizer.step()
        train_seconds = time.perf_counter() - started
        model.eval()
        with torch.no_grad():
            logits = model(data)
        path = output / f"{arm}-predictions.json"
        save(path, {"bag_ids": dev_ids, "logits": logits.tolist()})
        metrics[arm] = {
            "correct": int((logits.sigmoid().round() == target).sum()),
            "mean_binary_cross_entropy": float(functional.binary_cross_entropy_with_logits(logits, target)),
            "prediction_sha256": digest(path), "train_seconds": train_seconds,
        }
    save(output / "result.json", {
        "bags": len(dev_ids), "training_epochs": EPOCHS, "targets": target.tolist(), "arms": metrics,
        "set_control_correct": sum(actual == expected for actual, expected in zip(control, target.tolist(), strict=True)),
        "set_control_inferred_signal_count": len(signals),
    })


def main():
    if sys.argv[1:] == ["native"]:
        native(Path("/outputs"))
        return 0
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(mode=0o700)
    source = args.inputs / "hopfield-src"
    tree = args.inputs / "sources/hopfield-tree.json"
    metadata = json.loads(tree.read_text())
    relative = {record["path"] for record in metadata["tree"]
                if record["type"] == "blob" and record["path"].startswith("hflayers/") and record["path"].endswith(".py")}
    relative.add("examples/bit_pattern/bit_pattern_demo.ipynb")
    staged = git_tree_digests(tree, source, (source / path for path in relative), REVISION)
    invocation = [
        "/usr/bin/timeout", "--kill-after=2", "150", "/usr/bin/bwrap",
        "--unshare-all", "--unshare-user", "--disable-userns", "--die-with-parent",
        "--new-session", "--clearenv", "--cap-drop", "ALL", "--dev", "/dev",
        "--tmpfs", "/tmp", "--setenv", "HOME", "/tmp", "--setenv", "CUDA_VISIBLE_DEVICES", "",
        "--setenv", "PYTHONPATH", "/packages:/source:/app", "--setenv", "OMP_NUM_THREADS", "2",
        "--ro-bind", "/usr/lib64", "/lib64",
        "--ro-bind", str(RUNTIME / "python/cpython-3.12-linux-x86_64-gnu"), "/runtime",
        "--ro-bind", str(RUNTIME / "venv/lib/python3.12/site-packages"), "/packages",
        "--ro-bind", str(source / "hflayers"), "/source/hflayers",
        "--ro-bind", str(Path(__file__).resolve().parent), "/app",
        "--bind", str(args.output), "/outputs", "--remount-ro", "/", "--chdir", "/tmp",
        "--", "/runtime/bin/python3.12", "-Bs", "/app/hopfield_pattern.py", "native",
    ]
    save(args.output / "inputs.json", {"source_revision": REVISION, "source_sha256": staged,
                                     "runner_sha256": digest(Path(__file__)), "command": invocation})
    return subprocess.run(invocation, env={}, stdin=subprocess.DEVNULL).returncode


if __name__ == "__main__":
    sys.exit(main())
