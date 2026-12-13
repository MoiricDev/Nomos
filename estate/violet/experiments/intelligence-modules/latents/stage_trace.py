"""Report tensor shape and magnitude during a read-only diagnostic forward pass."""
import json
import sys

import torch


def record(stage, weights, value):
    value = value.detach()
    measure = value.float()
    finite = bool(torch.isfinite(measure).all())
    print(json.dumps({
        "trace": stage, "weights": weights, "shape": list(value.shape),
        "dtype": str(value.dtype), "finite": finite,
        "l2": float(torch.linalg.vector_norm(measure)) if finite else None,
    }, allow_nan=False), file=sys.stderr, flush=True)


def once(module, stage, weights, select=lambda output: output):
    def emit(_module, _args, output):
        handle.remove()
        record(stage, weights, select(output))

    handle = module.register_forward_hook(emit)
    return handle
