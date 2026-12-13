"""Score a single token-equivalent Rust operator slot with pinned Open-dCoder."""

from argparse import ArgumentParser
import json
from pathlib import Path
import sys
from time import monotonic_ns, process_time_ns

import torch
from dcoder import Denoiser


CONTEXT_CAP = 256


def masked_context(tokenizer, mask_id, row):
    prefix, suffix = row["prefix"], row["suffix"]
    completions = [prefix + operator + suffix for operator in row["choices"]]
    encodings = [tokenizer.encode(text, add_special_tokens=False) for text in completions]
    for tokens, text in zip(encodings, completions, strict=True):
        if mask_id in tokens or tokenizer.decode(tokens, clean_up_tokenization_spaces=False) != text:
            raise ValueError(f"nonliteral encoding for {row['id']}")
    left_encoding, right_encoding = encodings
    differences = [index for index, (left, right) in enumerate(zip(*encodings)) if left != right]
    if len(left_encoding) != len(right_encoding) or len(differences) != 1:
        raise ValueError(f"operator replacements do not share one native token slot: {row['id']}")
    (slot,) = differences
    option_ids = [tokens[slot] for tokens in encodings]
    before = tokenizer.decode(left_encoding[:slot], clean_up_tokenization_spaces=False)
    after = tokenizer.decode(left_encoding[slot + 1:], clean_up_tokenization_spaces=False)
    if (before + " " != prefix or after != suffix or
            [tokenizer.decode([token], clean_up_tokenization_spaces=False) for token in option_ids]
            != [" " + operator for operator in row["choices"]]):
        raise ValueError(f"operator tokens do not reconstruct source: {row['id']}")

    available_right = len(left_encoding) - slot - 1
    left = min(slot, max(127, CONTEXT_CAP - 1 - available_right))
    right = min(available_right, CONTEXT_CAP - 1 - left)
    if left == 0 or right == 0:
        raise ValueError(f"both code flanks must reach the denoiser: {row['id']}")
    masked = left_encoding[slot - left:slot] + [mask_id] + left_encoding[slot + 1:slot + 1 + right]
    return torch.tensor([masked]), left, option_ids, len(left_encoding) > len(masked)


def limited_logits(model, tokens, slot, option_ids, attention_mask=None):
    # The release shifts logits to the right by one position before reading
    # masks. Position slot-1 can attend to both flanks in the released model.
    states = model.model(input_ids=tokens, attention_mask=attention_mask, use_cache=False,
                         is_causal=False).last_hidden_state
    return torch.nn.functional.linear(states[0, slot - 1], model.lm_head.weight[option_ids])


def audit_native(model, tokenizer, context, expected):
    tokens, slot, option_ids, _ = context
    native = model(input_ids=tokens, use_cache=False, is_causal=False).logits
    shifted = torch.cat((native[:, :1], native[:, :-1]), dim=1)
    reference = shifted[0, slot, option_ids]
    if not torch.allclose(reference, expected, atol=1e-4, rtol=1e-5):
        raise ValueError("restricted logits differ from the released shifted LM head")
    (space_id,) = tokenizer.encode(" ", add_special_tokens=False)
    perturbed = tokens.clone()
    perturbed[0, slot + 1:] = space_id
    bidirectional_changed = limited_logits(model, perturbed, slot, option_ids)
    positions = tokens.shape[1]
    causal = torch.ones((positions, positions), dtype=torch.bool).tril()
    causal_original = limited_logits(model, tokens, slot, option_ids, attention_mask=causal)
    causal_changed = limited_logits(model, perturbed, slot, option_ids, attention_mask=causal)
    differences = {
        "native_head_max_abs_difference": (reference - expected).abs().max().item(),
        "bidirectional_suffix_max_abs_difference": (expected - bidirectional_changed).abs().max().item(),
        "causal_suffix_max_abs_difference": (causal_original - causal_changed).abs().max().item(),
    }
    if (differences["bidirectional_suffix_max_abs_difference"] <= 1e-4 or
            differences["causal_suffix_max_abs_difference"] > 1e-4):
        raise ValueError("suffix intervention did not discriminate bidirectional from causal attention")
    return differences


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--skip-audit", action="store_true")
    args = parser.parse_args()
    records = [json.loads(line) for line in sys.stdin]
    torch.use_deterministic_algorithms(True)
    load_start = monotonic_ns()
    denoiser = Denoiser(Path("/checkpoint"))
    load_ns = monotonic_ns() - load_start
    first = None
    with torch.inference_mode():
        for row in records:
            context = masked_context(denoiser.tokenizer, denoiser.mask, row)
            tokens, slot, option_ids, truncated = context
            cpu_start = process_time_ns()
            start = monotonic_ns()
            logits = limited_logits(denoiser.model, tokens, slot, option_ids)
            wall_ns = monotonic_ns() - start
            cpu_ns = process_time_ns() - cpu_start
            scores = dict(zip(row["choices"], logits.tolist(), strict=True))
            if first is None:
                first = (row["id"], context, logits)
            print(json.dumps({
                "id": row["id"], "operator": max(row["choices"], key=scores.__getitem__), "logits": scores,
                "token_ids": dict(zip(row["choices"], option_ids, strict=True)),
                "mask_index": slot, "tokens": tokens.shape[1], "truncated": truncated,
                "forward_wall_ns": wall_ns, "forward_process_cpu_ns": cpu_ns,
            }, allow_nan=False))
        readback = {"mask_token_id": denoiser.mask, "torch_version": torch.__version__, "load_ns": load_ns,
                    "threads": torch.get_num_threads(), "inter_op_threads": torch.get_num_interop_threads()}
        if not args.skip_audit:
            ident, context, logits = first
            readback.update(audit_case=ident, audit=audit_native(denoiser.model, denoiser.tokenizer, context, logits))
    print(json.dumps({"readback": readback}, allow_nan=False))


if __name__ == "__main__":
    main()
