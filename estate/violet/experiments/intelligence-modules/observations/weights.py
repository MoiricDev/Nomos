#!/usr/bin/env python3
"""Inventory and observe every native tensor in Violet's pinned catalog."""
import argparse
from collections import Counter, defaultdict
from hashlib import sha256
from math import fsum, sqrt
import json
from pathlib import Path
import re
import subprocess
import sys
from zipfile import is_zipfile

import numpy as np
from safetensors import safe_open
import torch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "public-models"))
from registry import DEFAULT_ROOT, baseline, verify

CHUNK = 1 << 20
FORMATS = {".pt": "pytorch", ".pth": "pytorch", ".bin": "pytorch",
           ".safetensors": "safetensors", ".npz": "numpy-npz"}
CHECKPOINT_NAMES = {"checkpoint", "checkpoint_37"}
BASENAMES = {"TRM-Att-PPBench.pt": "attention-ppbench",
             "TRM-MLP-Sudoku-Extreme.pt": "mlp-sudoku-extreme",
             "checkpoints/graph-coloring-8/model/model.npz": "graph-coloring"}
METHOD = {
    "coverage": "Every stored tensor entry, including buffers. Accounting is by entry.",
    "tensor_digest": "SHA-256 of complete C-order logical bytes in native dtype on little-endian host.",
    "numerical_reduction": "All entries scanned in fixed chunks. Finite values accumulated at binary64 precision.",
    "bf16": "Original BF16 bits hashed. BF16 values widen losslessly through binary32 to binary64 for reduction.",
    "nonfinite": "NaN and signed infinities are counted and excluded from finite reductions.",
    "tied": "Torch exact-view aliases and shared backing storages are recorded separately from config-declared aliases.",
    "statistics": "Entrypoint role and trainable status are unknown unless established by architecture or config.",
    "timing": "Static checkpoint inventory. No inference timings or workload observations.",
}


def walk_torch(value, locator=()):
    if isinstance(value, torch.Tensor):
        yield locator, value
    elif isinstance(value, dict):
        for key, child in sorted(value.items(), key=lambda item: str(item[0])):
            yield from walk_torch(child, (*locator, key))
    elif isinstance(value, (tuple, list)):
        for index, child in enumerate(value):
            yield from walk_torch(child, (*locator, index))


def native_tensors(path, fmt):
    if fmt == "pytorch":
        # Honor the existing weight-only CPU reader and keep zip-backed storage mapped.
        state = torch.load(path, map_location="cpu", weights_only=True, mmap=is_zipfile(path))
        yield from walk_torch(state)
    elif fmt == "safetensors":
        with safe_open(str(path), framework="pt", device="cpu") as handle:
            for key in sorted(handle.keys()):
                yield (key,), handle.get_tensor(key)
    elif fmt == "numpy-npz":
        with np.load(path, allow_pickle=False) as archive:
            for key in sorted(archive.files):
                yield (key,), archive[key]


def native_format(relative):
    path = Path(relative)
    return "pytorch" if path.name in CHECKPOINT_NAMES else FORMATS.get(path.suffix)


def checkpoint_id(bundle_id, relative, count):
    if count == 1:
        return bundle_id
    path = Path(relative)
    name = BASENAMES.get(relative)
    if name is None:
        name = path.stem if path.stem in {"generator", "tokenizer"} else path.parts[-2]
        if bundle_id == "cram":
            name = path.parts[1]
    return f"{bundle_id}/{name}"


def path_group(name):
    parts = name.split(".")
    while len(parts) > 1 and parts[0] in {"_orig_mod", "module", "model", "state_dict", "inner", "base_causallm"}:
        parts.pop(0)
    # Retain each numbered group and split transformer blocks by immediate component.
    for i, part in enumerate(parts[:-1]):
        if part.isdecimal():
            return ".".join(parts[:min(i + 2, len(parts) - 1)])
    return ".".join(parts[:-1][:2]) or parts[0]


def chunk_stats(values):
    finite = np.isfinite(values)
    if finite.all():
        nan = positive_infinity = negative_infinity = 0
    else:
        nan = int(np.count_nonzero(np.isnan(values)))
        positive_infinity = int(np.count_nonzero(np.isposinf(values)))
        negative_infinity = int(np.count_nonzero(np.isneginf(values)))
        values = values[finite]
    count = int(values.size)
    return {
        "finite_count": count,
        "nan_count": nan,
        "positive_infinity_count": positive_infinity,
        "negative_infinity_count": negative_infinity,
        "zero_count": count - int(np.count_nonzero(values)),
        "minimum": float(values.min()) if count else None,
        "maximum": float(values.max()) if count else None,
        "total": float(values.sum(dtype=np.float64)),
        "squares": float(np.square(values).sum(dtype=np.float64)),
    }


def reduce_stats(rows):
    keys = ("finite_count", "nan_count", "positive_infinity_count", "negative_infinity_count", "zero_count")
    stats = {key: sum(row[key] for row in rows) for key in keys}
    stats["nonfinite_count"] = sum(stats[key] for key in keys[1:4])
    stats["minimum"] = min((row["minimum"] for row in rows if row["finite_count"]), default=None)
    stats["maximum"] = max((row["maximum"] for row in rows if row["finite_count"]), default=None)
    stats["total"] = fsum(row["total"] for row in rows)
    stats["squares"] = fsum(row["squares"] for row in rows)
    count = stats["finite_count"]
    stats["mean"] = stats["total"] / count if count else None
    stats["rms"] = sqrt(stats["squares"] / count) if count else None
    stats["max_abs"] = max(abs(stats["minimum"]), abs(stats["maximum"])) if count else None
    return stats


def scan_tensor(locator, native, storage_names=None, view_names=None):
    name = ".".join(map(str, locator))
    aliases = {}
    if isinstance(native, torch.Tensor):
        if native.layout != torch.strided or native.is_quantized or native.is_complex():
            raise ValueError(f"Unsupported Torch storage or numerical type for {name}: {native.dtype}")
        dtype = str(native.dtype).removeprefix("torch.")
        if storage_names is not None and native.numel():
            storage = native.untyped_storage()
            # The address itself is process-specific. Persist a native path as its representative.
            key = storage.data_ptr()
            view = (key, dtype, native.storage_offset(), tuple(native.shape), native.stride())
            aliases = {"storage_group": storage_names.setdefault(key, name),
                       "exact_view_group": view_names.setdefault(view, name),
                       "storage_offset_elements": native.storage_offset(),
                       "storage_bytes": storage.nbytes(), "stride": list(native.stride())}
        elements = native.numel()
        element_bytes = native.element_size()
        flat = native.detach().contiguous().view(-1)
    else:
        if native.dtype.kind not in "biuf" or not native.dtype.isnative:
            raise ValueError(f"Unsupported NumPy dtype for {name}: {native.dtype}")
        dtype = native.dtype.name
        elements = int(native.size)
        element_bytes = native.itemsize
        flat = np.ascontiguousarray(native).reshape(-1)
    digest = sha256()
    samples = []
    for offset in range(0, elements, CHUNK):
        block = flat[offset:offset + CHUNK]
        if isinstance(block, torch.Tensor):
            digest.update(memoryview(block.view(torch.uint8).numpy()))
            if dtype == "bfloat16":
                block = block.float()
            block = block.numpy()
        else:
            digest.update(memoryview(block.view(np.uint8)))
        samples.append(chunk_stats(block.astype(np.float64, copy=False)))
    return {"name": name, "locator": list(locator), "group": path_group(name),
            "shape": list(native.shape), "dtype": dtype, "element_count": elements,
            "stored_bytes": elements * element_bytes, "sha256": digest.hexdigest(),
            **aliases, **reduce_stats(samples)}


def summarize(tensors):
    stats = reduce_stats(tensors)
    del stats["total"], stats["squares"]
    return {"tensor_count": len(tensors), "element_count": sum(t["element_count"] for t in tensors),
            "stored_tensor_bytes": sum(t["stored_bytes"] for t in tensors),
            "dtype_tensor_counts": dict(Counter(t["dtype"] for t in tensors)),
            "dtype_element_counts": dict(Counter({dtype: sum(t["element_count"] for t in tensors
                                                             if t["dtype"] == dtype)
                                                  for dtype in {t["dtype"] for t in tensors}})),
            **stats}


def storage_metadata(bundle_id, fmt, config, tensors):
    named = {t["name"]: t for t in tensors}
    records = {"numeric_storage": "plain native precision", "quantization": None,
               "configured_tie_word_embeddings": config.get("tie_word_embeddings"),
               "configured_torch_dtype": config.get("torch_dtype"),
               "word_embedding_head": None}
    embedding = {"gpt2": "wte.weight", "qwen-coder-instruct": "model.embed_tokens.weight",
                 "opendcoder": "model.embed_tokens.weight",
                 "mamba-130m": "backbone.embeddings.weight"}.get(bundle_id)
    if embedding in named:
        head = named.get("lm_head.weight")
        records["word_embedding_head"] = {
            "embedding": embedding, "head": "lm_head.weight", "head_separately_stored": head is not None,
            "identical_contents": named[embedding]["sha256"] == head["sha256"] if head else None,
            "tie_basis": "config" if config.get("tie_word_embeddings") else (
                {"gpt2": "GPT2LMHeadModel architecture",
                 "mamba-130m": "MambaForCausalLM architecture"}.get(bundle_id)),
        }
    if fmt == "pytorch":
        views = defaultdict(list)
        storages = defaultdict(list)
        for t in tensors:
            if "exact_view_group" in t:
                views[t["exact_view_group"]].append(t["name"])
                storages[t["storage_group"]].append(t["name"])
        records["exact_view_aliases"] = [names for names in views.values() if len(names) > 1]
        records["shared_storage"] = [names for names in storages.values() if len(names) > 1]
        records["unique_backing_storage_bytes"] = sum(t["storage_bytes"] for t in tensors
                                                      if t.get("storage_group") == t["name"])
    return records


def write_json(path, record):
    with path.open("x") as handle:
        json.dump(record, handle, allow_nan=False, sort_keys=True, indent=2)
        handle.write("\n")
    return sha256(path.read_bytes()).hexdigest()


def scan_checkpoint(path, bundle, native, config, out, source_revision, catalog_sha256):
    fmt = native["format"]
    storage_names, view_names = ({}, {}) if fmt == "pytorch" else (None, None)
    tensors = [scan_tensor(locator, tensor, storage_names, view_names)
               for locator, tensor in native_tensors(path, fmt)]
    if not tensors or len({t["name"] for t in tensors}) != len(tensors):
        raise ValueError(f"Empty tensor inventory or ambiguous tensor paths for {path}")
    if any(t["element_count"] != t["finite_count"] + t["nonfinite_count"] for t in tensors):
        raise ValueError(f"Numerical coverage mismatch for {path}")
    grouped = defaultdict(list)
    for tensor in tensors:
        grouped[tensor["group"]].append(tensor)
    groups = [{"id": group, **summarize(rows), "tensor_names": [t["name"] for t in rows]}
              for group, rows in sorted(grouped.items())]
    item = {"id": native["id"], "bundle_id": bundle["id"], "track": bundle["track"],
            "repository": bundle["repository"], "revision": bundle["revision"],
            "source_revision": source_revision, "status": "complete",
            "coverage": "all-stored-tensor-entries", "locality": "local",
            "native_files": [{k: v for k, v in native.items() if k != "id"}],
            "storage": storage_metadata(bundle["id"], fmt, config, tensors),
            "summary": summarize(tensors), "groups": groups}
    manifest = out / "manifests" / (item["id"].replace("/", "--") + ".json")
    digest = write_json(manifest, {"schema": 1, **item, "catalog_sha256": catalog_sha256,
                                   "method": METHOD, "tensors": tensors})
    item["manifest"] = {"path": str(manifest.relative_to(out)), "sha256": digest}
    print(item["id"], item["summary"]["tensor_count"], item["summary"]["element_count"], flush=True)
    return item


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--catalog", type=Path, required=True)
    parser.add_argument("--catalog-revision", required=True)
    parser.add_argument("--catalog-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if sys.byteorder != "little":
        raise ValueError("This survey requires a little-endian host for its tensor identity format")
    source_revision = subprocess.check_output(
        ["git", "-C", str(Path(__file__).parent), "rev-parse", "HEAD"], text=True).strip()
    catalog = args.catalog.read_bytes()
    catalog_sha256 = sha256(catalog).hexdigest()
    if catalog_sha256 != args.catalog_sha256:
        raise ValueError("Catalog SHA-256 mismatch")
    pinned = subprocess.check_output(["git", "-C", str(Path(__file__).parent), "show",
                                      f"{args.catalog_revision}:experiments/public-models/catalog.json"])
    if pinned != catalog:
        raise ValueError("Catalog bytes do not match the pinned Violet source revision")
    bundles = json.loads(catalog)["bundles"]
    if len(bundles) != len({b["id"] for b in bundles}):
        raise ValueError("Duplicate catalog bundle IDs")
    args.output.mkdir(mode=0o700)
    (args.output / "manifests").mkdir()
    (args.output / "catalog.json").write_bytes(catalog)
    torch.set_num_threads(1)
    checkpoints = []
    for bundle in bundles:
        directory = baseline(args.root, bundle)
        hashes = verify(directory, bundle)
        files = [(f, fmt) for f in bundle["files"] if (fmt := native_format(f["path"]))]
        if not files:
            raise ValueError(f"No supported weight files for {bundle['id']}")
        config = json.loads((directory / "config.json").read_bytes()) if "config.json" in hashes else {}
        for spec, fmt in files:
            relative = spec["path"]
            native = {"id": checkpoint_id(bundle["id"], relative, len(files)), "path": relative,
                      "sha256": hashes[relative], "bytes": spec["bytes"], "format": fmt}
            checkpoints.append(scan_checkpoint(directory / relative, bundle, native, config, args.output,
                                               source_revision, catalog_sha256))
    if len(checkpoints) != len({c["id"] for c in checkpoints}):
        raise ValueError("Duplicate native checkpoint IDs")
    index = {"schema": 1, "source_revision": source_revision, "catalog_sha256": catalog_sha256,
             "catalog_revision": args.catalog_revision, "bundle_count": len(bundles),
             "checkpoint_count": len(checkpoints), "checkpoints": checkpoints, "method": METHOD,
             "runtime": {"torch": torch.__version__, "numpy": np.__version__},
             "archive_scope": "Read-only, registry-verified public baselines. Runtime metrics are recorded separately."}
    digest = write_json(args.output / "index.json", index)
    print("index.json", digest, flush=True)


if __name__ == "__main__":
    main()
