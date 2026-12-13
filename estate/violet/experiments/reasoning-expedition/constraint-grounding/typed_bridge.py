"""Read a restricted set of next-token logits from the offline Qwen checkpoint."""

import json
import math
import sys
from hashlib import sha256
from time import monotonic_ns

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer

BATCH = 4
PROMPT_TOKENS = 1536
MAX_REQUESTS = 48
MAX_REQUEST_BYTES = 262_144
CHOICE_FAMILIES = (frozenset("ABCD"), frozenset("01?"))


def read_requests(stream):
    requests = []
    seen = set()
    while raw := stream.readline(MAX_REQUEST_BYTES + 1):
        line = len(requests) + 1
        if len(requests) == MAX_REQUESTS or len(raw) > MAX_REQUEST_BYTES:
            raise ValueError(f"request line {line} exceeds the bounded stage")
        row = json.loads(raw)
        if not isinstance(row, dict) or row.keys() != {"id", "prompt", "choices"}:
            raise ValueError(f"request line {line} must contain id, prompt and choices")
        ident, prompt, choices = row["id"], row["prompt"], row["choices"]
        if not isinstance(ident, str) or not ident or ident in seen:
            raise ValueError(f"request line {line} has an empty, duplicate or non-string id")
        if not isinstance(prompt, str) or not prompt:
            raise ValueError(f"request line {line} must have a nonempty string prompt")
        if not isinstance(choices, list) or not choices or not all(isinstance(label, str) for label in choices):
            raise ValueError(f"request line {line} must have a nonempty list of choice labels")
        labels = set(choices)
        if len(labels) != len(choices) or not any(labels <= family for family in CHOICE_FAMILIES):
            raise ValueError(f"request line {line} must offer distinct choices from one label family")
        seen.add(ident)
        requests.append(row)
    if not requests:
        raise ValueError("request count outside the bounded stage")
    return requests


def label_tokens(requests, tokenizer, vocab_size):
    labels = sorted({label for row in requests for label in row["choices"]})
    token_ids = {}
    for label in labels:
        ids = tokenizer.encode(label, add_special_tokens=False)
        if (
            len(ids) != 1
            or not 0 <= ids[0] < vocab_size
            or ids[0] in tokenizer.all_special_ids
            or tokenizer.decode(ids, clean_up_tokenization_spaces=False) != label
        ):
            raise ValueError(f"choice {label!r} is not one exact non-special token")
        token_ids[label] = ids[0]
    if len(set(token_ids.values())) != len(token_ids):
        raise ValueError("multiple labels share a token ID")
    return token_ids


@torch.inference_mode()
def main():
    requests = read_requests(sys.stdin.buffer)
    torch.set_num_threads(6)
    torch.set_num_interop_threads(1)
    torch.use_deterministic_algorithms(True)
    start = monotonic_ns()
    tokenizer = AutoTokenizer.from_pretrained(
        "/checkpoint", local_files_only=True, padding_side="left"
    )
    model = AutoModelForCausalLM.from_pretrained(
        "/checkpoint", torch_dtype=torch.float32, local_files_only=True,
        attn_implementation="sdpa", use_safetensors=True,
    ).eval()
    if (model.config.model_type, model.config.hidden_size, model.config.num_hidden_layers) != (
        "qwen2", 1536, 28
    ):
        raise ValueError("expected the pinned Qwen2.5-1.5B-Instruct architecture")
    if any(p.device.type != "cpu" or p.dtype != torch.float32 for p in model.parameters()):
        raise ValueError("expected all model parameters in CPU float32")
    head = model.lm_head
    tokens = label_tokens(requests, tokenizer, head.weight.shape[0])
    print(json.dumps({
        "load_ns": monotonic_ns() - start,
        "torch": torch.__version__,
        "batch": BATCH,
        "precision": "float32",
        "threads": torch.get_num_threads(),
        "context_cap": PROMPT_TOKENS,
        "completion_cap": 1,
    }), flush=True)

    for offset in range(0, len(requests), BATCH):
        batch = requests[offset:offset + BATCH]
        chat = [tokenizer.apply_chat_template(
            [{"role": "user", "content": row["prompt"]}],
            tokenize=False, add_generation_prompt=True,
        ) for row in batch]
        inputs = tokenizer(chat, add_special_tokens=False, return_tensors="pt", padding=True)
        if not 0 < inputs.input_ids.shape[1] <= PROMPT_TOKENS:
            raise ValueError("prompt exceeds the frozen token budget")
        mask = inputs.attention_mask
        if not mask[:, -1].all().item():
            raise ValueError("expected the final token of every left-padded prompt")
        # Real tokens start at position zero, independent of the batch padding.
        positions = mask.long().cumsum(dim=-1) - 1
        positions.masked_fill_(mask == 0, 1)

        start = monotonic_ns()
        hidden = model.model(
            input_ids=inputs.input_ids, attention_mask=mask, position_ids=positions,
            use_cache=False, return_dict=True,
        ).last_hidden_state[:, -1]
        if hidden.dtype != torch.float32 or not torch.isfinite(hidden).all().item():
            raise ValueError("unexpected dtype or non-finite final hidden state")
        results = []
        for row, state in zip(batch, hidden, strict=True):
            labels = row["choices"]
            indices = torch.tensor([tokens[label] for label in labels], dtype=torch.long)
            weights = head.weight.index_select(0, indices)
            bias = None if head.bias is None else head.bias.index_select(0, indices)
            values = torch.nn.functional.linear(state, weights, bias).tolist()
            if not all(math.isfinite(value) for value in values):
                raise ValueError(f"non-finite choice logit for {row['id']!r}")
            logits = dict(zip(labels, values, strict=True))
            # max preserves the first offered label when values are equal.
            results.append((max(logits, key=logits.__getitem__), logits))
        wall = monotonic_ns() - start

        for row, attention, (label, logits) in zip(batch, mask, results, strict=True):
            print(json.dumps({
                "id": row["id"],
                "prompt_sha256": sha256(row["prompt"].encode("utf-8")).hexdigest(),
                "text": label,
                "input_tokens": int(attention.sum()),
                "output_tokens": 1,
                "stopped": True,
                "batch_wall_ns": wall,
                "choice_logits": logits,
            }, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
