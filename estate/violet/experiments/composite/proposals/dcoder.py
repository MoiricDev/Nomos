"""Offline, typed one-step denoising using the pinned Open-dCoder checkpoint."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys

import torch
from transformers import AutoTokenizer, utils


def prompt_for(case):
    choices = "\n".join(
        f"{{{i}}}: 0 = {left}; 1 = {right}"
        for i, (left, right) in enumerate(case["choices"])
    )
    examples = "\n".join(
        f"repair({row['x']}, {row['y']}) = {row['value']}"
        for row in case["public_examples"]
    )
    return (
        "Fill in the Rust expression to satisfy the examples. Choose 0 or 1 for each slot.\n"
        f"Expression: {case['template']}\n"
        f"Choices in slot order:\n{choices}\n"
        f"Examples:\n{examples}\n"
        "The bits in slot order are:"
    )


def diffusion_attention(query, key, value, *, attention_mask, dropout, is_causal, **_kwargs):
    """Use the checkpoint's Qwen call convention and head-major output layout."""
    groups = query.size(1) // key.size(1)
    key = key.repeat_interleave(groups, dim=1)
    value = value.repeat_interleave(groups, dim=1)
    attention = torch.nn.functional.scaled_dot_product_attention(
        query, key, value, attn_mask=attention_mask, dropout_p=dropout, is_causal=is_causal,
    )
    return attention, None


class Denoiser:
    def __init__(self, checkpoint):
        torch.set_num_threads(6)
        torch.set_num_interop_threads(1)
        self.tokenizer = AutoTokenizer.from_pretrained(checkpoint, local_files_only=True)
        spec = importlib.util.spec_from_file_location("violet_opendcoder", checkpoint / "modeling_qwen2.py")
        module = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = module
        # The upstream forward method lacks the docstring expected by its
        # Transformers documentation decorator. Skip that import-time rewrite.
        docstrings = utils.replace_return_docstrings
        utils.replace_return_docstrings = lambda **_kwargs: lambda method: method
        try:
            spec.loader.exec_module(module)
        finally:
            utils.replace_return_docstrings = docstrings
        self.model = module.Qwen2ForCausalLM.from_pretrained(
            checkpoint,
            torch_dtype=torch.float32,
            use_safetensors=True,
            local_files_only=True,
            attn_implementation="sdpa",
        ).eval()
        # The released Qwen attention invokes the registered function
        # without the module argument used by Transformers 4.51.3.
        module.ALL_ATTENTION_FUNCTIONS = {"sdpa": diffusion_attention}
        self.mask = json.loads((checkpoint / "generation_config.json").read_bytes())["mask_token_id"]
        digit_tokens = [self.tokenizer.encode(bit, add_special_tokens=False) for bit in ("0", "1")]
        if not self.mask or any(len(ids) != 1 for ids in digit_tokens):
            raise ValueError("checkpoint must provide a mask and two one-token bit digits")
        self.output_weights = self.model.lm_head.weight[[ids[0] for ids in digit_tokens]]

    @torch.inference_mode()
    def score(self, case):
        prompt = self.tokenizer.encode(prompt_for(case), add_special_tokens=False)
        width = len(case["choices"])
        input_ids = torch.tensor([prompt + [self.mask] * width])
        states = self.model.model(input_ids=input_ids, use_cache=False, is_causal=False).last_hidden_state
        # Upstream diffusion shifts logits right one position before reading the
        # masked slots. Keep exactly the two permitted token logits per slot.
        shifted = states[0, len(prompt) - 1:len(prompt) + width - 1]
        return (shifted @ self.output_weights.T).tolist()


def main():
    denoiser = Denoiser(Path("/checkpoint"))
    child = subprocess.Popen(
        ["/candidate/program", "predict", "/candidate/config.json"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    )
    try:
        if json.loads(child.stdout.readline()) != {"ready": True}:
            raise ValueError("typed candidate process did not acknowledge readiness")
        print('{"ready":true}', flush=True)
        for line in sys.stdin:
            request = json.loads(line)
            logits = denoiser.score(request["case"])
            child.stdin.write(json.dumps({"request": request, "slot_logits": logits}, allow_nan=False) + "\n")
            child.stdin.flush()
            result = child.stdout.readline()
            if not result:
                raise RuntimeError("typed candidate process closed its output")
            sys.stdout.write(result)
            sys.stdout.flush()
    finally:
        child.stdin.close()
        if child.poll() is None:
            child.terminate()
        child.wait(timeout=5)


if __name__ == "__main__":
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
    main()
