"""Capture the final down-projection input and pre-RMS residual, or predict with a loaded checkpoint."""

from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
import json
import struct
import sys

from safetensors import safe_open
import torch

from qwen_bridge import BATCH, OPERATORS, WIDTH, Qwen, rows

CHANNELS = 4864
TENSOR = "model.layers.23.mlp.down_proj.weight"
SHAM_SALT = "violet-wsp-rust-sham-v1:"


class WeightSpaceQwen(Qwen):
    def __init__(self, checkpoint):
        super().__init__(checkpoint)
        self.down = self.model.model.layers[-1].mlp.down_proj
        if len(self.model.model.layers) != 24 or tuple(self.down.weight.shape) != (WIDTH, CHANNELS):
            raise ValueError("unexpected final MLP projection")
        if self.down.bias is not None:
            raise ValueError("expected bias-free down projection")

    def forward_trace(self, records):
        residuals, activations = [], []

        def collect_residual(_module, args):
            residuals.append(args[0])

        def collect_activations(_module, args):
            activations.append(args[0])

        residual_hook = self.norm.register_forward_pre_hook(collect_residual)
        activation_hook = self.down.register_forward_pre_hook(collect_activations)
        try:
            for index, item in enumerate(self.forward(records)):
                if index % BATCH == 0:
                    residual, = residuals
                    activation, = activations
                    residuals.clear()
                    activations.clear()
                batch_index = index % BATCH
                last_position = len(item[-1][0]) - 1
                yield item, residual[batch_index, last_position], activation[batch_index, last_position]
        finally:
            residual_hook.remove()
            activation_hook.remove()


def write_floats(stream, vector):
    stream.write(struct.pack(f"<{vector.numel()}f", *vector.tolist()))


def write_bf16(stream, tensor):
    if tensor.dtype != torch.bfloat16:
        raise ValueError("expected raw BF16 storage")
    stream.write(tensor.contiguous().view(torch.int16).numpy().astype("<i2", copy=False).tobytes())


def emit_trace(model, records, checkpoint):
    stream = sys.stdout.buffer
    stream.write(b"VWSP0001")
    stream.write(struct.pack("<7Id", len(records), WIDTH, CHANNELS, *model.ids,
                             model.norm.variance_epsilon))
    write_bf16(stream, model.gamma)
    write_bf16(stream, model.head.flatten())
    with safe_open(checkpoint / "model.safetensors", framework="pt", device="cpu") as raw:
        weights = raw.get_tensor(TENSOR)
        if not torch.equal(weights.float(), model.down.weight):
            raise ValueError("native final down-projection does not match raw checkpoint")
        # Channel-major so a Rust worker can scan contiguous columns.
        write_bf16(stream, weights.T)
    stream.write(bytes((sha256(f"{SHAM_SALT}{i}".encode()).digest()[0] & 1)
                       for i in range(WIDTH)))
    for (row, pair, logits, _, _), residual, activation in model.forward_trace(records):
        stream.write(struct.pack("<2I2f", pair, row["choices"].index(row["target"]), *logits))
        write_floats(stream, residual)
        write_floats(stream, activation)


def emit_predictions(model, records):
    print(json.dumps({"token_ids": dict(zip(OPERATORS, model.ids))}))
    token_batches = []

    def capture_tokens(_module, _args, full_logits):
        token_batches.append(full_logits.argmax(dim=1).tolist())

    hook = model.model.lm_head.register_forward_hook(capture_tokens)
    try:
        for index, (row, pair, logits, _, (tokens, truncated)) in enumerate(model.forward(records)):
            if index % BATCH == 0:
                first_tokens, = token_batches
                token_batches.clear()
            first_token = first_tokens[index % BATCH]
            winner = 0 if logits[0] >= logits[1] else 1
            print(json.dumps({
                "id": row["id"], "operator": row["choices"][winner],
                "logits": dict(zip(row["choices"], logits)),
                "tokens": len(tokens), "truncated": truncated,
                "unrestricted_first_token": first_token,
                "unrestricted_is_allowed": first_token in model.ids[2 * pair:2 * pair + 2],
                "unrestricted_token_text": model.tokenizer.decode([first_token]),
            }, allow_nan=False))
    finally:
        hook.remove()


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("fit", "predict"))
    parser.add_argument("checkpoint", type=Path)
    args = parser.parse_args()
    records = rows(labeled=args.mode == "fit")
    model = WeightSpaceQwen(args.checkpoint)
    if args.mode == "fit":
        emit_trace(model, records, args.checkpoint)
    else:
        emit_predictions(model, records)


if __name__ == "__main__":
    main()
