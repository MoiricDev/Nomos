"""Invoke the pinned public sLSTM and RWKV-7 G1 CPU backends."""

import base64
import json
from pathlib import Path
import sys

import torch


def slstm(cases):
    from slstm import slstm_forward_pointwise

    results = []
    for case in cases:
        state = torch.zeros((4, 1, 1), dtype=torch.float64)
        bias = torch.zeros((1, 4), dtype=torch.float64)
        hidden = []
        for gates in case["gates"]:
            gate = torch.tensor([gates], dtype=torch.float64)
            state, _ = slstm_forward_pointwise(gate, bias, bias, state, {})
            hidden.append(state[0].item())
        reset, _ = slstm_forward_pointwise(gate, bias, bias, torch.zeros_like(state), {})
        results.append({"id": case["id"], "hidden": hidden, "reset": reset[0].item()})
    return results


def g1(cases):
    from transformers import AutoModelForCausalLM

    model = AutoModelForCausalLM.from_pretrained(
        "/weights", local_files_only=True, trust_remote_code=True, dtype=torch.float32
    ).eval()
    tokens = torch.tensor([case["tokens"] for case in cases], dtype=torch.long)
    opening = torch.zeros((len(cases), 1), dtype=torch.long)
    prefix = torch.cat((opening, tokens[:, :24]), dim=1)
    suffix = tokens[:, 24:]
    cached = model(prefix, use_cache=True, logits_to_keep=1).state
    assert cached is not None
    logits = {
        "carry": model(suffix, state=cached, use_cache=True, logits_to_keep=1).logits[:, -1],
        "full": model(torch.cat((opening, tokens), dim=1), use_cache=True, logits_to_keep=1).logits[:, -1],
    }
    model(prefix, use_cache=True, logits_to_keep=1)
    logits["reset"] = model(torch.cat((opening, suffix), dim=1), use_cache=True, logits_to_keep=1).logits[:, -1]
    assert all(torch.isfinite(vectors).all() for vectors in logits.values())
    return [{"id": case["id"], "logits": {
        name: base64.b64encode(values[index].numpy().astype("<f4").tobytes()).decode()
        for name, values in logits.items()
    }} for index, case in enumerate(cases)]


def main():
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.manual_seed(0)
    cases = json.loads(Path("/input.json").read_text())
    with torch.no_grad():
        results = {"g1": g1, "slstm": slstm}[sys.argv[1]](cases)
    print(json.dumps(results, separators=(",", ":"), allow_nan=False))


if __name__ == "__main__":
    main()
