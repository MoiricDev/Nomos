"""Evaluate the frozen label conditions without access to the target tensor."""
import json
from pathlib import Path
import sys
import time

import numpy as np
import torch

torch.set_num_threads(4)
torch.set_num_interop_threads(1)
kind = sys.argv[1]
start = time.monotonic()
if kind == "dit":
    from diffusers import DiTTransformer2DModel
    model = DiTTransformer2DModel.from_pretrained("/model", local_files_only=True).eval()
else:
    from model_jit import JiT_B_16
    model = JiT_B_16(input_size=256, num_classes=1000)
    checkpoint = torch.load("/model/checkpoint.pth", mmap=True, weights_only=True, map_location="cpu")
    if "model_ema1" not in checkpoint:
        raise ValueError(f"published EMA tensor key missing: {list(checkpoint)}")
    model.load_state_dict({k.removeprefix("net."): v for k, v in checkpoint["model_ema1"].items()}, strict=True)
    model.eval()

info = {"load_seconds": time.monotonic() - start, "parameters": sum(w.numel() for w in model.parameters())}
inputs = torch.from_numpy(np.load(f"/inputs/{kind}.npy", allow_pickle=False))
labels = json.loads(Path("/inputs/labels.json").read_text())
costs = []
with torch.inference_mode():
    for arm, conditioned in (("correct", labels), ("wrong", labels[1:]+labels[:1]), ("null", [1000]*len(labels))):
        predictions = []
        for row, label in zip(inputs, conditioned):
            start = time.monotonic()
            if kind == "dit":
                result = model(row.unsqueeze(0), timestep=torch.tensor([500]),
                               class_labels=torch.tensor([label])).sample[:, :4]
            else:
                result = model(row.unsqueeze(0), torch.tensor([0.5]), torch.tensor([label]))
            predictions.append(result[0].float().numpy().copy())
            costs.append(time.monotonic() - start)
        np.save(f"/out/{arm}.npy", np.stack(predictions), allow_pickle=False)
info["forward_seconds"] = costs
Path("/out/run.json").write_text(json.dumps(info, indent=2))
