"""Observe pinned endpoint executions inside Violet's offline sandbox."""

from collections import Counter
from contextlib import ExitStack
from hashlib import sha256
from pathlib import Path
from time import monotonic_ns
import json
import sys

import torch
import transformers
from safetensors import safe_open


def tensor_record(tensor):
    tensor = tensor.detach().contiguous().cpu()
    return {
        "shape": list(tensor.shape),
        "dtype": str(tensor.dtype).removeprefix("torch."),
        "elements": tensor.numel(),
        "nonfinite": int((~torch.isfinite(tensor)).sum()),
        "l2_norm_f64": float(torch.linalg.vector_norm(tensor.to(torch.float64))),
        "sha256_c_order_little_endian": sha256(tensor.numpy().tobytes()).hexdigest(),
    }


class Hooks:
    def __init__(self, model):
        self.model = model
        self.counts = Counter()
        self.records = {}
        self.final_state = None
        self.selected = {"model.embed_tokens", "model.norm", "lm_head"}
        for i in (0, len(model.model.layers) // 2, len(model.model.layers) - 1):
            for suffix in ("input_layernorm", "self_attn.q_proj", "self_attn.k_proj",
                           "self_attn.v_proj", "self_attn.o_proj", "post_attention_layernorm",
                           "mlp.gate_proj", "mlp.up_proj", "mlp.down_proj"):
                self.selected.add(f"model.layers.{i}.{suffix}")

    def register(self, cleanup):
        modules = dict(self.model.named_modules())
        blocks = {f"model.layers.{i}" for i in range(len(self.model.model.layers))}
        for name in sorted(self.selected | blocks):
            handle = modules[name].register_forward_hook(self.capture(name))
            cleanup.callback(handle.remove)

    def capture(self, name):
        def hook(module, inputs, output):
            self.counts[name] += 1
            if name == "model.norm":
                self.final_state = output
            if name not in self.selected:
                return
            if len(inputs) == 0 or not isinstance(inputs[0], torch.Tensor):
                raise ValueError(f"missing input tensor at {name}")
            if not isinstance(output, torch.Tensor) or name in self.records:
                raise ValueError(f"unexpected output or repeated hook at {name}")
            parameters = []
            for local, value in module.named_parameters(recurse=False):
                runtime_name = f"{name}.{local}"
                checkpoint_name = runtime_name
                if name == "lm_head" and value.data_ptr() == self.model.model.embed_tokens.weight.data_ptr():
                    checkpoint_name = "model.embed_tokens.weight"
                parameters.append({
                    "runtime_name": runtime_name,
                    "checkpoint_tensor": checkpoint_name,
                    "shape": list(value.shape),
                    "runtime_dtype": str(value.dtype).removeprefix("torch."),
                })
            self.records[name] = {
                "input": tensor_record(inputs[0]),
                "output": tensor_record(output),
                "parameters": parameters,
            }
        return hook


def qwen_endpoint(checkpoint, case):
    from qwen_bridge import PAIRS, Qwen, prompt_ids

    model = Qwen(checkpoint)
    pair = PAIRS.index(tuple(case["choices"]))
    tokens, truncated = prompt_ids(model.tokenizer, case)

    def evaluate():
        (_, _, logits, _, context), = model.forward([case])
        if context != (tokens, truncated):
            raise ValueError("Qwen context differs from the declared encoding")
        winner = 0 if logits[0] >= logits[1] else 1
        return {"operator": case["choices"][winner], "logits": dict(zip(case["choices"], logits))}

    inputs = {
        "input_ids": tokens, "truncated": truncated,
        "allowed_ids": dict(zip(case["choices"], model.ids[2 * pair:2 * pair + 2])),
    }
    return model.model, evaluate, inputs, None


def dcoder_endpoint(checkpoint, request):
    from dcoder import Denoiser, prompt_for

    engine = Denoiser(checkpoint)
    case = request["case"]
    prompt = engine.tokenizer.encode(prompt_for(case), add_special_tokens=False)
    width = len(case["choices"])
    digit_ids = [engine.tokenizer.encode(d, add_special_tokens=False)[0] for d in ("0", "1")]

    def evaluate():
        logits = engine.score(case)
        return {"slot_logits": logits, "independent_slot_argmax": "".join(
            "0" if left >= right else "1" for left, right in logits
        )}

    def verify_readout(hooks, result):
        # This is an independent execution of the existing score() readout using its captured state.
        with safe_open(checkpoint / "model.safetensors", framework="pt", device="cpu") as raw:
            # Read the chosen rows as a slice because materializing the full output matrix is wasteful.
            stored = raw.get_slice("lm_head.weight")
            stored_rows = torch.cat([stored[i:i + 1] for i in digit_ids])
        selected = hooks.final_state[0, len(prompt) - 1:len(prompt) + width - 1]
        independently_read = selected @ stored_rows.float().T
        expected = torch.tensor(result["slot_logits"], dtype=independently_read.dtype)
        if not torch.equal(stored_rows.float(), engine.output_weights) or not torch.equal(expected, independently_read):
            raise ValueError("Open-dCoder readout does not agree with stored head rows and traced state")
        return {
            "checkpoint_tensor": "lm_head.weight", "row_indices": digit_ids,
            "row_storage_dtype": str(stored_rows.dtype).removeprefix("torch."),
            "runtime_rows": tensor_record(engine.output_weights), "state": tensor_record(selected),
            "logits": tensor_record(independently_read), "exact_readout_recalculation": True,
            "lm_head_module_calls": hooks.counts["lm_head"],
        }

    inputs = {
        "input_ids": prompt + [engine.mask] * width, "prompt_tokens": len(prompt),
        "slots": width, "mask_token_id": engine.mask, "allowed_digit_ids": digit_ids,
    }
    return engine.model, evaluate, inputs, verify_readout


@torch.inference_mode()
def run(module, checkpoint, paired_threads=None):
    if sys.byteorder != "little":
        raise ValueError("trace digest format requires a little-endian host")
    raw = sys.stdin.buffer.readline() if paired_threads else sys.stdin.buffer.read()
    case = json.loads(raw)
    endpoint = qwen_endpoint if module == "qwen-coder-instruct" else dcoder_endpoint
    started = monotonic_ns()
    model, evaluate, inputs, verify = endpoint(checkpoint, case)
    if paired_threads:
        torch.set_num_threads(paired_threads)
    loaded = monotonic_ns()
    wait_for_pair("untraced", paired_threads)
    start_plain = monotonic_ns()
    plain = evaluate()
    end_plain = monotonic_ns()
    hooks = Hooks(model)
    with ExitStack() as cleanup:
        hooks.register(cleanup)
        wait_for_pair("traced", paired_threads)
        started_trace = monotonic_ns()
        traced = evaluate()
        end_trace = monotonic_ns()
    if plain != traced:
        raise ValueError("additional trace hooks changed the endpoint readout")
    expected = hooks.selected | {f"model.layers.{i}" for i in range(len(model.model.layers))}
    if verify is not None:
        expected.remove("lm_head")
    if hooks.counts != Counter(dict.fromkeys(expected, 1)):
        raise ValueError("unexpected executed module count or missing representative hook")
    if any(item[key]["nonfinite"] for item in hooks.records.values() for key in ("input", "output")):
        raise ValueError("nonfinite observed activation")
    print(json.dumps({
        "case_id": case["id"], "case_sha256": sha256(raw).hexdigest(), "inputs": inputs,
        "result": traced,
        "parity": {"readout_equal": True, "untraced_readout": plain},
        "module_calls": hooks.counts, "observations": hooks.records,
        "external_readout": verify(hooks, traced) if verify else None,
        "timing_ns": {"endpoint_init": loaded - started, "untraced": end_plain - start_plain,
                      "traced": end_trace - started_trace},
        "forward_intervals_monotonic_ns": {"untraced": [start_plain, end_plain],
                                           "traced": [started_trace, end_trace]},
        "runtime": {"python": sys.version.split()[0], "torch": str(torch.__version__),
                    "transformers": transformers.__version__, "intra_threads": torch.get_num_threads(),
                    "inter_threads": torch.get_num_interop_threads(), "device": "cpu",
                    "deterministic_algorithms": torch.are_deterministic_algorithms_enabled()},
    }, allow_nan=False, sort_keys=True))


def wait_for_pair(phase, paired_threads):
    if paired_threads:
        print(f"ready {phase}", flush=True)
        if sys.stdin.buffer.readline() != f"start {phase}\n".encode():
            raise ValueError(f"missing paired start gate for {phase}")


if __name__ == "__main__":
    run(sys.argv[1], Path(sys.argv[2]), int(sys.argv[3]) if len(sys.argv) == 4 else None)
