#!/usr/bin/env python3
"""Verify a saved weight update on the first public Maze-Unique training board."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
from tempfile import NamedTemporaryFile

import torch
from registry import CATALOG, DEFAULT_ROOT, baseline, fork, verify


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name", help="fresh CRAM variant name")
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    bundle = next(b for b in json.loads(CATALOG.read_text())["bundles"] if b["id"] == "cram")
    source = args.root / "implementations" / bundle["repository"] / bundle["revision"]
    os.environ["EQR_DIR"] = str(args.root / "data/maze-unique-bcb7d45c")
    sys.path.insert(0, str(source))
    from cram.cram_maze import CRAMMazeFreeEnergy
    from cram.maze_unique import SHA256, load, pl_loss, to_device

    torch.set_num_threads(1)
    batch = to_device(load("train"), [0], "cpu")
    root = baseline(args.root, bundle)
    rel = "checkpoints/maze-unique/seed0/model.pt"
    def restored(path):
        model = CRAMMazeFreeEnergy(window=1)
        model.load_state_dict(torch.load(path, map_location="cpu", weights_only=True))
        return model

    edited = fork(args.root, bundle, args.name) / rel
    model = restored(edited)
    optimizer = torch.optim.SGD(model.parameters(), lr=0.1)
    loss = pl_loss(model, *batch)
    before = loss.item()
    loss.backward()
    optimizer.step()
    after = pl_loss(model, *batch).item()
    with NamedTemporaryFile(dir=edited.parent, delete=False) as stream:
        try:
            torch.save(model.state_dict(), stream)
            stream.flush()
            reloaded = pl_loss(restored(stream.name), *batch).item()
            if not (0 <= after < before and after == reloaded):
                raise ValueError("Update or checkpoint replay failed")
            Path(stream.name).replace(edited)
        finally:
            Path(stream.name).unlink(missing_ok=True)
    baseline_hash = verify(root, bundle)[rel]
    original = pl_loss(restored(root / rel), *batch).item()
    new_hash = hashlib.sha256(edited.read_bytes()).hexdigest()
    if original != before or new_hash == baseline_hash:
        raise ValueError("Parent isolation failed")
    record = {"variant": args.name, "source_revision": bundle["revision"], "parent_sha256": baseline_hash,
              "edited_sha256": new_hash, "train_index": 0, "loss_before": before, "loss_after_reload": reloaded,
              "unmodified_parent_loss": original, "learning_rate": 0.1, "optimizer_steps": 1,
              "train_sha256": {k: v for k, v in SHA256.items() if k.startswith("train/")}}
    with args.output.open("x") as output:
        json.dump(record, output, indent=2)
        output.write("\n")
    print(json.dumps(record, indent=2))


if __name__ == "__main__":
    main()
