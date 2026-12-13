#!/usr/bin/env python3
"""Run one answer-free lane with native SAM 2.1 video memory."""

from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import re
import resource
import sys
from time import monotonic_ns


WIDTH, HEIGHT, FRAMES = 256, 144, 31
STRIDE = WIDTH * HEIGHT * 3
CHECKPOINTS = (0, 10, 20, 30)
SCALE = 1_000_000
MANIFEST_LIMIT = 16 * 1024
CASE_ID = re.compile(r"case-[0-9]{3}")
HEX = re.compile(r"[0-9a-f]{64}")
INPUT = Path("/input")
CHECKPOINT = Path("/checkpoint")
IMAGE_SIZE = 1024
PARAMETERS = 38_962_498
GPU_HARD_MIB = 3584
WEIGHTS_SHA256 = "48c14467e5cf9e51870511feb72c89688e82dd74523142c0538b663e193ac2a7"
DIAGNOSTIC = b"sam2-receipt "
VERSIONS = {
    "torch": "2.8.0+cu126", "cuda": "12.6", "transformers": "4.57.6",
    "tokenizers": "0.22.2", "torchvision": "0.23.0+cpu", "pillow": "12.2.0",
    "numpy": "2.5.5", "safetensors": "0.8.0", "huggingface_hub": "0.36.2",
}


def need(condition, message):
    if not condition:
        raise ValueError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def wire(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n").encode()


def parse_json(raw):
    def unique(items):
        result = {}
        for key, value in items:
            need(key not in result, f"duplicate JSON field: {key}")
            result[key] = value
        return result

    return json.loads(raw, object_pairs_hook=unique)


def exact_fields(value, names):
    return isinstance(value, dict) and set(value) == set(names.split())


def hex_digest(value):
    return isinstance(value, str) and HEX.fullmatch(value) is not None


def valid_box(value):
    return (isinstance(value, list) and len(value) == 4 and all(type(x) is int for x in value)
            and 0 <= value[0] < value[2] <= SCALE and 0 <= value[1] < value[3] <= SCALE)


def read_manifest(raw):
    manifest = parse_json(raw)
    need(exact_fields(manifest, "schema cases") and manifest["schema"] == "violet-object-motion-input-v1",
         "unexpected object-motion manifest")
    cases = manifest["cases"]
    need(isinstance(cases, list) and 1 <= len(cases) <= 18, "expected 1 to 18 independent clips")
    seen = set()
    for row in cases:
        need(exact_fields(row, "id width height frames rgb_sha256 seed_ppm"), "unexpected clip fields")
        name = row["id"]
        need(isinstance(name, str) and CASE_ID.fullmatch(name) and name not in seen, "invalid or repeated case ID")
        seen.add(name)
        dims = [row["width"], row["height"], row["frames"]]
        need(all(type(i) is int for i in dims) and dims == [WIDTH, HEIGHT, FRAMES], "unexpected RGB dimensions")
        need(hex_digest(row["rgb_sha256"]) and valid_box(row["seed_ppm"]), "invalid RGB hash or seed box")
    return cases


def read_rgb(path, expected):
    with path.open("rb") as stream:
        raw = stream.read(FRAMES * STRIDE + 1)
    need(len(raw) == FRAMES * STRIDE and digest(raw) == expected, f"invalid RGB extent or digest: {path.name}")
    return raw


def source_frames(raw):
    return [memoryview(raw)[i:i + STRIDE] for i in range(0, len(raw), STRIDE)]


def seed_pixels(seed):
    return [edge * axis / SCALE for edge, axis in zip(seed, (WIDTH, HEIGHT, WIDTH, HEIGHT), strict=True)]


def mask_box(processor, logits):
    mask = processor.post_process_masks(
        [logits.float().cpu()], [[HEIGHT, WIDTH]], binarize=False)[0]
    need(tuple(mask.shape) == (1, 1, HEIGHT, WIDTH) and bool(mask.isfinite().all()), "invalid source mask")
    positive = mask[0, 0] > 0
    ys, xs = positive.nonzero(as_tuple=True)
    count = xs.numel()
    evidence = {"foreground_pixels": count, "mask_sha256": digest(memoryview(positive.numpy()))}
    if count in (0, HEIGHT * WIDTH):
        return None, evidence
    edges = [int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1]
    box = [(edge * SCALE + axis // 2) // axis
           for edge, axis in zip(edges, (WIDTH, HEIGHT, WIDTH, HEIGHT), strict=True)]
    return box, evidence


def track(torch, np, processor, model, row, raw, device, dtype):
    started = monotonic_ns()
    session = processor.init_video_session(inference_device=device, inference_state_device="cpu",
                                           processing_device="cpu", video_storage_device="cpu", dtype=dtype)
    seed = row["seed_ppm"]
    source_seed = seed_pixels(seed)
    processor.add_inputs_to_inference_session(session, frame_idx=0, obj_ids=1,
                                              input_boxes=[[source_seed]], original_size=(HEIGHT, WIDTH))
    boxes = [seed]
    samples = []
    seen_frames = []
    ordered_rgb = sha256()
    ordered_pixels = sha256()
    for slot, source in enumerate(source_frames(raw)):
        ordered_rgb.update(source)
        seen_frames.append(digest(source))
        frame = np.frombuffer(source, dtype=np.uint8).reshape(HEIGHT, WIDTH, 3).copy()
        inputs = processor(images=frame, device="cpu", return_tensors="pt")
        need(inputs.original_sizes.tolist() == [[HEIGHT, WIDTH]]
             and tuple(inputs.pixel_values.shape) == (1, 3, IMAGE_SIZE, IMAGE_SIZE), "unexpected frame preprocessing")
        pixel_values = inputs.pixel_values[0].to(dtype=dtype).contiguous()
        ordered_pixels.update(memoryview(pixel_values.view(torch.uint8).numpy()))
        result = model(inference_session=session, frame_idx=slot, frame=pixel_values)
        need(result.frame_idx == slot and tuple(result.pred_masks.shape) == (1, 1, 256, 256),
             "native tracking returned an unexpected frame or mask")
        if slot in CHECKPOINTS[1:]:
            box, evidence = mask_box(processor, result.pred_masks)
            boxes.append(box)
            samples.append({"slot": slot, **evidence})
    need(session.num_frames == FRAMES and session.obj_ids == [1] and len(boxes) == len(CHECKPOINTS),
         "native tracking session did not complete")
    return ({"id": row["id"], "rgb_sha256": row["rgb_sha256"], "arms": {"learned": boxes}},
            {"kind": "clip", "id": row["id"], "ordered_rgb_sha256": ordered_rgb.hexdigest(),
             "frame_rgb_sha256": seen_frames, "model_pixel_input_sha256": ordered_pixels.hexdigest(),
             "seed_source_xyxy": source_seed, "masks": samples, "frame_count": session.num_frames,
             "elapsed_ns": monotonic_ns() - started})


def diagnostic(value):
    sys.stderr.buffer.write(DIAGNOSTIC + wire(value))
    sys.stderr.buffer.flush()


def main():
    started = monotonic_ns()
    with (INPUT / "clips.json").open("rb") as stream:
        raw = stream.read(MANIFEST_LIMIT + 1)
    need(len(sys.argv) == 2 and len(raw) <= MANIFEST_LIMIT and digest(raw) == sys.argv[1],
         "candidate manifest differs from the host-verified digest")
    cases = read_manifest(raw)

    import huggingface_hub
    import numpy as np
    import PIL
    import safetensors
    import tokenizers
    import torch
    import torchvision
    import transformers
    from torch.nn.attention import SDPBackend, sdpa_kernel
    from transformers import Sam2VideoModel, Sam2VideoProcessor

    versions = {"torch": torch.__version__, "cuda": torch.version.cuda,
                "transformers": transformers.__version__, "tokenizers": tokenizers.__version__,
                "torchvision": torchvision.__version__, "pillow": PIL.__version__, "numpy": np.__version__,
                "safetensors": safetensors.__version__, "huggingface_hub": huggingface_hub.__version__}
    need(versions == VERSIONS, f"unexpected SAM 2 runtime versions: {versions}")
    gpu = os.environ.get("CUDA_VISIBLE_DEVICES", "")
    need(re.fullmatch(r"GPU-[0-9a-fA-F-]{36}", gpu) and torch.cuda.device_count() == 1,
         "expected one explicitly scoped CUDA device")
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.use_deterministic_algorithms(True)
    torch.backends.cuda.matmul.allow_tf32 = False
    torch.backends.cudnn.allow_tf32 = False
    torch.backends.cudnn.benchmark = False
    need(torch.cuda.is_bf16_supported(including_emulation=False), "native BF16 CUDA compute is required")
    device, dtype = torch.device("cuda:0"), torch.bfloat16
    ambient_before = torch.cuda.mem_get_info(device)
    with (CHECKPOINT / "model.safetensors").open("rb") as stream:
        weights_sha = file_digest(stream, "sha256").hexdigest()
    need(weights_sha == WEIGHTS_SHA256, "sandbox checkpoint bytes differ from the pinned weights")

    load_started = monotonic_ns()
    processor = Sam2VideoProcessor.from_pretrained(CHECKPOINT, local_files_only=True, trust_remote_code=False)
    model, loading = Sam2VideoModel.from_pretrained(
        CHECKPOINT, local_files_only=True, trust_remote_code=False, use_safetensors=True,
        attn_implementation="sdpa", dtype=dtype, output_loading_info=True)
    need(not any(loading.values()), f"checkpoint did not load cleanly: {loading}")
    model = model.eval().to(device)
    config = model.config
    param_count = sum(param.numel() for param in model.parameters())
    need(param_count == PARAMETERS and not model.training
         and all(p.dtype == dtype and p.device == device for p in model.parameters())
         and config.image_size == processor.target_size == IMAGE_SIZE
         and all(c._attn_implementation == "sdpa" for c in
                 (config, config.vision_config, config.vision_config.backbone_config, config.mask_decoder_config)),
         "model device, precision, attention, parameter count or resolution differs from the declared configuration")
    torch.cuda.synchronize(device)
    inference_started = monotonic_ns()
    with torch.inference_mode(), sdpa_kernel([SDPBackend.FLASH_ATTENTION, SDPBackend.EFFICIENT_ATTENTION]):
        for row in cases:
            raw = read_rgb(INPUT / (row["id"] + ".rgb"), row["rgb_sha256"])
            reply, readback = track(torch, np, processor, model, row, raw, device, dtype)
            sys.stdout.buffer.write(wire(reply))
            sys.stdout.buffer.flush()
            diagnostic(readback)
    torch.cuda.synchronize(device)
    diagnostic({"kind": "runtime", "versions": versions, "python": sys.version.split()[0], "gpu_uuid": gpu,
                "cuda_device_name": torch.cuda.get_device_name(device), "dtype": str(dtype), "attention": "sdpa",
                "sdpa_backends": ["flash", "efficient"], "image_size": IMAGE_SIZE, "parameters": param_count,
                "eval": not model.training, "deterministic": torch.are_deterministic_algorithms_enabled(),
                "video_device": "cpu", "state_device": "cpu", "checkpoint_bytes_sha256": weights_sha,
                "manifest_sha256": sys.argv[1], "namespace_pid": os.getpid(), "clips": len(cases),
                "startup_ns": inference_started - started, "model_load_ns": inference_started - load_started,
                "inference_ns": monotonic_ns() - inference_started, "cuda_before_bytes": list(ambient_before),
                "cuda_after_bytes": list(torch.cuda.mem_get_info(device)),
                "peak_cuda_allocated_bytes": torch.cuda.max_memory_allocated(device),
                "peak_cuda_reserved_bytes": torch.cuda.max_memory_reserved(device),
                "peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss})


if __name__ == "__main__":
    main()
