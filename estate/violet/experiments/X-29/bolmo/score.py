"""Measure continuation bits per original UTF-8 byte on native CPU forwards."""

import argparse
import json
import math
import time
from importlib.metadata import version
from pathlib import Path

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer, LogitsProcessor, StoppingCriteria


class ObservedBytes(LogitsProcessor):
    """Score and force observed bytes while preserving the native choice of latent boundary."""

    def __init__(self, target, boundary_offset):
        self.target = target
        self.boundary_offset = boundary_offset
        self.prefill_rollback = True
        self.losses = []

    def __call__(self, input_ids, scores):
        if self.prefill_rollback:
            self.prefill_rollback = False
            return scores
        next_byte = self.target[len(self.losses)]
        pair = [next_byte, next_byte + self.boundary_offset]
        original = scores[0, pair]
        bit_loss = (scores[0].logsumexp(0) - original.logsumexp(0)).item() / math.log(2)
        if not math.isfinite(bit_loss) or bit_loss < 0:
            raise ValueError(f"Invalid byte loss {bit_loss}")
        self.losses.append(bit_loss)
        forced = scores.new_full(scores.shape, -torch.inf)
        forced[0, pair] = original
        return forced


class StopAfterObservation(StoppingCriteria):
    def __init__(self, processor):
        self.processor = processor

    def __deepcopy__(self, memo):
        # The native loop copies stopping rules per batch item.
        return type(self)(self.processor)

    def __call__(self, input_ids, scores, **kwargs):
        return torch.full((input_ids.shape[0],), len(self.processor.losses) == len(self.processor.target),
                          dtype=torch.bool, device=input_ids.device)


def bolmo_score(model, tokenizer, prefix, continuation):
    prompt = tokenizer.encode(prefix, add_special_tokens=True)
    target = tokenizer.encode(continuation, add_special_tokens=False)
    expected = [value + model.model.tokenizer.offset for value in continuation.encode("utf-8")]
    if target != expected or len(prompt) != len(prefix.encode("utf-8")) + 1:
        raise ValueError("The native tokenizer changed the UTF-8 byte mapping")
    processor = ObservedBytes(target, model.model.tokenizer.offset + 256)
    generated = model.generate(
        torch.tensor([prompt]), do_sample=False,
        max_new_tokens=len(target) + 2, logits_processor=[processor],
        stopping_criteria=[StopAfterObservation(processor)],
    )
    actual = generated[0].tolist()
    if actual != prompt + target or len(processor.losses) != len(target):
        raise ValueError("The native decoder failed to round-trip the observed continuation")
    return sum(processor.losses), len(target)


def olmo_score(model, tokenizer, prefix, continuation):
    context = tokenizer.encode(prefix, add_special_tokens=False)
    target = tokenizer.encode(continuation, add_special_tokens=False)
    ids = tokenizer.encode(prefix + continuation, add_special_tokens=False)
    decoded = tokenizer.decode(ids, clean_up_tokenization_spaces=False, skip_special_tokens=False)
    if ids != context + target or decoded != prefix + continuation:
        raise ValueError("The native subword tokenizer changed the continuation or its boundary")
    begin = tokenizer.bos_token_id if tokenizer.bos_token_id is not None else tokenizer.eos_token_id
    with_bos = torch.tensor([[begin, *ids]])
    logits = model(with_bos[:, :-1], use_cache=False).logits[0, len(context):, :]
    if logits.shape[0] != len(target):
        raise ValueError("Could not align subword labels to the continuation")
    loss_bits = torch.nn.functional.cross_entropy(logits, torch.tensor(target), reduction="sum").item()
    return loss_bits / math.log(2), len(target)


def main():
    start = time.monotonic()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arm", choices=("bolmo", "olmo2"))
    args = parser.parse_args()
    remote = args.arm == "bolmo"
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    model = AutoModelForCausalLM.from_pretrained(
        "/inputs/model", trust_remote_code=remote, local_files_only=True,
        attn_implementation="eager", dtype=torch.float32,
    ).eval()
    tokenizer = AutoTokenizer.from_pretrained("/inputs/model", trust_remote_code=remote, local_files_only=True)
    tests = json.loads(Path("/inputs/cases.json").read_text())
    ready = time.monotonic() - start
    Path("/outputs/runtime.json").write_text(json.dumps({
        "startup_seconds": ready, "torch": version("torch"), "transformers": version("transformers"),
        "native_classes": [type(model).__name__, type(tokenizer).__name__],
    }, indent=2) + "\n")
    scorer = bolmo_score if remote else olmo_score
    with torch.inference_mode(), Path("/outputs/likelihood.jsonl").open("x") as output:
        for case in tests:
            start = time.monotonic()
            bits, tokens = scorer(model, tokenizer, case["prefix"], case["continuation"])
            length = len(case["continuation"].encode("utf-8"))
            row = {"id": case["id"], "score_bytes": length, "score_tokens": tokens, "nll_bits": bits,
                   "bits_per_byte": bits / length, "seconds": time.monotonic() - start}
            output.write(json.dumps(row, allow_nan=False) + "\n")
            output.flush()


if __name__ == "__main__":
    main()
