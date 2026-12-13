"""Apply a checked projection edit to the local Transformers text model."""

from hashlib import sha256
import json
from os import sched_getaffinity
from struct import pack
import sys
from time import monotonic_ns, process_time_ns

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer, __version__ as transformers_version

PROJECTIONS = {
    "gpt2": ("transformer.h.5.attn.c_proj.weight", (768, 768), {"attn_implementation": "eager"}),
    "mamba-130m": ("backbone.layers.11.mixer.out_proj.weight", (768, 1536), {"use_mambapy": False}),
}
POSITION_CAP = 1024


def announce(value):
    print(json.dumps(value, sort_keys=True, allow_nan=False), flush=True)


def weight_hash(tensor):
    little_endian = tensor.detach().contiguous().numpy().astype("<f4", copy=False)
    return sha256(little_endian.tobytes()).hexdigest()


def token_hash(tokens):
    return sha256(pack(f"<{len(tokens)}I", *tokens)).hexdigest()


def prepare(tokenizer, row):
    raw = row["case"]["text"].encode("utf-8")
    cap = row["case"]["cap"]
    first, second = (raw.rindex(b" ", 0, cap // denominator) for denominator in (4, 2))
    pieces = raw[:first], raw[first:second], raw[second:]

    def encode(bytes_):
        return tokenizer.encode(bytes_.decode("utf-8"), add_special_tokens=False)

    a, b, c = map(encode, pieces)
    original = encode(raw)
    intact, rotated = a + b + c, b + a + c
    for tokens, expected in ((original, raw), (intact, raw), (rotated, pieces[1] + pieces[0] + pieces[2])):
        if tokenizer.decode(tokens, clean_up_tokenization_spaces=False).encode("utf-8") != expected:
            raise ValueError(f"tokenizer failed byte round trip for {row['id']}")
        if not 1 <= len(tokens) <= POSITION_CAP:
            raise ValueError("prefix exceeds the common position cap")
    context_tokens = len(a) + len(b)
    if len({tuple(intact[:context_tokens]), tuple(rotated[:context_tokens])}) != 2:
        raise ValueError("rotated context did not change the early token order")
    return {"original": original, "intact": intact, "rotated": rotated, "suffix": c,
            "prefix_bytes": len(raw), "suffix_bytes": len(pieces[2]), "context_tokens": context_tokens,
            "prefix_sha256": sha256(raw).hexdigest(), "suffix_sha256": sha256(pieces[2]).hexdigest()}


def forward(model, bos, tokens, condition, timing):
    teacher = torch.tensor([[bos, *tokens[:-1]]], dtype=torch.long)
    targets = torch.tensor(tokens, dtype=torch.long)
    cpu_start = process_time_ns()
    wall_start = monotonic_ns()
    logits = model(input_ids=teacher, use_cache=False).logits
    wall_ns = monotonic_ns() - wall_start
    cpu_ns = process_time_ns() - cpu_start
    timing.append({"condition": condition, "positions": len(tokens), "wall_ns": wall_ns, "process_cpu_ns": cpu_ns})
    return torch.nn.functional.cross_entropy(logits[0], targets, reduction="none")


def loss(model, bos, prepared):
    original, intact, rotated = (prepared[key] for key in ("original", "intact", "rotated"))
    start = prepared["context_tokens"]
    timing = []
    intact_nll = forward(model, bos, intact, "intact", timing)
    rotated_nll = forward(model, bos, rotated, "rotated", timing)
    native_nll = intact_nll if intact == original else forward(model, bos, original, "canonical", timing)
    return {"prefix_nats": native_nll.sum(dtype=torch.float64).item(),
            "intact_suffix_nats": intact_nll[start:].sum(dtype=torch.float64).item(),
            "rotated_suffix_nats": rotated_nll[start:].sum(dtype=torch.float64).item(),
            "calls": timing}


def main():
    _, name, checkpoint, shard = sys.argv
    path, shape, config = PROJECTIONS[name]
    order = ("baseline", "zeroed", "sham", "restored") if shard == "1" else (
        "baseline", "sham", "zeroed", "restored",
    )
    torch.set_num_threads(6)
    torch.set_num_interop_threads(1)
    load_start = monotonic_ns()
    model = AutoModelForCausalLM.from_pretrained(
        checkpoint, torch_dtype=torch.float32, local_files_only=True,
        trust_remote_code=False, **config,
    ).eval()
    tokenizer = AutoTokenizer.from_pretrained(checkpoint, local_files_only=True, trust_remote_code=False)
    load_ns = monotonic_ns() - load_start
    bos = model.config.bos_token_id
    projection = model.get_parameter(path)
    if tuple(projection.shape) != shape or projection.dtype != torch.float32:
        raise ValueError("projection differs from pinned shape or precision")
    articles = {row["id"]: prepare(tokenizer, row) for row in map(json.loads, sys.stdin)}
    scores = {key: {} for key in articles}

    with torch.inference_mode():
        snapshot = projection.clone()
        zero = torch.zeros_like(snapshot)
        row_parity = torch.arange(shape[0])[:, None]
        column_parity = torch.arange(shape[1])[None, :]
        checkerboard = 1 - 2 * ((row_parity + column_parity) % 2)
        sham = snapshot + snapshot.roll((1, 1), (0, 1)) * checkerboard
        replacements = {"baseline": snapshot, "zeroed": zero, "sham": sham, "restored": snapshot}
        states = {}
        for state in order:
            update_start = monotonic_ns()
            if state != "baseline":
                projection.copy_(replacements[state])
            update_ns = monotonic_ns() - update_start
            delta = projection.to(torch.float64) - snapshot.to(torch.float64)
            states[state] = {
                "sha256": weight_hash(projection), "changed": int(delta.count_nonzero()),
                "edit_l2": delta.norm().item(), "update_wall_ns": update_ns,
                "all_zero": not bool(projection.count_nonzero()),
            }
            model(input_ids=torch.tensor([[bos] * 32]), use_cache=False)
            for id_, prepared in articles.items():
                scores[id_][state] = loss(model, bos, prepared)

    original, target, placebo, restored = (states[key] for key in ("baseline", "zeroed", "sham", "restored"))
    if (original["sha256"] != restored["sha256"] or not target["all_zero"]
            or target["changed"] != placebo["changed"] or target["changed"] != projection.numel()
            or abs(target["edit_l2"] / placebo["edit_l2"] - 1.0) > 1e-6):
        raise ValueError("weight states failed validation")
    announce({"projection": path, "shape": shape, "states": states, "order": order,
              "projection_bytes": projection.numel() * projection.element_size(),
              "projection_elements": projection.numel(),
              "model_parameters": sum(param.numel() for param in model.parameters()),
              "load_wall_ns": load_ns, "bos": bos, "torch_version": torch.__version__,
              "transformers_version": transformers_version, "threads": torch.get_num_threads(),
              "inter_op_threads": torch.get_num_interop_threads(), "cpu_affinity": sorted(sched_getaffinity(0))})
    for id_, prepared in articles.items():
        token_keys = ("original", "intact", "rotated", "suffix")
        metadata = {key: value for key, value in prepared.items() if key not in token_keys}
        announce({"id": id_, "scores": scores[id_], **metadata,
                  "token_counts": {key: len(prepared[key]) for key in token_keys},
                  "token_sha256": {key: token_hash(prepared[key]) for key in token_keys}})


if __name__ == "__main__":
    main()
