#!/usr/bin/env python3
"""Replay the archived inventory against prior counts and two native readers."""
import argparse
import ast
from collections import Counter
from hashlib import sha256
import json
from math import fsum, isclose, isfinite, prod, sqrt
from pathlib import Path
import struct
from zipfile import ZipFile


def require(condition, context):
    if not condition:
        raise ValueError(context)


def replay_safetensors(path, tensors):
    with path.open("rb") as handle:
        size = struct.unpack("<Q", handle.read(8))[0]
        native = json.loads(handle.read(size))
        native.pop("__metadata__", None)
        require(native.keys() == tensors.keys(), f"Safetensors key mismatch: {path}")
        for name, spec in native.items():
            start, end = spec["data_offsets"]
            row = tensors[name]
            require(spec["shape"] == row["shape"] and end - start == row["stored_bytes"],
                    f"Safetensors layout mismatch: {name}")
            require({"BF16": "bfloat16", "F32": "float32"}[spec["dtype"]] == row["dtype"],
                    f"Safetensors dtype mismatch: {name}")
        # Independently decode one native BF16 dot-free slice, including signed zeros.
        if "model.norm.weight" in native:
            spec = native["model.norm.weight"]
            start, end = spec["data_offsets"]
            handle.seek(8 + size + start)
            raw = handle.read(end - start)
            values = [struct.unpack("<f", b"\0\0" + raw[i:i + 2])[0]
                      for i in range(0, len(raw), 2)]
            replay_plain("model.norm.weight", raw, values, tensors["model.norm.weight"])


def replay_plain(name, raw, values, row):
    finite = [x for x in values if isfinite(x)]
    require(sha256(raw).hexdigest() == row["sha256"], f"Raw tensor digest mismatch: {name}")
    require(len(values) == row["element_count"] and len(finite) == row["finite_count"],
            f"Numeric count mismatch: {name}")
    require(sum(x == 0 for x in finite) == row["zero_count"], f"Zero count mismatch: {name}")
    if finite:
        expected = {"minimum": min(finite), "maximum": max(finite),
                    "mean": fsum(finite) / len(finite),
                    "rms": sqrt(fsum(x * x for x in finite) / len(finite))}
        for key, value in expected.items():
            require(isclose(value, row[key], rel_tol=1e-12, abs_tol=1e-14), f"{key} mismatch: {name}")


def replay_npz(path, tensors):
    with ZipFile(path) as archive:
        require({name.removesuffix(".npy") for name in archive.namelist()} == tensors.keys(),
                f"NumPy archive key mismatch: {path}")
        for name, row in tensors.items():
            record = archive.read(name + ".npy")
            require(record[:8] == b"\x93NUMPY\x01\x00", f"Unsupported NPY version: {name}")
            size = struct.unpack_from("<H", record, offset=8)[0]
            header = ast.literal_eval(record[10:10 + size].decode("ascii"))
            require(list(header["shape"]) == row["shape"] and not header["fortran_order"],
                    f"NumPy archive layout mismatch: {name}")
            fmt = {"<f4": "f", "<f8": "d", "<i4": "i", "<i8": "q"}[header["descr"]]
            require({"f": "float32", "d": "float64", "i": "int32", "q": "int64"}[fmt] == row["dtype"],
                    f"NumPy array dtype mismatch: {name}")
            raw = record[10 + size:]
            replay_plain(name, raw, [x[0] for x in struct.iter_unpack("<" + fmt, raw)], row)


def replay_checkpoint(item, archive, registry, prior):
    manifest = item["manifest"]
    raw = (archive / manifest["path"]).read_bytes()
    require(sha256(raw).hexdigest() == manifest["sha256"], f"Manifest digest mismatch: {item['id']}")
    rows = json.loads(raw)["tensors"]
    tensors = {row["name"]: row for row in rows}
    native, = item["native_files"]
    path = registry / "baselines" / item["bundle_id"] / item["revision"] / native["path"]
    require(path.stat().st_size == native["bytes"], f"Native size mismatch: {path}")
    expected = prior.get(item["bundle_id"], {}).get("weight_containers_opened", {}).get(native["path"])
    if expected is not None:
        require(sum(row["element_count"] > 0 for row in rows) == expected,
                f"Mismatch against prior nonempty tensor count: {path}")
    require(len(rows) == len(tensors) == item["summary"]["tensor_count"],
            f"Tensor name/count mismatch: {path}")
    grouped = Counter(name for group in item["groups"] for name in group["tensor_names"])
    require(grouped == Counter(tensors.keys()), f"Group membership mismatch: {path}")
    for group in item["groups"]:
        require(all(tensors[name]["group"] == group["id"] for name in group["tensor_names"]),
                f"Cross-group path mismatch: {path}")
        require(len(group["tensor_names"]) == group["tensor_count"], f"Group count mismatch: {path}")
        require(sum(tensors[name]["element_count"] for name in group["tensor_names"]) == group["element_count"],
                f"Group element mismatch: {path}")
    for row in rows:
        require(prod(row["shape"]) == row["element_count"] == row["finite_count"] + row["nonfinite_count"],
                f"Shape/finite count mismatch: {row['name']}")
        require(0 <= row["zero_count"] <= row["finite_count"], f"Invalid zero count: {row['name']}")
    for field in ("element_count", "finite_count", "nonfinite_count", "zero_count"):
        require(sum(row[field] for row in rows) == item["summary"][field], f"Summary {field} mismatch: {path}")
    if native["format"] == "safetensors":
        replay_safetensors(path, tensors)
    if native["format"] == "numpy-npz":
        replay_npz(path, tensors)
    return len(rows), expected is not None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--registry", type=Path, default=Path("/data/violet/public-models"))
    parser.add_argument("--prior", type=Path, default=Path(__file__).resolve().parents[2]
                        / "public-models" / "runs" / "import-20261119.json")
    args = parser.parse_args()
    index_path = args.archive / "index.json"
    index_raw = index_path.read_bytes()
    index = json.loads(index_raw)
    catalog = (args.archive / "catalog.json").read_bytes()
    require(sha256(catalog).hexdigest() == index["catalog_sha256"], "Archived catalog digest mismatch")
    weight_paths = {".pt", ".pth", ".bin", ".safetensors", ".npz", ".gguf"}
    expected = {(b["id"], spec["path"]) for b in json.loads(catalog)["bundles"] for spec in b["files"]
                if Path(spec["path"]).suffix in weight_paths or spec["path"] in {"checkpoint", "checkpoint_37"}}
    actual = {(item["bundle_id"], native["path"]) for item in index["checkpoints"]
              for native in item["native_files"]}
    require(expected == actual and len(actual) == len(index["checkpoints"]) == index["checkpoint_count"],
            "Catalog checkpoint coverage mismatch")
    require(len({b for b, _ in actual}) == index["bundle_count"], "Catalog bundle coverage mismatch")
    prior = json.loads(args.prior.read_bytes())["bundles"]
    checks = [replay_checkpoint(item, args.archive, args.registry, prior) for item in index["checkpoints"]]
    print(json.dumps({"index_sha256": sha256(index_raw).hexdigest(),
                      "catalog_sha256": index["catalog_sha256"],
                      "bundles": index["bundle_count"], "checkpoints": len(actual),
                      "individual_tensors": sum(count for count, _ in checks),
                      "checkpoints_reconciled_to_prior": sum(checked for _, checked in checks),
                      "checks": ["catalog coverage", "manifest identity", "prior nonempty counts",
                                 "shape and group accounting", "Safetensors native headers",
                                 "BF16 normalization tensor byte and numeric replay",
                                 "NPZ complete byte and numeric replay"]}, indent=2))


if __name__ == "__main__":
    main()
