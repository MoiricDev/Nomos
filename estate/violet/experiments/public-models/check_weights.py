#!/usr/bin/env python3
"""Open each imported weight container on CPU and count its stored tensor entries."""
import argparse
import json
from pathlib import Path

import numpy as np
import torch
from safetensors import safe_open

from registry import CATALOG, DEFAULT_ROOT, baseline


def tensors(value):
    if isinstance(value, torch.Tensor):
        yield value
    elif isinstance(value, dict):
        for child in value.values():
            yield from tensors(child)
    elif isinstance(value, (tuple, list)):
        for child in value:
            yield from tensors(child)


def count(path):
    if path.suffix == ".safetensors":
        with safe_open(str(path), framework="pt", device="cpu") as handle:
            return len(handle.keys())
    if path.suffix == ".npz":
        with np.load(path, allow_pickle=False) as archive:
            return sum(archive[key].size > 0 for key in archive)
    value = torch.load(path, map_location="cpu", weights_only=True)
    return sum(1 for tensor in tensors(value) if tensor.numel())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    results = {}
    for bundle in json.loads(CATALOG.read_text())["bundles"]:
        records = {}
        for file in bundle["files"]:
            path = baseline(args.root, bundle) / file["path"]
            if path.suffix not in {".safetensors", ".npz", ".pt", ".pth", ".bin"} and path.name not in {"checkpoint", "checkpoint_37"}:
                continue
            n = int(count(path))
            if n == 0:
                raise ValueError(f"No stored tensors in {path}")
            records[file["path"]] = n
        if not records:
            raise ValueError(f"No weight file recognized for {bundle['id']}")
        results[bundle["id"]] = records
        print(bundle["id"], records, flush=True)
    if args.output:
        with args.output.open("x") as handle:
            json.dump(results, handle, indent=2)
            handle.write("\n")


if __name__ == "__main__":
    main()
