"""Expose the pinned Qwen runtime to the Rust audit and offline model runner."""

from argparse import ArgumentParser
from hashlib import sha256
from itertools import batched
import json
from pathlib import Path
import struct
import sys

from safetensors import safe_open
import torch
from transformers import AutoModelForCausalLM, AutoTokenizer

OPERATORS = ("+", "-", "==", "!=")
PAIRS = (OPERATORS[:2], OPERATORS[2:])
WIDTH = 896
MAX_TOKENS = 256
BATCH = 8
SHAM_SALT = "violet-rust-tune-sham-v1:"
MASK = "[MASK]"


def rows(labeled):
    keys = {"id", "prefix", "suffix", "choices"}
    if labeled:
        keys.add("target")
    records = []
    ids = set()
    for line in sys.stdin:
        row = json.loads(line)
        if set(row) != keys or any(type(row[key]) is not str for key in ("id", "prefix", "suffix")):
            raise ValueError("invalid operator completion envelope")
        if row["id"] in ids or not row["id"] or MASK in row["prefix"] or MASK in row["suffix"]:
            raise ValueError("invalid ID or extra mask")
        if type(row["choices"]) is not list or tuple(row["choices"]) not in PAIRS:
            raise ValueError("choices differ from the fixed operator groups")
        if labeled and row["target"] not in row["choices"]:
            raise ValueError("training target is outside its operator group")
        ids.add(row["id"])
        records.append(row)
    if not records:
        raise ValueError("empty operator completion input")
    return records


def prompt_ids(tokenizer, row):
    prefix, suffix = row["prefix"], row["suffix"]
    choices = ", ".join(row["choices"])
    instruction = (
        "The Rust source below contains one masked operator. Return only the original operator.\n"
        f"Allowed operators: {choices}\n```rust\n"
    )

    def encode(left, right):
        message = {"role": "user", "content": instruction + left + MASK + right + "\n```"}
        return tokenizer.apply_chat_template([message], tokenize=True, add_generation_prompt=True)

    full = encode(prefix, suffix)
    if len(full) <= MAX_TOKENS:
        return full, False
    best = encode("", "")
    if len(best) > MAX_TOKENS:
        raise ValueError("operator prompt overhead exceeds the context cap")
    low, high = 1, len(prefix) + len(suffix) - 1
    while low <= high:
        budget = (low + high) // 2
        left = min(len(prefix), max((budget + 1) // 2, budget - len(suffix)))
        right = budget - left
        tokens = encode(prefix[len(prefix) - left:], suffix[:right])
        if len(tokens) <= MAX_TOKENS:
            best = tokens
            low = budget + 1
        else:
            high = budget - 1
    return best, True


class Qwen:
    def __init__(self, checkpoint):
        torch.set_num_threads(6)
        torch.set_num_interop_threads(1)
        torch.use_deterministic_algorithms(True)
        self.tokenizer = AutoTokenizer.from_pretrained(checkpoint, local_files_only=True)
        self.model = AutoModelForCausalLM.from_pretrained(
            checkpoint, torch_dtype=torch.float32, local_files_only=True,
            attn_implementation="sdpa", use_safetensors=True,
        ).eval()
        assert self.model.lm_head.bias is None
        self.norm = self.model.model.norm
        if tuple(self.norm.weight.shape) != (WIDTH,) or self.norm.weight.dtype != torch.float32:
            raise ValueError("unexpected final norm shape, name, or dtype")
        if self.model.lm_head.weight.data_ptr() != self.model.model.embed_tokens.weight.data_ptr():
            raise ValueError("checkpoint output and input weights are not tied")
        encodings = [self.tokenizer.encode(operator, add_special_tokens=False) for operator in OPERATORS]
        if any(len(ids) != 1 for ids in encodings):
            raise ValueError("expected one bare non-special token per Rust operator")
        self.ids = [ids[0] for ids in encodings]
        if len(set(self.ids)) != len(OPERATORS) or self.tokenizer.pad_token_id is None:
            raise ValueError("operator IDs or padding token are invalid")
        with safe_open(checkpoint / "model.safetensors", framework="pt", device="cpu") as raw:
            self.gamma = raw.get_tensor("model.norm.weight")
            embedding = raw.get_slice("model.embed_tokens.weight")
            self.head = torch.stack([embedding[token, :] for token in self.ids])
        if self.gamma.dtype != torch.bfloat16 or self.head.dtype != torch.bfloat16:
            raise ValueError("expected raw BF16 tensors in checkpoint")
        if not torch.equal(self.gamma.float(), self.norm.weight):
            raise ValueError("native model did not load exact raw norm values")
        if not torch.equal(self.head.float(), self.model.lm_head.weight[self.ids]):
            raise ValueError("native model did not load exact raw operator embeddings")

    @torch.inference_mode()
    def forward(self, records):
        for batch in batched(records, BATCH):
            contexts = [prompt_ids(self.tokenizer, row) for row in batch]
            sizes = torch.tensor([len(tokens) for tokens, _ in contexts])
            tokens = [torch.tensor(ids) for ids, _ in contexts]
            padded = torch.nn.utils.rnn.pad_sequence(
                tokens, batch_first=True, padding_value=self.tokenizer.pad_token_id,
            )
            mask = torch.arange(padded.shape[1])[None, :] < sizes[:, None]
            batch_indices = torch.arange(len(batch))
            last_indices = sizes - 1
            captured = []

            def capture(_module, args):
                captured.append(args[0][batch_indices, last_indices, :])

            hook = self.norm.register_forward_pre_hook(capture)
            try:
                hidden = self.model.model(input_ids=padded, attention_mask=mask, use_cache=False)
            finally:
                hook.remove()
            (residual,) = captured
            variance = residual.pow(2).mean(-1, keepdim=True)
            normalized = residual * torch.rsqrt(variance + self.norm.variance_epsilon)
            last_hidden = hidden.last_hidden_state[batch_indices, last_indices, :]
            if not torch.equal(normalized * self.gamma, last_hidden):
                raise ValueError("final norm decomposition differs from native forward")
            logits = self.model.lm_head(last_hidden)[:, self.ids]
            if not torch.isfinite(normalized).all() or not torch.isfinite(logits).all():
                raise ValueError("nonfinite model inference output")
            for idx, row in enumerate(batch):
                pair = PAIRS.index(tuple(row["choices"]))
                scores = logits[idx, 2 * pair:2 * pair + 2].tolist()
                yield row, pair, scores, normalized[idx], contexts[idx]


def emit_audit(model, records):
    stream = sys.stdout.buffer
    stream.write(b"VIOLET01")
    stream.write(struct.pack("<6I", len(records), WIDTH, *model.ids))
    storage = torch.cat((model.gamma, model.head.flatten())).view(torch.int16).tolist()
    stream.write(struct.pack(f"<{len(storage)}H", *(value & 0xffff for value in storage)))
    for index in range(WIDTH):
        stream.write(sha256(f"{SHAM_SALT}{index}".encode()).digest())
    for row, pair, scores, normalized, (tokens, truncated) in model.forward(records):
        stream.write(struct.pack("<4I2f", pair, row["choices"].index(row["target"]), len(tokens), truncated, *scores))
        stream.write(struct.pack(f"<{WIDTH}f", *normalized.tolist()))


def emit_predictions(model, records, probes):
    def bits(value):
        return f"0x{value.view(torch.int16).item() & 0xffff:04x}"

    print(json.dumps({
        "token_ids": dict(zip(OPERATORS, model.ids)),
        "probes": [{
            "index": index,
            "gamma_bf16_hex": bits(model.gamma[index]),
            "gamma": model.gamma[index].item(),
            "output_weights": dict(zip(OPERATORS, model.head[:, index].tolist())),
        } for index in probes],
    }, allow_nan=False))
    for row, _pair, logits, normalized, (tokens, truncated) in model.forward(records):
        winner = 0 if logits[0] >= logits[1] else 1
        print(json.dumps({
            "id": row["id"], "operator": row["choices"][winner],
            "logits": dict(zip(row["choices"], logits)), "tokens": len(tokens),
            "truncated": truncated, "normalized": normalized[probes].tolist(),
        }, allow_nan=False))


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("audit", "predict"))
    parser.add_argument("checkpoint", type=Path)
    parser.add_argument("--probe", nargs=2, type=int)
    args = parser.parse_args()
    if args.mode == "predict" and (args.probe is None or len(set(args.probe)) != 2
                                  or any(not 0 <= index < WIDTH for index in args.probe)):
        parser.error("prediction requires two distinct norm probe coordinates")
    records = rows(labeled=args.mode == "audit")
    model = Qwen(args.checkpoint)
    if args.mode == "audit":
        emit_audit(model, records)
    else:
        emit_predictions(model, records, args.probe)


if __name__ == "__main__":
    main()
