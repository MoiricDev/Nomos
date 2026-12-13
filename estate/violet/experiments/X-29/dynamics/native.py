"""Invoke pinned upstream CPU models against their input-only projections."""

import base64
from contextlib import redirect_stdout
import json
from pathlib import Path
import sys

import numpy as np
import torch


def ctm():
    from PIL import Image
    from models.ctm import ContinuousThoughtMachine
    from safetensors.torch import load_file

    with redirect_stdout(sys.stderr):
        model = ContinuousThoughtMachine(**json.loads(Path("/weights/config.json").read_text()))
        model.eval()
        iterations = model.iterations
        model.iterations = 1
        model(torch.zeros(1, 3, 99, 99))
        model.iterations = iterations
        weights = load_file("/weights/model.safetensors", device="cpu")
        assert model.neuron_select_type == "first-last"
        for scope in ("action", "out"):
            for side in ("left", "right"):
                name = f"{scope}_neuron_indices_{side}"
                expected = getattr(model, name)
                assert weights[name].dtype == expected.dtype and torch.equal(weights[name], expected)
        model.load_state_dict(weights, strict=True)
        del weights
    results = []
    for case in range(8):
        with Image.open(f"/input/{case}.png") as image:
            pixels = torch.from_numpy(np.array(image, dtype=np.float32))
        pixels = pixels.permute(2, 0, 1)[None] / 255
        scores, certainty, _ = model(pixels)
        best = int(certainty[0, 1].argmax())
        classes = scores[0].reshape(100, 5, 75).argmax(dim=1)
        results.append({"id": case, "most_certain_tick": best + 1,
                        "full": classes[:, best].tolist(), "first": classes[:, 0].tolist()})
    return results


def text_inputs():
    return json.loads(Path("/input.json").read_text())


def encode_logits(rows, arms):
    if any(not torch.isfinite(matrix).all() for matrix in arms.values()):
        raise ValueError("Non-finite language model logits")
    return [
        {"id": case["id"], "logits": {
            name: base64.b64encode(matrix[index].numpy().astype("<f4").tobytes()).decode()
            for name, matrix in arms.items()
        }}
        for index, case in enumerate(rows)
    ]


def rwkv():
    from transformers import RwkvConfig, RwkvForCausalLM

    config = RwkvConfig.from_json_file("/weights/config.json")
    model = RwkvForCausalLM(config).eval()
    weights = torch.load("/weights/pytorch_model.bin", map_location="cpu",
                         mmap=True, weights_only=True)
    model.load_state_dict(weights, strict=True)
    del weights
    rows = text_inputs()
    tokens = torch.tensor([case["tokens"] for case in rows], dtype=torch.long)
    prefix, suffix = tokens[:, :64], tokens[:, 64:]
    cached = model(prefix, use_cache=True).state
    carried = model(suffix, state=cached, use_cache=True).logits[:, -1]
    model(prefix, use_cache=True)
    reset = model(suffix, use_cache=True).logits[:, -1]
    unchunked = model(tokens, use_cache=True).logits[:, -1]
    return encode_logits(rows, {"carry": carried, "reset": reset, "unchunked": unchunked})


def rwkv7():
    import os

    with redirect_stdout(sys.stderr):
        os.environ.update(RWKV_V7_ON="1", RWKV_CUDA_ON="0", RWKV_JIT_ON="1")
        from rwkv.model import RWKV
        model = RWKV(model="/weights/checkpoint", strategy="cpu fp32")

    results = {"carry": [], "reset": [], "unchunked": []}
    rows = text_inputs()
    for case in rows:
        tokens = case["tokens"]
        prefix, suffix = tokens[:64], tokens[64:]
        _, state = model.forward(prefix, None)
        results["carry"].append(model.forward(suffix, state)[0])
        model.forward(prefix, None)
        results["reset"].append(model.forward(suffix, None)[0])
        results["unchunked"].append(model.forward(tokens, None)[0])
    return encode_logits(rows, {name: torch.stack(vectors) for name, vectors in results.items()})


def mamba2(prefix_length):
    from transformers import Mamba2Config, Mamba2ForCausalLM

    source = json.loads(Path("/weights/config.json").read_text())
    assert source["ssm_cfg"] == {"layer": "Mamba2"} and not source["attn_layer_idx"]
    assert source["rms_norm"] and source["tie_embeddings"] and not source["d_intermediate"]
    width = source["d_model"]
    multiple = source["pad_vocab_size_multiple"]
    vocab = ((source["vocab_size"] + multiple - 1) // multiple) * multiple
    config = Mamba2Config(vocab_size=vocab, hidden_size=width, num_hidden_layers=source["n_layer"],
                          num_heads=2 * width // 64, head_dim=64, n_groups=1, state_size=128,
                          expand=2, residual_in_fp32=source["residual_in_fp32"], tie_word_embeddings=True)
    model = Mamba2ForCausalLM(config).eval()
    weights = torch.load("/weights/pytorch_model.bin", map_location="cpu",
                         mmap=True, weights_only=True)
    assert torch.equal(weights["backbone.embedding.weight"], weights["lm_head.weight"])
    weights["backbone.embeddings.weight"] = weights.pop("backbone.embedding.weight")
    model.load_state_dict(weights, strict=True)
    del weights

    rows = text_inputs()
    tokens = torch.tensor([case["tokens"] for case in rows], dtype=torch.long)
    prefix, suffix = tokens[:, :prefix_length], tokens[:, prefix_length:]
    carry = model(prefix, use_cache=True)
    model(prefix, use_cache=True)
    reset = model(suffix[:, :1], use_cache=True)
    for offset in range(suffix.shape[1]):
        next_token = suffix[:, offset:offset + 1]
        carry = model(next_token, cache_params=carry.cache_params,
                      cache_position=torch.tensor([prefix_length + offset]), use_cache=True)
        if offset:
            reset = model(next_token, cache_params=reset.cache_params,
                          cache_position=torch.tensor([offset]), use_cache=True)
    unchunked = model(tokens, use_cache=False)
    return encode_logits(rows, {"carry": carry.logits[:, -1], "reset": reset.logits[:, -1],
                               "unchunked": unchunked.logits[:, -1]})


def xlstm():
    from safetensors.torch import load_file
    from transformers import xLSTMConfig, xLSTMForCausalLM

    source = json.loads(Path("/weights/config.json").read_text())
    source["hidden_size"] = source.pop("embedding_dim")
    source["mode"] = "inference"
    source["chunkwise_kernel"] = "chunkwise--native_autograd"
    source["sequence_kernel"] = "native_sequence__native"
    source["step_kernel"] = "native"
    model = xLSTMForCausalLM(xLSTMConfig(**source)).eval()
    model.load_state_dict(load_file("/weights/model_0.safetensors", device="cpu"), strict=True)

    rows = text_inputs()
    tokens = torch.tensor([case["tokens"] for case in rows], dtype=torch.long)
    bos = torch.zeros(len(rows), 1, dtype=torch.long)
    prefix = torch.cat((bos, tokens[:, :64]), dim=1)
    suffix = tokens[:, 64:]
    cache = model(prefix, use_cache=True).cache_params
    carried = model(suffix, cache_params=cache, use_cache=True).logits[:, -1]
    model(prefix, use_cache=True)
    reset = model(torch.cat((bos, suffix), dim=1), use_cache=True).logits[:, -1]
    unchunked = model(torch.cat((bos, tokens), dim=1), use_cache=True).logits[:, -1]
    return encode_logits(rows, {"carry": carried, "reset": reset, "unchunked": unchunked})


def cfc():
    from torch_cfc import CfcCell, LTCCell

    model = CfcCell(1, 1, {
        "minimal": True,
        "backbone_activation": "tanh",
        "backbone_units": 1,
        "backbone_layers": 1,
    }).double().eval()
    for param in model.parameters():
        param.zero_()
    model.ff1.bias.fill_(0.5)
    model.A.fill_(0.75)
    model.w_tau.fill_(1.5)

    solvers = [LTCCell(1, 1, ode_unfolds=unfolds, epsilon=0).double().eval()
               for unfolds in (6, 96)]
    for solver in solvers:
        for param in solver.parameters():
            param.zero_()
        for parameter, value in (("vleak", 0.75), ("cm", 0.5), ("gleak", 1)):
            solver._params[parameter].fill_(value)

    durations = json.loads(Path("/input.json").read_text())
    initial = torch.full((len(durations), 1), 0.375, dtype=torch.float64)
    input_values = torch.zeros_like(initial)
    elapsed = torch.tensor(durations, dtype=torch.float64)
    outputs = {
        "cfc": model(input_values, initial, elapsed).flatten().tolist(),
        "fixed": model(input_values, initial, torch.ones_like(elapsed)).flatten().tolist(),
    }
    for unfolds, solver in zip((6, 96), solvers, strict=True):
        outputs[f"ltc{unfolds}"] = solver(input_values, initial, elapsed - 1).flatten().tolist()
    return [{"duration": duration, **{name: values[index] for name, values in outputs.items()}}
            for index, duration in enumerate(durations)]


def main():
    torch.manual_seed(0)
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    with torch.no_grad():
        arm = sys.argv[1]
        if arm in ("mamba2", "mamba2-short"):
            result = mamba2(prefix_length=16 if arm == "mamba2-short" else 64)
        else:
            result = {"ctm": ctm, "rwkv": rwkv, "rwkv7": rwkv7, "xlstm": xlstm, "cfc": cfc}[arm]()
        print(json.dumps(result, separators=(",", ":"), allow_nan=False))


if __name__ == "__main__":
    main()
