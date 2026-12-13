"""Grade frozen native logits against each independently staged C4 target."""
import hashlib
import json
import sys
from pathlib import Path
import numpy as np

root, output = map(Path, sys.argv[1:])
answers = json.loads((root / "source/targets.json").read_text())
info = json.loads((output / "run.json").read_text())
logits = np.load(output / "logits.npy", allow_pickle=False).astype(np.float64)
targets = np.array([a["target"] for a in answers])
assert [a["row"] for a in answers] == info["rows"]
assert np.isfinite(logits).all() and logits.shape[:2] == targets.shape
shifted = logits - logits.max(axis=2, keepdims=True)
loss = np.log(np.exp(shifted).sum(axis=2)) - np.take_along_axis(shifted, targets[..., None], axis=2)[..., 0]
hit = logits.argmax(axis=2) == targets
lexical = (targets < 32000) & (targets > 1)
get = lambda mask: dict(tokens=int(mask.sum()), correct=int(hit[mask].sum()), mean_nll=float(loss[mask].mean()))
print(json.dumps(dict(rows=info["rows"], all=get(np.ones_like(hit)), lexical=get(lexical),
    row_nll=loss.mean(axis=1).tolist(), logits_sha256=hashlib.file_digest((output / "logits.npy").open("rb"),"sha256").hexdigest(),
    **{k:v for k,v in info.items() if k!="rows"}),indent=2))
