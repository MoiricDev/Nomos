"""Generate Rust candidates using a read-only pinned checkpoint in the offline worker."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import sys
from time import monotonic_ns, process_time_ns

import torch


CHECKPOINT = Path("/checkpoint")
QWEN = "qwen-coder-instruct"
DCODER = "opendcoder"
PROMPT_CAP = 768
GENERATION_CAP = {"function": 192, "program": 320}
DIFFUSION_STEPS = 16


def emit(value):
    print(json.dumps(value, ensure_ascii=False, allow_nan=False), flush=True)


def qwen_setup():
    from qwen_bridge import Qwen

    model = Qwen(CHECKPOINT)

    def generate(case):
        if case["kind"] == "function":
            instruction = (
                "Implement the Rust function specified below. Give the complete definition with the "
                "exact signature and any required standard-library imports. Output only Rust code. "
                "Do not add a main function or tests.\n\n"
            )
        else:
            instruction = (
                "Repair the Rust program below to satisfy the stated I/O contract. Output only the "
                "complete corrected standalone program. Use only the Rust standard library.\n\n"
            )
        tokens = model.tokenizer.apply_chat_template(
            [{"role": "user", "content": instruction + case["prompt"]}],
            tokenize=True, add_generation_prompt=True,
        )
        require_prompt(tokens)
        encoded = torch.tensor([tokens])
        full = model.model.generate(
            input_ids=encoded, attention_mask=torch.ones_like(encoded),
            max_new_tokens=GENERATION_CAP[case["kind"]], do_sample=False,
            temperature=None, top_k=None, top_p=None, use_cache=True, num_return_sequences=1,
        )
        return tokens, full[0, len(tokens):].tolist(), None

    return model.tokenizer, generate


def dcoder_setup():
    from dcoder import Denoiser

    denoiser = Denoiser(CHECKPOINT)
    model = denoiser.model
    (native_mixin,) = (kind for kind in type(model).__mro__ if kind.__name__ == "MDMGenerationMixin")
    # The pinned Transformers release has earlier, same-named autoregressive helpers.
    for name in ("_prepare_generation_config", "_expand_inputs_for_generation", "_sample"):
        setattr(model, name, vars(native_mixin)[name].__get__(model, type(model)))

    def generate(case):
        prompt = case["prompt"]
        if case["kind"] == "program":
            prompt += "\n\n// Repaired complete Rust program:\n"
        tokens = denoiser.tokenizer.encode(prompt, add_special_tokens=False)
        require_prompt(tokens)
        if denoiser.mask in tokens:
            raise ValueError("public input contains the native diffusion mask")
        limit = GENERATION_CAP[case["kind"]]
        full = model.diffusion_generate(
            inputs=torch.tensor([tokens]), max_new_tokens=limit, num_return_sequences=1,
            steps=DIFFUSION_STEPS, temperature=0.0, alg_temp=0.0, top_k=500, alg="entropy",
            mask_token_id=denoiser.mask, return_dict_in_generate=False, output_history=False,
        )
        sequence = full[0].tolist()
        if sequence[:len(tokens)] != tokens or len(sequence) != len(tokens) + limit:
            raise ValueError("released diffusion changed the context or returned the wrong tail length")
        return tokens, sequence[len(tokens):], denoiser.mask

    return denoiser.tokenizer, generate


class OversizePrompt(ValueError):
    pass


def require_prompt(tokens):
    if not 0 < len(tokens) <= PROMPT_CAP:
        raise OversizePrompt(len(tokens))


@torch.inference_mode()
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", choices=(QWEN, DCODER))
    args = parser.parse_args()
    torch.use_deterministic_algorithms(True)
    wall, cpu = monotonic_ns(), process_time_ns()
    tokenizer, generate = (qwen_setup if args.model == QWEN else dcoder_setup)()
    setup = {"load_wall_ns": monotonic_ns() - wall, "load_cpu_ns": process_time_ns() - cpu}
    for line in sys.stdin:
        case = json.loads(line)
        if set(case) != {"id", "kind", "prompt"} or case["kind"] not in GENERATION_CAP:
            raise ValueError("only the public coding request may reach the checkpoint")
        torch.manual_seed(0)
        wall, cpu = monotonic_ns(), process_time_ns()
        identity = {"id": case["id"], "kind": case["kind"],
                    "prompt_sha256": sha256(case["prompt"].encode()).hexdigest()}
        try:
            supplied, emitted, mask = generate(case)
        except OversizePrompt as exc:
            emit(identity | {"status": "prompt_token_cap", "prompt_tokens": exc.args[0]})
            continue
        # The full tail remains in the receipt, even when generation emitted EOS early.
        end = next((i for i, token in enumerate(emitted) if token == tokenizer.eos_token_id), len(emitted))
        decoded = tokenizer.decode(emitted[:end], skip_special_tokens=True, clean_up_tokenization_spaces=False)
        emit(identity | {
            "status": "generated", "prompt_tokens": len(supplied), "generated_token_ids": emitted,
            "decoded_token_count": end, "remaining_masks": emitted[:end].count(mask), "text": decoded,
            "generation_wall_ns": monotonic_ns() - wall, "generation_cpu_ns": process_time_ns() - cpu,
        })
    emit({"runtime": setup | {"model": args.model, "threads": torch.get_num_threads(),
                              "interop_threads": torch.get_num_interop_threads(), "torch": torch.__version__}})


if __name__ == "__main__":
    main()
