#!/usr/bin/env python3
"""Run one answer-free JPEG projection with frozen Grounding DINO."""

from hashlib import file_digest
from io import BytesIO
import os
from pathlib import Path
import re
import resource
import sys
from time import monotonic_ns

from detect import (
    CHECKPOINT, MAX_TEXT_TOKENS, MODEL_QUERIES, PARAMETERS, SIZE, WEIGHTS_SHA256,
    canonical_detections, diagnostic, load_model, tensor_bytes,
)
from predict import CASE_ID, CHECKPOINTS, VERSIONS, digest, exact_fields, hex_digest, need, parse_json, wire


INPUT = Path("/input")
SCHEMA = "violet-referring-expression-input-v1"
DAVIS_SCHEMA = "violet-davis-frame-queries-input-v1"
CREATOR_SCHEMA = "violet-creator-frame-queries-input-v1"
MANIFEST_LIMIT = 64 * 1024
IMAGE_LIMIT = 3 * 1024**2
MIN_DIMENSION, MAX_DIMENSION = 96, 1024
DAVIS_MAX_DIMENSION = 1152
MICROBATCH = 3
MAX_CASES = 24
DAVIS_MAX_CASES = 18 * len(CHECKPOINTS)
CREATOR_CASES = 2 * len(CHECKPOINTS)
JPEG_MODES = ("L", "RGB", "CMYK")
PROMPT_ID = re.compile(r"[a-f0-9]{16}")
PROMPT_TEXT = re.compile(r"[a-z0-9]+(?: [a-z0-9]+){0,23}")


def read_manifest(raw):
    manifest = parse_json(raw)
    need(exact_fields(manifest, "schema cases") and manifest["schema"] in (SCHEMA, DAVIS_SCHEMA, CREATOR_SCHEMA),
         "unexpected referring-expression input schema")
    schema = manifest["schema"]
    limits = {SCHEMA: (range(1, MAX_CASES + 1), MAX_DIMENSION),
              DAVIS_SCHEMA: (range(1, DAVIS_MAX_CASES + 1), DAVIS_MAX_DIMENSION),
              CREATOR_SCHEMA: ((CREATOR_CASES,), 1280)}
    counts, max_dimension = limits[schema]
    rows = manifest["cases"]
    need(isinstance(rows, list) and len(rows) in counts, f"unexpected number of images for {schema}")
    cases = set()
    for row in rows:
        need(exact_fields(row, "id image_sha256 width height prompts"), "unexpected image fields")
        case = row["id"]
        need(isinstance(case, str) and CASE_ID.fullmatch(case) and case not in cases,
             "invalid or repeated case ID")
        cases.add(case)
        need(hex_digest(row["image_sha256"]) and all(
             type(row[axis]) is int and MIN_DIMENSION <= row[axis] <= max_dimension
             for axis in ("width", "height")), f"invalid image dimensions or hash: {case}")
        prompts = row["prompts"]
        need(isinstance(prompts, list) and len(prompts) == MICROBATCH, f"expected three prompts: {case}")
        prompt_ids = set()
        for prompt in prompts:
            need(exact_fields(prompt, "id text"), f"unexpected prompt fields: {case}")
            key, phrase = prompt["id"], prompt["text"]
            need(isinstance(key, str) and PROMPT_ID.fullmatch(key) and key not in prompt_ids
                 and isinstance(phrase, str) and PROMPT_TEXT.fullmatch(phrase), f"invalid prompt: {case}")
            prompt_ids.add(key)
    return rows


def pixel_shape(width, height):
    # Mirror the pinned image processor's aspect-ratio rounding for host readback.
    short, long = sorted((width, height))
    target_short, target_long = SIZE["shortest_edge"], SIZE["longest_edge"]
    ideal_short = target_long * float(short) / float(long)
    if float(long) / float(short) * target_short > target_long:
        target_short = round(ideal_short)
        target_long = int(ideal_short * long / short)
    else:
        target_long = int(target_short * long / short)
    if short == target_short:
        return [3, height, width]
    if height <= width:
        return [3, target_short, target_long]
    return [3, target_long, target_short]


def read_image(image_module, row):
    name = row["id"] + ".jpg"
    with (INPUT / name).open("rb") as stream:
        raw = stream.read(IMAGE_LIMIT + 1)
    need(0 < len(raw) <= IMAGE_LIMIT and digest(raw) == row["image_sha256"],
         f"invalid image extent or digest: {name}")
    with image_module.open(BytesIO(raw), formats=("JPEG",)) as source:
        need(source.format == "JPEG" and source.mode in JPEG_MODES
             and source.size == (row["width"], row["height"]), f"unexpected JPEG mode or extent: {name}")
        return source.convert("RGB"), source.mode


def detect_image(torch, image_module, processor, model, row, device, dtype):
    from transformers.image_transforms import center_to_corners_format

    started = monotonic_ns()
    image, source_mode = read_image(image_module, row)
    prompts = [prompt["text"] + "." for prompt in row["prompts"]]
    image_inputs = processor.image_processor(images=image, size=SIZE, return_tensors="pt")
    pixels = image_inputs.pixel_values.to(dtype=dtype)
    pixel_mask = image_inputs.pixel_mask
    shape = pixel_shape(row["width"], row["height"])
    need(list(pixels.shape) == [1, *shape] and list(pixel_mask.shape) == [1, *shape[1:]]
         and bool(pixels.isfinite().all() and pixel_mask.all()), "unexpected image preprocessing")

    tokens = processor.tokenizer(prompts, padding=True, return_tensors="pt")
    token_ids, attention = tokens.input_ids, tokens.attention_mask
    token_counts = attention.sum(dim=1)
    need(token_ids.ndim == 2 and token_ids.shape[0] == MICROBATCH
         and token_ids.shape == attention.shape and 4 <= token_ids.shape[1] <= MAX_TEXT_TOKENS
         and bool((token_counts >= 4).all())
         and bool((attention == (torch.arange(token_ids.shape[1])[None, :] < token_counts[:, None])).all())
         and bool(((token_ids == processor.tokenizer.pad_token_id) == (attention == 0)).all()),
         "unexpected prompt tokenization or attention padding")
    model_inputs = {
        **tokens.to(device),
        "pixel_values": pixels.repeat(MICROBATCH, 1, 1, 1).to(device),
        "pixel_mask": pixel_mask.repeat(MICROBATCH, 1, 1).to(device),
    }
    output = model(**model_inputs)
    logits = output.logits.float().cpu()
    centers = output.pred_boxes.float().cpu()
    need(tuple(logits.shape) == (MICROBATCH, MODEL_QUERIES, MAX_TEXT_TOKENS)
         and tuple(centers.shape) == (MICROBATCH, MODEL_QUERIES, 4)
         and not bool(logits.isnan().any() or logits.isposinf().any()) and bool(centers.isfinite().all()),
         "invalid native Grounding DINO output")
    inactive = torch.arange(MAX_TEXT_TOKENS)[None, :] >= token_counts[:, None]
    need(bool(logits.masked_select(inactive[:, None, :]).isneginf().all()), "model scored padded text tokens")
    # The native detector uses these operations before filtering scores and decoding phrases.
    scores = logits.sigmoid().amax(dim=-1)
    boxes = center_to_corners_format(centers)
    # Preserve native score order when distinct scores quantize to the same ppm.
    order = scores.argsort(dim=-1, descending=True, stable=True)
    scores = scores.gather(1, order)
    boxes = boxes.gather(1, order[:, :, None].expand_as(boxes))
    detections = [canonical_detections(sample_scores, sample_boxes)
                  for sample_scores, sample_boxes in zip(scores.tolist(), boxes.tolist(), strict=True)]
    prompt_ids = [prompt["id"] for prompt in row["prompts"]]
    reply = {
        "id": row["id"], "image_sha256": row["image_sha256"],
        "predictions": [{"id": key, "detections": sample}
                        for key, sample in zip(prompt_ids, detections, strict=True)],
    }
    raw_reply = wire(reply)
    readback = {
        "kind": "image", "id": row["id"], "image_sha256": row["image_sha256"],
        "source_size": list(image.size), "source_mode": source_mode, "decoded_rgb_sha256": digest(image.tobytes()),
        "model_image_shape": shape, "model_pixel_sha256": digest(tensor_bytes(torch, pixels[0])),
        "prompt_ids": prompt_ids, "prompt_sha256": [digest(prompt.encode("ascii")) for prompt in prompts],
        "token_width": token_ids.shape[1], "active_tokens": token_counts.tolist(),
        "model_token_ids_sha256": [digest(tensor_bytes(torch, tokens)) for tokens in token_ids],
        "model_attention_mask_sha256": [digest(tensor_bytes(torch, mask)) for mask in attention],
        "prediction_sha256": digest(raw_reply), "elapsed_ns": monotonic_ns() - started,
    }
    return raw_reply, readback


def main():
    started = monotonic_ns()
    with (INPUT / "manifest.json").open("rb") as stream:
        raw = stream.read(MANIFEST_LIMIT + 1)
    need(len(sys.argv) == 2 and len(raw) <= MANIFEST_LIMIT and digest(raw) == sys.argv[1],
         "candidate manifest differs from the host-verified digest")
    rows = read_manifest(raw)

    import huggingface_hub
    import numpy as np
    from PIL import Image, __version__ as pillow_version
    import safetensors
    import tokenizers
    import torch
    import torchvision
    import transformers

    versions = {"torch": torch.__version__, "cuda": torch.version.cuda, "transformers": transformers.__version__,
                "tokenizers": tokenizers.__version__, "torchvision": torchvision.__version__, "pillow": pillow_version,
                "numpy": np.__version__, "safetensors": safetensors.__version__,
                "huggingface_hub": huggingface_hub.__version__}
    need(versions == VERSIONS, f"unexpected Grounding DINO runtime versions: {versions}")
    gpu = os.environ.get("CUDA_VISIBLE_DEVICES", "")
    need(re.fullmatch(r"GPU-[0-9a-fA-F-]{36}", gpu) and torch.cuda.device_count() == 1,
         "expected one explicitly scoped CUDA device")
    need(torch.cuda.is_bf16_supported(including_emulation=False), "native BF16 CUDA compute is required")
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.manual_seed(0)
    torch.use_deterministic_algorithms(True)
    torch.backends.cuda.matmul.allow_tf32 = False
    torch.backends.cudnn.allow_tf32 = False
    torch.backends.cudnn.benchmark = False
    device, dtype = torch.device("cuda:0"), torch.bfloat16
    ambient_before = torch.cuda.mem_get_info(device)
    with (CHECKPOINT / "model.safetensors").open("rb") as stream:
        weights_sha = file_digest(stream, "sha256").hexdigest()
    need(weights_sha == WEIGHTS_SHA256, "sandbox checkpoint bytes differ from the pinned weights")

    load_started = monotonic_ns()
    processor, model = load_model(torch, CHECKPOINT, device, dtype)
    torch.cuda.synchronize(device)
    inference_started = monotonic_ns()
    with torch.inference_mode(), torch.autocast("cuda", dtype=dtype):
        for row in rows:
            reply, readback = detect_image(torch, Image, processor, model, row, device, dtype)
            sys.stdout.buffer.write(reply)
            sys.stdout.buffer.flush()
            diagnostic(readback)
    torch.cuda.synchronize(device)
    diagnostic({
        "kind": "runtime", "versions": versions, "python": sys.version.split()[0], "gpu_uuid": gpu,
        "cuda_device_name": torch.cuda.get_device_name(device), "dtype": str(dtype), "autocast": str(dtype),
        "attention": model.config._attn_implementation, "custom_kernels": not model.config.disable_custom_kernels,
        "resize": SIZE, "microbatch": MICROBATCH, "parameters": PARAMETERS, "eval": not model.training,
        "deterministic": torch.are_deterministic_algorithms_enabled(),
        "checkpoint_bytes_sha256": weights_sha, "manifest_sha256": sys.argv[1],
        "namespace_pid": os.getpid(), "cases": len(rows), "startup_ns": inference_started - started,
        "model_load_ns": inference_started - load_started, "inference_ns": monotonic_ns() - inference_started,
        "cuda_before_bytes": list(ambient_before), "cuda_after_bytes": list(torch.cuda.mem_get_info(device)),
        "peak_cuda_allocated_bytes": torch.cuda.max_memory_allocated(device),
        "peak_cuda_reserved_bytes": torch.cuda.max_memory_reserved(device),
        "peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
    })


if __name__ == "__main__":
    main()
