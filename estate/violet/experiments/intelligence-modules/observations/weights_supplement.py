#!/usr/bin/env python3
"""Inventory the separately admitted Mamba release and the historic CRAM edit."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess

from weights import DEFAULT_ROOT, METHOD, native_format, scan_checkpoint, write_json
from registry import file_hashes
from weights_verify import replay_safetensors


MAMBA = {
    "id": "mamba-130m",
    "track": "state-space-control",
    "repository": "state-spaces/mamba-130m-hf",
    "revision": "1e76775f628fbf1350fbe4dbb3d971ba64af25a1",
    "sha256": "1a5ed29c492ef4d485df3b7c2c8109771696589855b2162ad1ba618b6067cbea",
    "bytes": 516567560,
    "receipt_sha256": "11a5f17f5d6b94d5c74ad8c83a18f6355c68ca969e2604a81a31a2238f3bcc94",
}
CRAM = {
    "id": "cram",
    "track": "energy-based",
    "repository": "Prefrontal-AI/CRAM",
    "revision": "62bbe830c7d6f87f2ba18f30a28039258b986454",
    "sha256": "54e0423e9e92138dbc95e5ebce9cac8b513d1b99e4446c3cc7a0168f8a493c5d",
    "bytes": 1893,
    "variant_of": "cram/maze-unique",
    "variant": "weight-edit-01",
}
CATALOG_SHA = "8a808558aac98d4aa4b81c43216d3887f60f3a8aff91ab0c13e211b9e36ea63a"


def native_record(checkpoint, relative, identity, provenance):
    return {"id": checkpoint, "path": relative, "format": native_format(relative),
            "bytes": identity["bytes"], "sha256": identity["sha256"], **provenance}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    source_revision = subprocess.check_output(
        ["git", "-C", str(Path(__file__).parent), "rev-parse", "HEAD"], text=True).strip()
    receipt = (args.archive / "other" / "mamba-130m" / "identity.json").read_bytes()
    if sha256(receipt).hexdigest() != MAMBA["receipt_sha256"]:
        raise ValueError("Mamba native observation identity mismatch")
    released = json.loads(receipt)
    if (released["checkpoint_revision"] != MAMBA["revision"]
            or released["checkpoint_sha256"]["model.safetensors"] != MAMBA["sha256"]):
        raise ValueError("Mamba weight revision or identity mismatch")
    mamba_dir = args.archive / "other" / "mamba-1e76775f"
    config_path = mamba_dir / "config.json"
    config = config_path.read_bytes()
    if sha256(config).hexdigest() != released["checkpoint_sha256"]["config.json"]:
        raise ValueError("Mamba config identity mismatch")
    args.output.mkdir(mode=0o700)
    (args.output / "manifests").mkdir()
    (args.output / "mamba-130m-identity.json").write_bytes(receipt)
    mamba_file = mamba_dir / "model.safetensors"
    file_hashes(mamba_file, MAMBA)
    native = native_record("mamba-130m", "model.safetensors", MAMBA,
                           {"release_identity_sha256": MAMBA["receipt_sha256"],
                            "archive_relative_dir": "other/mamba-1e76775f"})
    mamba = scan_checkpoint(mamba_file, MAMBA, native, json.loads(config), args.output,
                            source_revision, CATALOG_SHA)
    manifest = json.loads((args.output / mamba["manifest"]["path"]).read_bytes())
    replay_safetensors(mamba_file, {r["name"]: r for r in manifest["tensors"]})

    relative = "checkpoints/maze-unique/seed0/model.pt"
    cram_file = args.root / "variants" / "cram" / CRAM["variant"] / relative
    file_hashes(cram_file, CRAM)
    native = native_record("cram/maze-unique/weight-edit-01", relative, CRAM,
                           {"variant": CRAM["variant"], "variant_of": CRAM["variant_of"]})
    cram = scan_checkpoint(cram_file, CRAM, native, {}, args.output, source_revision, CATALOG_SHA)
    index = {"schema": 1, "source_revision": source_revision, "catalog_sha256": CATALOG_SHA,
             "bundle_count": 2, "checkpoint_count": 2, "checkpoints": [mamba, cram], "method": METHOD,
             "archive_scope": "Supplemental Mamba release and historical CRAM variant.",
             "verification": ["replayed native Safetensors header for Mamba"]}
    digest = write_json(args.output / "index.json", index)
    print("index.json", digest, flush=True)


if __name__ == "__main__":
    main()
