#!/usr/bin/env python3
"""Score provided image regions against three opaque prompts with frozen CLIP."""

from hashlib import file_digest
import os
import re
import resource
import sys
from time import monotonic_ns

from detect import tensor_bytes
from predict import CHECKPOINT, SCALE, VERSIONS, digest, exact_fields, need, parse_json, valid_box, wire
from referring import INPUT, MANIFEST_LIMIT, MICROBATCH as PROMPTS, SCHEMA as REFERRING_SCHEMA, read_image
from referring import read_manifest as read_referring_manifest


SCHEMA = "violet-referring-rank-input-v1"
DIAGNOSTIC = b"clip-rank-receipt "
MODEL = "laion/CLIP-ViT-B-32-laion2B-s34B-b79K"
WEIGHTS_SHA256 = "74813fbcdc750f235c9784c367ca1394d2a5c25eb0aac92761752ac239db7cff"
MAX_BOXES = 5
IMAGE_SIZE = 224
VISION_MICROBATCH = 2 * MAX_BOXES
BLUR_RADIUS = 16
IMAGE_MEAN = [0.48145466, 0.4578275, 0.40821073]
IMAGE_STD = [0.26862954, 0.26130258, 0.27577711]
FILL = tuple(round(value * 255) for value in IMAGE_MEAN)
PROMPT_PREFIX = "a photo of "
MIN_TEXT_TOKENS, MAX_TEXT_TOKENS = 6, 77
PROJECTION_DIM = 512
PARAMETERS = 151_277_313


def read_manifest(raw):
    manifest = parse_json(raw)
    need(exact_fields(manifest, "schema cases") and manifest["schema"] == SCHEMA
         and isinstance(manifest["cases"], list), "unexpected referring rank input schema")
    rows = manifest["cases"]
    stills = []
    for row in rows:
        need(exact_fields(row, "id image_sha256 width height prompts boxes_ppm"), "unexpected image fields")
        boxes = row["boxes_ppm"]
        need(isinstance(boxes, list) and len(boxes) <= MAX_BOXES and all(map(valid_box, boxes))
             and len({tuple(box) for box in boxes}) == len(boxes), f"invalid or repeated proposal: {row['id']}")
        stills.append({key: value for key, value in row.items() if key != "boxes_ppm"})
    read_referring_manifest(wire({"schema": REFERRING_SCHEMA, "cases": stills}))
    return rows


def pixel_boxes(row):
    width, height = row["width"], row["height"]
    return [[x0 * width // SCALE, y0 * height // SCALE,
             (x1 * width + SCALE - 1) // SCALE, (y1 * height + SCALE - 1) // SCALE]
            for x0, y0, x1, y1 in row["boxes_ppm"]]


def rendered_prompts(row):
    return [PROMPT_PREFIX + prompt["text"] for prompt in row["prompts"]]


def letterbox(image_module, image):
    width, height = image.size
    longest = max(width, height)
    size = (max(1, round(width * IMAGE_SIZE / longest)), max(1, round(height * IMAGE_SIZE / longest)))
    canvas = image_module.new("RGB", (IMAGE_SIZE, IMAGE_SIZE), FILL)
    canvas.paste(image.resize(size, image_module.Resampling.BICUBIC),
                 ((IMAGE_SIZE - size[0]) // 2, (IMAGE_SIZE - size[1]) // 2))
    return canvas


def render_views(image_module, gaussian_blur, image, boxes):
    if not boxes:
        return []
    blurred = image.filter(gaussian_blur(BLUR_RADIUS * max(image.size) / IMAGE_SIZE))
    crops, contexts = [], []
    for box in boxes:
        crop = image.crop(box)
        context = blurred.copy()
        context.paste(crop, tuple(box[:2]))
        crops.append(letterbox(image_module, crop))
        contexts.append(letterbox(image_module, context))
    return crops + contexts


def load_model(checkpoint, device, dtype):
    from transformers import CLIPImageProcessor, CLIPModel, CLIPTokenizerFast

    options = {"local_files_only": True}
    processor = CLIPImageProcessor.from_pretrained(checkpoint, **options)
    tokenizer = CLIPTokenizerFast.from_pretrained(checkpoint, **options)
    model, loading = CLIPModel.from_pretrained(
        checkpoint, **options, use_safetensors=True, use_kernels=False, attn_implementation="eager",
        dtype=dtype, output_loading_info=True)
    need(not any(loading.values()), f"checkpoint did not load cleanly: {loading}")
    model = model.eval().to(device)
    config = model.config
    need(processor.image_mean == IMAGE_MEAN and processor.image_std == IMAGE_STD
         and processor.do_rescale and processor.rescale_factor == 1 / 255 and processor.do_normalize
         and tokenizer.is_fast and tokenizer.model_max_length == MAX_TEXT_TOKENS and tokenizer.padding_side == "right"
         and tokenizer.bos_token_id == 49406 and tokenizer.eos_token_id == tokenizer.pad_token_id == 49407
         and config.projection_dim == PROJECTION_DIM and config.text_config.max_position_embeddings == MAX_TEXT_TOKENS
         and config.vision_config.image_size == IMAGE_SIZE
         and all(item._attn_implementation == "eager" for item in (config, config.text_config, config.vision_config))
         and sum(parameter.numel() for parameter in model.parameters()) == PARAMETERS
         and all(parameter.dtype == dtype and parameter.device == device for parameter in model.parameters())
         and not model.training and not model.use_kernels, "unexpected CLIP preprocessing or model configuration")
    return processor, tokenizer, model


def tokenize(torch, tokenizer, prompts):
    tokens = tokenizer(prompts, padding=True, truncation=False, return_tensors="pt")
    ids, mask = tokens.input_ids, tokens.attention_mask
    counts = mask.sum(dim=1)
    need(ids.ndim == 2 and ids.shape[0] == PROMPTS and ids.shape == mask.shape
         and MIN_TEXT_TOKENS <= ids.shape[1] <= MAX_TEXT_TOKENS and bool((counts >= MIN_TEXT_TOKENS).all())
         and bool((mask == (torch.arange(ids.shape[1])[None, :] < counts[:, None])).all())
         and bool((ids[:, 0] == tokenizer.bos_token_id).all())
         and bool(((ids == tokenizer.eos_token_id)
                   == (torch.arange(ids.shape[1])[None, :] >= counts[:, None] - 1)).all()),
         "unexpected prompt tokenization or attention padding")
    return tokens, counts.tolist()


def unit_vectors(torch, features, count, dtype):
    need(tuple(features.shape) == (count, PROJECTION_DIM) and features.dtype == dtype,
         "unexpected projected feature shape or dtype")
    features = features.float()
    norms = torch.linalg.vector_norm(features, dim=-1, keepdim=True)
    need(bool(norms.isfinite().all() and (norms > 0).all()), "invalid projected CLIP vectors")
    return features / norms


def cosine_scores(torch, model, tokens, pixels, device, dtype):
    if pixels is None:
        return [[] for _ in range(PROMPTS)]
    text = unit_vectors(torch, model.get_text_features(**tokens.to(device)), PROMPTS, dtype)
    vision = unit_vectors(torch, model.get_image_features(pixel_values=pixels.to(device)), len(pixels), dtype)
    cosine = text @ vision.T
    need(cosine.dtype == torch.float32 and bool(cosine.isfinite().all()), "invalid FP32 cosine scores")
    return [[round(value * SCALE) for value in row] for row in cosine.clamp(-1, 1).tolist()]


def rank_image(torch, image_module, gaussian_blur, processor, tokenizer, model, row, device, dtype):
    started = monotonic_ns()
    image, source_mode = read_image(image_module, row)
    boxes = pixel_boxes(row)
    views = render_views(image_module, gaussian_blur, image, boxes)
    pixels, pixel_hashes = None, []
    if views:
        # The canvas already has the model extent. Use native rescaling and normalization only.
        pixels = processor(images=views, do_resize=False, do_center_crop=False,
                           return_tensors="pt").pixel_values.to(dtype=dtype)
        need(tuple(pixels.shape) == (len(views), 3, IMAGE_SIZE, IMAGE_SIZE) and bool(pixels.isfinite().all()),
             "unexpected image preprocessing")
        pixel_hashes = [digest(tensor_bytes(torch, pixel)) for pixel in pixels]
    prompts = rendered_prompts(row)
    tokens, counts = tokenize(torch, tokenizer, prompts)
    token_width = tokens.input_ids.shape[1]
    token_hashes = [digest(tensor_bytes(torch, ids)) for ids in tokens.input_ids]
    attention_hashes = [digest(tensor_bytes(torch, mask)) for mask in tokens.attention_mask]
    scores = cosine_scores(torch, model, tokens, pixels, device, dtype)
    prompt_ids = [prompt["id"] for prompt in row["prompts"]]
    reply = wire({
        "id": row["id"], "image_sha256": row["image_sha256"],
        "prompts": [{"id": key, "crop_micros": values[:len(boxes)], "blur_micros": values[len(boxes):]}
                    for key, values in zip(prompt_ids, scores, strict=True)],
    })
    readback = {
        "kind": "image", "id": row["id"], "image_sha256": row["image_sha256"],
        "source_size": list(image.size), "source_mode": source_mode, "decoded_rgb_sha256": digest(image.tobytes()),
        "model_boxes_xyxy": boxes, "model_image_shape": [len(views), 3, IMAGE_SIZE, IMAGE_SIZE],
        "model_pixel_sha256": pixel_hashes, "cosine_shape": [PROMPTS, len(views)],
        "prompt_ids": prompt_ids, "prompt_sha256": [digest(prompt.encode("ascii")) for prompt in prompts],
        "token_width": token_width, "active_tokens": counts, "model_token_ids_sha256": token_hashes,
        "model_attention_mask_sha256": attention_hashes, "prediction_sha256": digest(reply),
        "elapsed_ns": monotonic_ns() - started,
    }
    return reply, readback


def diagnostic(value):
    sys.stderr.buffer.write(DIAGNOSTIC + wire(value))
    sys.stderr.buffer.flush()


def main():
    started = monotonic_ns()
    with (INPUT / "manifest.json").open("rb") as stream:
        raw = stream.read(MANIFEST_LIMIT + 1)
    need(len(sys.argv) == 2 and len(raw) <= MANIFEST_LIMIT and digest(raw) == sys.argv[1],
         "candidate manifest differs from the host-verified digest")
    rows = read_manifest(raw)

    import huggingface_hub
    import numpy as np
    from PIL import Image, ImageFilter, __version__ as pillow_version
    import safetensors
    import tokenizers
    import torch
    import torchvision
    import transformers

    versions = {"torch": torch.__version__, "cuda": torch.version.cuda, "transformers": transformers.__version__,
                "tokenizers": tokenizers.__version__, "torchvision": torchvision.__version__, "pillow": pillow_version,
                "numpy": np.__version__, "safetensors": safetensors.__version__,
                "huggingface_hub": huggingface_hub.__version__}
    need(versions == VERSIONS, f"unexpected CLIP runtime versions: {versions}")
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
    processor, tokenizer, model = load_model(CHECKPOINT, device, dtype)
    torch.cuda.synchronize(device)
    inference_started = monotonic_ns()
    with torch.inference_mode():
        for row in rows:
            reply, readback = rank_image(torch, Image, ImageFilter.GaussianBlur, processor, tokenizer,
                                        model, row, device, dtype)
            sys.stdout.buffer.write(reply)
            sys.stdout.buffer.flush()
            diagnostic(readback)
    torch.cuda.synchronize(device)
    diagnostic({
        "kind": "runtime", "versions": versions, "python": sys.version.split()[0], "gpu_uuid": gpu,
        "cuda_device_name": torch.cuda.get_device_name(device), "dtype": str(dtype), "score_dtype": "torch.float32",
        "attention": model.config._attn_implementation, "custom_kernels": model.use_kernels,
        "image_size": IMAGE_SIZE, "fill_rgb": list(FILL), "blur_radius": BLUR_RADIUS,
        "text_microbatch": PROMPTS, "vision_microbatch": VISION_MICROBATCH, "projection_dim": PROJECTION_DIM,
        "parameters": PARAMETERS, "eval": not model.training, "deterministic": torch.are_deterministic_algorithms_enabled(),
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
