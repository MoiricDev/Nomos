#!/usr/bin/env python3
"""Detect one named object on the four RGB checkpoints of an isolated X-30 lane."""

from hashlib import file_digest, sha256
import os
from pathlib import Path
import re
import resource
import sys
from time import monotonic_ns

from predict import (
    CASE_ID, CHECKPOINTS, FRAMES, GPU_HARD_MIB, HEIGHT, MANIFEST_LIMIT, SCALE, STRIDE,
    VERSIONS, WIDTH, digest, exact_fields, hex_digest, need, parse_json, valid_box, wire,
)


INPUT = Path("/input")
CHECKPOINT = Path("/checkpoint")
INPUT_SCHEMA = "violet-named-object-motion-input-v1"
WEIGHTS_SHA256 = "1a2412ef99bd74bcd3c2a246fa1e48581f8889a1300c9051974741314fc042f3"
QUERY = re.compile(r"[a-z0-9]+(?: [a-z0-9]+)*")
MAX_QUERY_LENGTH = 64
SIZE = {"shortest_edge": 384, "longest_edge": 684}
PIXEL_SHAPE = (3, 384, 682)
PARAMETERS = 172_249_090
MODEL_QUERIES, MAX_TEXT_TOKENS = 900, 256
BOX_THRESHOLD = 0.40
TEXT_THRESHOLD = 0.30
MAX_DETECTIONS = 5
DIAGNOSTIC = b"grounding-dino-receipt "


def read_manifest(raw):
    manifest = parse_json(raw)
    need(exact_fields(manifest, "schema cases") and manifest["schema"] == INPUT_SCHEMA,
         "unexpected named object-motion input schema")
    rows = manifest["cases"]
    need(isinstance(rows, list) and 1 <= len(rows) <= 18, "expected 1 to 18 independent clips")
    seen = set()
    for row in rows:
        need(exact_fields(row, "id width height frames rgb_sha256 query"), "unexpected named clip fields")
        name = row["id"]
        need(isinstance(name, str) and CASE_ID.fullmatch(name) and name not in seen, "invalid or repeated case ID")
        seen.add(name)
        dims = [row["width"], row["height"], row["frames"]]
        need(all(type(value) is int for value in dims) and dims == [WIDTH, HEIGHT, FRAMES],
             "unexpected RGB dimensions")
        query = row["query"]
        need(hex_digest(row["rgb_sha256"]) and isinstance(query, str) and len(query) <= MAX_QUERY_LENGTH
             and QUERY.fullmatch(query), "invalid RGB hash or object query")
    return rows


def frame_name(case, slot):
    return f"{case}.slot-{slot:02}.rgb"


def read_frame(case, slot):
    with (INPUT / frame_name(case, slot)).open("rb") as stream:
        frame = stream.read(STRIDE + 1)
    need(len(frame) == STRIDE, f"invalid RGB extent: {case}, slot {slot}")
    return frame


def canonical_detections(scores, boxes):
    # Native postprocessing preserves model query order when it filters boxes.
    ranked = []
    for query_index, (score, corners) in enumerate(zip(scores, boxes, strict=True)):
        box = [round(min(1.0, max(0.0, edge)) * SCALE) for edge in corners]
        if valid_box(box):
            ranked.append((round(score * SCALE), query_index, box))
    ranked.sort(key=lambda detection: (-detection[0], detection[1]))

    detections = []
    seen = set()
    for score_ppm, _, box in ranked:
        identity = tuple(box)
        if identity not in seen:
            seen.add(identity)
            detections.append({"box_ppm": box, "score_ppm": score_ppm})
            if len(detections) == MAX_DETECTIONS:
                break
    return detections


def tensor_bytes(torch, tensor):
    return memoryview(tensor.contiguous().view(torch.uint8).numpy())


def detect_clip(torch, image_class, processor, model, row, device, dtype):
    started = monotonic_ns()
    source_frames = [read_frame(row["id"], slot) for slot in CHECKPOINTS]
    images = [image_class.frombytes("RGB", (WIDTH, HEIGHT), frame) for frame in source_frames]
    prompt = row["query"] + "."
    inputs = processor(images=images, text=[prompt] * len(CHECKPOINTS), size=SIZE, return_tensors="pt")
    pixels = inputs.pixel_values.to(dtype=dtype)
    token_ids = inputs.input_ids
    need(tuple(pixels.shape) == (len(CHECKPOINTS), *PIXEL_SHAPE) and bool(inputs.pixel_mask.all())
         and 1 < token_ids.shape[1] < MAX_TEXT_TOKENS and bool((token_ids == token_ids[0]).all()),
         "unexpected image shape, padding or query tokenization")
    inputs["pixel_values"] = pixels
    processed_hashes = [digest(tensor_bytes(torch, pixel)) for pixel in pixels]
    ordered_processed = digest(tensor_bytes(torch, pixels))
    token_hash = digest(tensor_bytes(torch, token_ids[0]))

    output = model(**inputs.to(device))
    output.logits = output.logits.float().cpu()
    output.pred_boxes = output.pred_boxes.float().cpu()
    need(tuple(output.logits.shape) == (len(CHECKPOINTS), MODEL_QUERIES, MAX_TEXT_TOKENS)
         and tuple(output.pred_boxes.shape) == (len(CHECKPOINTS), MODEL_QUERIES, 4)
         and not bool(output.logits.isnan().any() or output.logits.isposinf().any())
         and bool(output.pred_boxes.isfinite().all()), "invalid native Grounding DINO output")
    detections = processor.post_process_grounded_object_detection(
        output, input_ids=token_ids, threshold=BOX_THRESHOLD, text_threshold=TEXT_THRESHOLD)
    wire_detections = [canonical_detections(sample["scores"].tolist(), sample["boxes"].tolist())
                       for sample in detections]
    reply = {"id": row["id"], "rgb_sha256": row["rgb_sha256"], "detections": wire_detections}
    readback = {
        "kind": "clip", "id": row["id"], "ordered_rgb_sha256": row["rgb_sha256"], "slots": list(CHECKPOINTS),
        "frame_rgb_sha256": [digest(frame) for frame in source_frames],
        "ordered_checkpoint_rgb_sha256": sha256(b"".join(source_frames)).hexdigest(),
        "model_frame_pixel_sha256": processed_hashes, "model_pixel_input_sha256": ordered_processed,
        "model_token_ids_sha256": token_hash, "prompt": prompt, "elapsed_ns": monotonic_ns() - started,
    }
    return reply, readback


def diagnostic(value):
    sys.stderr.buffer.write(DIAGNOSTIC + wire(value))
    sys.stderr.buffer.flush()


def load_model(torch, checkpoint, device, dtype):
    from transformers import (
        BertTokenizerFast, GroundingDinoForObjectDetection, GroundingDinoImageProcessor, GroundingDinoProcessor,
    )

    options = {"local_files_only": True}
    processor = GroundingDinoProcessor(
        image_processor=GroundingDinoImageProcessor.from_pretrained(checkpoint, **options),
        tokenizer=BertTokenizerFast.from_pretrained(checkpoint, **options),
    )
    model, loading = GroundingDinoForObjectDetection.from_pretrained(
        checkpoint, **options, trust_remote_code=False, use_safetensors=True, use_kernels=False,
        disable_custom_kernels=True, attn_implementation="eager", dtype=dtype, output_loading_info=True)
    need(not any(loading.values()), f"checkpoint did not load cleanly: {loading}")
    model = model.eval().to(device)
    count = sum(parameter.numel() for parameter in model.parameters())
    config = model.config
    need(count == PARAMETERS and not model.training
         and all(parameter.dtype == dtype and parameter.device == device for parameter in model.parameters())
         and config.num_queries == MODEL_QUERIES and config.max_text_len == MAX_TEXT_TOKENS
         and config.disable_custom_kernels
         and all(item._attn_implementation == "eager" for item in (config, config.backbone_config, config.text_config)),
         "model configuration, device or precision differs from the frozen detector")
    return processor, model


def main():
    started = monotonic_ns()
    with (INPUT / "clips.json").open("rb") as stream:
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
            reply, readback = detect_clip(torch, Image, processor, model, row, device, dtype)
            sys.stdout.buffer.write(wire(reply))
            sys.stdout.buffer.flush()
            diagnostic(readback)
    torch.cuda.synchronize(device)
    diagnostic({
        "kind": "runtime", "versions": versions, "python": sys.version.split()[0], "gpu_uuid": gpu,
        "cuda_device_name": torch.cuda.get_device_name(device), "dtype": str(dtype), "autocast": str(dtype),
        "attention": model.config._attn_implementation, "custom_kernels": not model.config.disable_custom_kernels,
        "resize": SIZE, "image_shape": list(PIXEL_SHAPE), "microbatch": len(CHECKPOINTS), "parameters": PARAMETERS,
        "box_threshold_ppm": round(BOX_THRESHOLD * SCALE), "text_threshold_ppm": round(TEXT_THRESHOLD * SCALE),
        "eval": not model.training, "deterministic": torch.are_deterministic_algorithms_enabled(),
        "checkpoint_bytes_sha256": weights_sha, "manifest_sha256": sys.argv[1],
        "namespace_pid": os.getpid(), "clips": len(rows), "startup_ns": inference_started - started,
        "model_load_ns": inference_started - load_started, "inference_ns": monotonic_ns() - inference_started,
        "cuda_before_bytes": list(ambient_before), "cuda_after_bytes": list(torch.cuda.mem_get_info(device)),
        "peak_cuda_allocated_bytes": torch.cuda.max_memory_allocated(device),
        "peak_cuda_reserved_bytes": torch.cuda.max_memory_reserved(device),
        "peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
    })


if __name__ == "__main__":
    main()
