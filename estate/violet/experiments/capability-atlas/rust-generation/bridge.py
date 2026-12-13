"""Generate one bounded native completion per answer-free Rust stub."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import sys
from time import monotonic_ns

import torch


LIMIT = 128
STEPS = 16
CHECKPOINT = Path("/checkpoint")
INSTRUCTION = ("Complete the Rust function below. Return only the missing code inside its body. "
               "Do not repeat the signature, add an outer pair of braces, add Markdown, or write tests.\n\n")


def qwen_setup():
    from qwen_bridge import Qwen
    qwen = Qwen(CHECKPOINT)

    def generate(prompt):
        tokens = qwen.tokenizer.apply_chat_template(
            [{"role": "user", "content": INSTRUCTION + prompt}], tokenize=True, add_generation_prompt=True)
        encoded = torch.tensor([tokens])
        verify_length(tokens)
        full = qwen.model.generate(input_ids=encoded, attention_mask=torch.ones_like(encoded),
                                   max_new_tokens=LIMIT, do_sample=False, temperature=None, top_k=None, top_p=None,
                                   use_cache=True, num_return_sequences=1)
        return tokens, full[0, len(tokens):].tolist(), 0

    return qwen.tokenizer, generate


def dcoder_setup():
    from dcoder import Denoiser
    denoiser = Denoiser(CHECKPOINT)
    model = denoiser.model
    (native_mixin,) = (kind for kind in type(model).__mro__ if kind.__name__ == "MDMGenerationMixin")
    for name in ("_prepare_generation_config", "_expand_inputs_for_generation", "_sample"):
        # Transformers 4.51.3 inherits same-named autoregressive helpers first.
        # Bind the checkpoint's own descriptors so its diffusion algorithm runs.
        setattr(model, name, vars(native_mixin)[name].__get__(model, type(model)))

    def generate(prompt):
        tokens = denoiser.tokenizer.encode(prompt, add_special_tokens=False)
        verify_length(tokens)
        if denoiser.mask in tokens:
            raise ValueError("the public Rust source unexpectedly contains a native mask")
        full = model.diffusion_generate(
            inputs=torch.tensor([tokens]), max_new_tokens=LIMIT, num_return_sequences=1, steps=STEPS,
            temperature=0.0, alg_temp=0.0, top_k=500, alg="entropy", mask_token_id=denoiser.mask,
            return_dict_in_generate=False, output_history=False)
        all_tokens = full[0].tolist()
        if all_tokens[:len(tokens)] != tokens:
            raise ValueError("diffusion altered the supplied source prefix")
        generated = all_tokens[len(tokens):]
        if len(generated) != LIMIT:
            raise ValueError("diffusion did not return the frozen tail length")
        return tokens, generated, generated.count(denoiser.mask)

    return denoiser.tokenizer, generate


def verify_length(tokens):
    if not 0 < len(tokens) <= 256:
        raise ValueError("public source exceeded the frozen prompt cap")


def emit(value):
    print(json.dumps(value, ensure_ascii=False, allow_nan=False), flush=True)


@torch.inference_mode()
def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("model", choices=("qwen-coder-instruct", "opendcoder"))
    args = parser.parse_args()
    torch.manual_seed(0)
    torch.use_deterministic_algorithms(True)
    start = monotonic_ns()
    tokenizer, generate = (qwen_setup if args.model == "qwen-coder-instruct" else dcoder_setup)()
    load_ns = monotonic_ns() - start
    for line in sys.stdin:
        row = json.loads(line)
        if set(row) != {"id", "prompt"}:
            raise ValueError("only public stub and case ID may reach the model")
        start = monotonic_ns()
        supplied, emitted, masks = generate(row["prompt"])
        text = tokenizer.decode(emitted, skip_special_tokens=True, clean_up_tokenization_spaces=False)
        emit({"id": row["id"], "prompt_tokens": len(supplied), "generated_token_ids": emitted,
              "remaining_masks": masks, "text": text, "generate_decode_ns": monotonic_ns() - start,
              "source_prompt_sha256": sha256(row["prompt"].encode()).hexdigest()})
    emit({"readback": {"model": args.model, "load_ns": load_ns, "threads": torch.get_num_threads(),
                       "interop_threads": torch.get_num_interop_threads(), "torch": torch.__version__}})


if __name__ == "__main__":
    main()
