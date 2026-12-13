"""Measure the pinned SmolVLM path on one four-sheet NOAA development group."""

import argparse
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import resource
import sys
from time import monotonic_ns


CHECKPOINT = Path("/checkpoint")
PROMPT = (
    "These four images show one scene at four successive times. "
    "State only one directly visible observation. Give names, positions or colors if legible."
)
GROUP_SIZE = 4
MAX_NEW_TOKENS = 40


def read_rows(stream):
    rows = json.loads(stream.read(4096))
    if stream.read(1) or not isinstance(rows, list) or len(rows) != GROUP_SIZE:
        raise ValueError("expected one fixed four-sheet group")
    ids = [row["id"] for row in rows]
    if ids not in ([f"w{n:04d}" for n in range(offset, offset + GROUP_SIZE)] for offset in (0, 4)):
        raise ValueError("input rows differ from the NOAA development groups")
    for row in rows:
        if row["file"] != f"/inputs/{row['id']}.png" or row["prompt"] != PROMPT:
            raise ValueError("input path or prompt differs from the frozen vision contract")
    return rows


def normalized_tokens(tokens, eos_token, pad_token):
    """Keep the generated EOS and remove only the batch fill that follows it."""
    if not 1 <= len(tokens) <= MAX_NEW_TOKENS:
        raise ValueError("generation width exceeds its bounds")
    if eos_token in tokens:
        end = tokens.index(eos_token) + 1
        if any(token != pad_token for token in tokens[end:]):
            raise ValueError("unexpected generated tokens after EOS")
        return tokens[:end]
    if len(tokens) != MAX_NEW_TOKENS:
        raise ValueError("generation ended before reaching EOS or its token limit")
    return tokens


def open_image(row):
    from PIL import Image

    raw = Path(row["file"]).read_bytes()
    if sha256(raw).hexdigest() != row["sha256"]:
        raise ValueError("projected artifact hash mismatch")
    with Image.open(BytesIO(raw)) as source:
        if source.format != "PNG" or source.size != (512, 512):
            raise ValueError("unexpected NOAA contact sheet format or dimensions")
        return source.convert("RGB")


def prepare(processor, rows, image_token_id):
    prompts = []
    for row in rows:
        messages = [{"role": "user", "content": [
            {"type": "image"}, {"type": "text", "text": row["prompt"]}]}]
        prompts.append(processor.apply_chat_template(messages, add_generation_prompt=True))
    images = [open_image(row) for row in rows]
    if len(rows) == 1:
        inputs = processor(text=prompts[0], images=images, return_tensors="pt")
    else:
        inputs = processor(text=prompts, images=[[image] for image in images],
                           return_tensors="pt", padding=True)
    # Square sheets yield sixteen local tiles and one global view. Each contributes 64 tokens.
    image_tokens = (inputs["input_ids"] == image_token_id).sum(dim=-1).tolist()
    if image_tokens != [1088] * len(rows):
        raise ValueError(f"unexpected image-token layout: {image_tokens}")
    if list(inputs["pixel_values"].shape) != [len(rows), 17, 3, 512, 512]:
        raise ValueError("unexpected processor pixel tensor layout")
    return inputs


def read_memory(torch, device):
    if device == "cpu":
        return {"peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss}
    return {
        "peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        "peak_cuda_allocated_bytes": torch.cuda.max_memory_allocated(),
        "peak_cuda_reserved_bytes": torch.cuda.max_memory_reserved(),
    }


def split_vision_inputs(torch, model, inputs, device):
    """Use the 4.51.3 Idefics3 vision path on one sheet at a time."""
    pixels = inputs.pop("pixel_values")
    masks = inputs.pop("pixel_attention_mask")
    native = model.model
    patch_size = native.config.vision_config.patch_size
    features = []
    for sheet, mask in zip(pixels, masks, strict=True):
        sheet = sheet.to(device=device, dtype=native.dtype)
        mask = mask.to(device)
        # Match native Idefics3Model's padded tile filter and patch mask.
        valid = (sheet == 0.0).sum(dim=(-1, -2, -3)) != sheet.shape[1:].numel()
        sheet = sheet[valid].contiguous()
        mask = mask[valid].contiguous()
        blocks = mask.unfold(1, patch_size, patch_size).unfold(2, patch_size, patch_size)
        patch_mask = (blocks.sum(dim=(-1, -2)) > 0).bool()
        encoded = native.vision_model(pixel_values=sheet, patch_attention_mask=patch_mask)
        projected = native.connector(encoded.last_hidden_state)
        if list(projected.shape) != [17, 64, native.config.text_config.hidden_size]:
            raise ValueError("unexpected singleton image feature layout")
        features.append(projected)
        del encoded
    result = inputs.to(device)
    result["image_hidden_states"] = torch.cat(features, dim=0)
    return result


def measure_pass(torch, processor, model, rows, device, batch_size, split_vision):
    synchronized = torch.cuda.synchronize if device == "cuda" else lambda: None
    started = monotonic_ns()
    predictions, batch_timings = [], []
    for index in range(0, len(rows), batch_size):
        group = rows[index:index + batch_size]
        batch_start = monotonic_ns()
        inputs = prepare(processor, group, model.config.image_token_id)
        width = inputs["input_ids"].shape[-1]
        synchronized()
        generate_start = monotonic_ns()
        inputs = (split_vision_inputs(torch, model, inputs, device)
                  if split_vision else inputs.to(device))
        generated = model.generate(**inputs, max_new_tokens=MAX_NEW_TOKENS, do_sample=False)
        synchronized()
        generated_ns = monotonic_ns() - generate_start
        if generated.shape[0] != len(group):
            raise ValueError("generation returned an unexpected batch size")
        completions = generated[:, width:].cpu().tolist()
        token_ids = [normalized_tokens(row, model.generation_config.eos_token_id,
                                       model.generation_config.pad_token_id) for row in completions]
        text = processor.batch_decode(token_ids, skip_special_tokens=True)
        for row, ids, completion in zip(group, token_ids, text, strict=True):
            predictions.append({
                "id": row["id"], "input_sha256": row["sha256"],
                "prompt_sha256": sha256(row["prompt"].encode()).hexdigest(),
                "generated_token_ids": ids, "text": completion,
            })
        batch_timings.append({"wall_ns": monotonic_ns() - batch_start, "generate_ns": generated_ns})
    return predictions, {"wall_ns": monotonic_ns() - started, "batches": batch_timings}


def infer(rows, device, batch_size, split_vision):
    import torch
    import transformers
    from transformers import AutoModelForVision2Seq, AutoProcessor

    torch_version = "2.8.0+cu126" if device == "cuda" else "2.8.0+cpu"
    if torch.__version__ != torch_version or transformers.__version__ != "4.51.3":
        raise ValueError("model runtime differs from its version pins")
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.manual_seed(31112026)

    load_started = monotonic_ns()
    if device == "cuda":
        visible = os.environ.get("CUDA_VISIBLE_DEVICES", "")
        if not visible.startswith("GPU-") or "," in visible or torch.cuda.device_count() != 1:
            raise ValueError("expected one explicitly scoped CUDA GPU")
        if torch.version.cuda != "12.6":
            raise ValueError("CUDA runtime differs from its version pin")
        torch.set_float32_matmul_precision("highest")
        torch.backends.cuda.matmul.allow_tf32 = False
        torch.backends.cudnn.allow_tf32 = False

    processor = AutoProcessor.from_pretrained(CHECKPOINT, local_files_only=True, trust_remote_code=False)
    processor.tokenizer.padding_side = "left"
    model = AutoModelForVision2Seq.from_pretrained(
        CHECKPOINT, local_files_only=True, trust_remote_code=False,
        torch_dtype=torch.float32, attn_implementation="eager").eval().to(device)
    if device == "cuda":
        torch.cuda.synchronize()
    model_load_ns = monotonic_ns() - load_started

    with torch.inference_mode():
        cold, cold_timing = measure_pass(torch, processor, model, rows, device, batch_size, split_vision)
        warm, warm_timing = measure_pass(torch, processor, model, rows, device, batch_size, split_vision)
    if cold != warm:
        raise ValueError("generated tokens or text changed on the warm pass")
    return cold, {"model_load_ns": model_load_ns, "cold": cold_timing, "warm": warm_timing}, read_memory(torch, device)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("device", choices=("cpu", "cuda"))
    parser.add_argument("batch_size", type=int, choices=(1, 2, 4))
    parser.add_argument("--split-vision", action="store_true")
    args = parser.parse_args()
    if args.device == "cpu" and args.batch_size != 1:
        parser.error("the CPU baseline is serial within the process")
    if args.split_vision and (args.device != "cuda" or args.batch_size == 1):
        parser.error("split vision requires CUDA batch two or four")

    rows = read_rows(sys.stdin)
    predictions, timing, memory = infer(rows, args.device, args.batch_size, args.split_vision)
    method = "split_vision" if args.split_vision else "eager"
    for row in predictions:
        row.update(device=args.device, batch_size=args.batch_size, method=method, timing=timing, memory=memory)
        print(json.dumps(row, sort_keys=True, ensure_ascii=False, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
