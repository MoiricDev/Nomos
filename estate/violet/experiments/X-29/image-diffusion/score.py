"""Compute per-image native reconstruction losses on frozen outputs."""
import hashlib
import json
from pathlib import Path
import sys
import numpy as np

archive, kind = Path(sys.argv[1]), sys.argv[2]
target = np.load(archive / "targets" / (kind+".npy"), allow_pickle=False)
visible = np.load(archive / "inputs" / (kind+".npy"), allow_pickle=False)
baseline = np.zeros_like(target) if kind == "dit" else visible
out = archive / "results" / kind
records = {"development_images": 8, "arms": {}}
for arm in ("correct", "wrong", "null", "simple"):
    path = out / (arm+".npy")
    pred = baseline if arm == "simple" else np.load(path, allow_pickle=False)
    if pred.shape != target.shape or len(pred) != 8 or not np.isfinite(pred).all():
        raise ValueError(f"invalid native predictions for {arm}")
    losses = np.square(pred.astype(np.float64) - target).mean(axis=(1, 2, 3))
    entry = {"mean": float(losses.mean()), "image_mse": losses.tolist()}
    if arm != "simple":
        with path.open("rb") as handle:
            entry["sha256"] = hashlib.file_digest(handle, "sha256").hexdigest()
    records["arms"][arm] = entry
print(json.dumps(records, indent=2))
