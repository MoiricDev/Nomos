"""Run frozen right-flank and layer-23 projection interventions on Open-dCoder."""

from hashlib import sha256
import json
from pathlib import Path
import sys
from time import monotonic_ns

from safetensors import safe_open
import torch

from dcoder import Denoiser
from models_dcoder import limited_logits, masked_context


CHECKPOINT = Path("/checkpoint")
TENSOR = "model.layers.23.self_attn.o_proj.weight"
LAYER_COUNT = 24
TOKEN_IDS = {"+": 488, "-": 481, "==": 621, "!=": 961}


def emit(value):
    print(json.dumps(value, allow_nan=False), flush=True)


def fingerprint(weight):
    return sha256(weight.detach().to(torch.bfloat16).view(torch.uint16).numpy().tobytes()).hexdigest()


def observe_seam(model, context, seam):
    calls = []
    handles = []

    def bind(layer):
        def observe(_module, _args, kwargs):
            if kwargs["attention_mask"] is not seam or kwargs["is_causal"]:
                raise ValueError("incorrect seam mask at attention boundary")
            calls.append(layer)
        return observe

    for index, block in enumerate(model.model.layers):
        handles.append(block.self_attn.register_forward_pre_hook(bind(index), with_kwargs=True))
    try:
        tokens, slot, choices, _ = context
        logits = limited_logits(model, tokens, slot, choices, attention_mask=seam)
    finally:
        for handle in handles:
            handle.remove()
    if calls != list(range(LAYER_COUNT)):
        raise ValueError("seam was not observed at every frozen layer")
    return logits, calls


def score(model, row, context, neutral_id, projection, original, first):
    tokens, slot, options, truncated = context
    option_ids = dict(zip(row["choices"], options, strict=True))
    if option_ids != {op: TOKEN_IDS[op] for op in row["choices"]}:
        raise ValueError(f"Open-dCoder operator vocabulary changed: {row['id']}")
    length = tokens.shape[1]
    neutral = tokens.clone()
    neutral[:, slot + 1:] = neutral_id
    if not torch.equal(tokens[:, :slot + 1], neutral[:, :slot + 1]) or not (neutral.shape == tokens.shape):
        raise ValueError("neutral suffix changed left tokens or sequence length")
    if torch.equal(tokens, neutral):
        raise ValueError(f"neutral suffix did not change any token: {row['id']}")
    seam = torch.ones((length, length), dtype=torch.bool)
    seam[:slot + 1, slot + 1:] = False
    answers, timings = {}, {}
    audit = {}

    def forward(arm, supplied, mask=None):
        start = monotonic_ns()
        answers[arm] = limited_logits(model, supplied, slot, options, attention_mask=mask)
        timings[arm] = monotonic_ns() - start

    forward("real", tokens)
    forward("neutral", neutral)
    if first:
        start = monotonic_ns()
        answers["seam-real"], audit["observed_seam_attention_layers"] = observe_seam(model, context, seam)
        timings["seam-real"] = monotonic_ns() - start
        full = model(input_ids=tokens, use_cache=False, is_causal=False).logits[0, slot - 1, options]
        if not torch.allclose(answers["real"], full, atol=1e-4, rtol=1e-5):
            raise ValueError("restricted head differs from the shifted full vocabulary readout")
        audit["full_head_max_logit_error"] = (full - answers["real"]).abs().max().item()
    else:
        forward("seam-real", tokens, seam)
    forward("seam-neutral", neutral, seam)
    projection.zero_()
    try:
        if first:
            audit.update(projection_zero_sha256=fingerprint(projection),
                         projection_zero_nonzero=int(torch.count_nonzero(projection)))
        forward("zero-real", tokens)
        forward("zero-neutral", neutral)
    finally:
        projection.copy_(original)
    if first:
        audit["projection_restored_sha256"] = fingerprint(projection)
    forward("restored", tokens)
    if not all(torch.isfinite(logits).all() for logits in answers.values()):
        raise ValueError("nonfinite restricted scores")
    seam_error = (answers["seam-real"] - answers["seam-neutral"]).abs().max().item()
    restore_error = (answers["real"] - answers["restored"]).abs().max().item()
    return {
        "id": row["id"], "option_ids": option_ids, "slot_index": slot, "tokens": length,
        "retained_right_tokens": length - slot - 1, "truncated": truncated,
        "changed_right_tokens": int(torch.count_nonzero(tokens != neutral)),
        "seam_max_logit_difference": seam_error, "restore_max_logit_difference": restore_error,
        "arms": {arm: {"logits": dict(zip(row["choices"], scores.tolist(), strict=True)),
                       "operator": row["choices"][scores.argmax().item()], "forward_wall_ns": timings[arm]}
                 for arm, scores in answers.items()},
    }, audit


@torch.inference_mode()
def main():
    records = [json.loads(line) for line in sys.stdin]
    start = monotonic_ns()
    denoiser = Denoiser(CHECKPOINT)
    load_ns = monotonic_ns() - start
    torch.use_deterministic_algorithms(True)
    model, tokenizer = denoiser.model, denoiser.tokenizer
    if (len(model.model.layers) != LAYER_COUNT or denoiser.mask != 151643
            or model.model.layers[-1].self_attn.o_proj.bias is not None):
        raise ValueError("pinned Open-dCoder architecture changed")
    projection = model.get_parameter(TENSOR)
    original = projection.detach().clone()
    if original.dtype != torch.float32 or tuple(original.shape) != (896, 896):
        raise ValueError("unexpected attention projection runtime tensor")
    with safe_open(CHECKPOINT / "model.safetensors", framework="pt", device="cpu") as checkpoint:
        stored = checkpoint.get_tensor(TENSOR)
        if stored.dtype != torch.bfloat16 or not torch.equal(stored.float(), original):
            raise ValueError("attention projection differs from raw BF16 checkpoint")
    (neutral_id,) = tokenizer.encode(" ", add_special_tokens=False)
    initial = {
        "torch_version": torch.__version__, "threads": torch.get_num_threads(),
        "inter_op_threads": torch.get_num_interop_threads(), "load_ns": load_ns,
        "neutral_token_id": neutral_id, "mask_token_id": denoiser.mask,
        "tensor": TENSOR, "projection_shape": list(original.shape), "projection_dtype": str(stored.dtype),
        "projection_orientation": "output feature by attention head feature",
        "projection_nonzero": int(torch.count_nonzero(original)),
        "projection_l2_norm": torch.linalg.vector_norm(original.double()).item(),
        "projection_original_sha256": fingerprint(stored),
    }
    for index, row in enumerate(records):
        context = masked_context(tokenizer, denoiser.mask, row)
        result, audit = score(model, row, context, neutral_id, projection, original, index == 0)
        if index == 0:
            initial.update(audit_case=row["id"], **audit)
        emit(result)
    if not torch.equal(projection, original) or initial["projection_restored_sha256"] != initial["projection_original_sha256"]:
        raise ValueError("runtime projection was not restored exactly")
    emit({"readback": initial})


if __name__ == "__main__":
    main()
