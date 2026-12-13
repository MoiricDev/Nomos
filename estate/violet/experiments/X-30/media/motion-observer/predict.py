#!/usr/bin/env python3
"""Measure legal next-token logits for answer-free video and text requests."""

from hashlib import sha256
from importlib.metadata import version
import json
import math
import os
from pathlib import Path
import re
import resource
import sys
from time import monotonic_ns
from types import SimpleNamespace


SCHEMA = "violet-nextgqa-motion-requests-v1"
MAX_REQUESTS = 104
MAX_PROMPT_BYTES = 1800
MAX_PROJECTION_BYTES = 256 * 1024
MAX_INPUT_TOKENS = 3072
FRAMES = 8
SLOT_SECONDS = list(range(FRAMES))
MAX_EDGE = 512
CHECKPOINT = Path("/checkpoint")
INPUTS = Path("/inputs")
ANSWER_PREFIX = "Assistant:"
VERSIONS = {"torch": "2.8.0+cu126", "cuda": "12.6", "transformers": "4.51.3",
            "num2words": "0.5.14", "docopt": "0.6.2"}


def digest(data):
    return sha256(data).hexdigest()


def wire(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"),
                       ensure_ascii=False, allow_nan=False) + "\n").encode()


def parse_json(raw):
    def unique(pairs):
        result = {}
        for name, value in pairs:
            if name in result:
                raise ValueError(f"duplicate JSON field {name!r}")
            result[name] = value
        return result

    return json.loads(raw, object_pairs_hook=unique)


def exact_fields(value, names):
    return isinstance(value, dict) and value.keys() == set(names.split())


def hex_digest(value):
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def identifier(value, kind):
    return isinstance(value, str) and re.fullmatch(kind + r"[0-9]{4}", value) is not None


def read_projection(raw):
    if len(raw) > MAX_PROJECTION_BYTES:
        raise ValueError("request manifest exceeds its byte limit")
    projection = parse_json(raw)
    if not exact_fields(projection, "schema clips requests") or projection["schema"] != SCHEMA:
        raise ValueError("unexpected request manifest scope")
    clips, requests = projection["clips"], projection["requests"]
    if (not isinstance(clips, list) or not isinstance(requests, list)
            or not 1 <= len(requests) <= MAX_REQUESTS or len(clips) > len(requests)):
        raise ValueError("invalid clip or request count")
    clip_by_id = {}
    for clip in clips:
        if (not exact_fields(clip, "id width height frames sha256")
                or not identifier(clip["id"], "c") or clip["id"] in clip_by_id
                or not hex_digest(clip["sha256"])
                or type(clip["frames"]) is not int or clip["frames"] != FRAMES
                or any(type(clip[axis]) is not int or not 1 <= clip[axis] <= MAX_EDGE
                       for axis in ("width", "height"))):
            raise ValueError("malformed or duplicate clip in request manifest")
        clip_by_id[clip["id"]] = clip
    seen, referenced = set(), set()
    for row in requests:
        if (not exact_fields(row, "id clip permutation prompt legal")
                or not identifier(row["id"], "r") or row["id"] in seen
                or row["legal"] not in ("AB", "ABCDEF") or not isinstance(row["prompt"], str)
                or not 1 <= len(row["prompt"].encode()) <= MAX_PROMPT_BYTES):
            raise ValueError("malformed or duplicate request in manifest")
        seen.add(row["id"])
        clip, permutation = row["clip"], row["permutation"]
        if clip is None:
            if permutation is not None:
                raise ValueError("text-only request carries a permutation")
            continue
        if (not identifier(clip, "c") or clip not in clip_by_id or not isinstance(permutation, list)
                or len(permutation) != FRAMES or any(type(slot) is not int for slot in permutation)
                or sorted(permutation) != SLOT_SECONDS):
            raise ValueError("video request has an invalid clip or frame permutation")
        referenced.add(clip)
    if referenced != clip_by_id.keys():
        raise ValueError("request manifest contains unreferenced clips")
    return clip_by_id, requests


def extent(clip):
    return clip["height"] * clip["width"] * 3


def validate_clip(raw, clip):
    if len(raw) != FRAMES * extent(clip) or digest(raw) != clip["sha256"]:
        raise ValueError(f"RGB extent or digest changed for {clip['id']}")


def ordered_video(np, row, clip):
    size = extent(clip)
    with (INPUTS / f"{clip['id']}.rgb").open("rb") as stream:
        raw = stream.read(FRAMES * size + 1)
    validate_clip(raw, clip)
    source = memoryview(raw)
    frames = [source[slot * size:(slot + 1) * size] for slot in row["permutation"]]
    ordered = b"".join(frames)
    video = np.frombuffer(ordered, dtype=np.uint8).reshape(FRAMES, clip["height"], clip["width"], 3)
    frame_digests = [digest(frame) for frame in frames]
    if [digest(frame) for frame in video] != frame_digests:
        raise ValueError("ordered RGB array differs from the projected frame bytes")
    return video, digest(ordered), frame_digests


def model_prompt(processor, row, video):
    content = [{"type": "text", "text": row["prompt"]}]
    if video is not None:
        content.insert(0, {"type": "video"})
    messages = [{"role": "user", "content": content}]
    if video is not None:
        # Transformers 4.51.3's generic template loader only loads file/URL inputs.
        # Use SmolVLM's own video formatting step and feed its processor the same
        # in-memory array. Metadata derives solely from the presentation slots.
        metadata = SimpleNamespace(duration=float(FRAMES), fps=1.0, frames_indices=tuple(SLOT_SECONDS))
        [messages] = processor._process_messages_for_chat_template(
            [messages], batch_images=[], batch_videos=[[video]], batch_video_metadata=[[metadata]])
        blocks = messages[0]["content"]
        visual_slots = [blocks[index - 1].get("text") for index, block in enumerate(blocks)
                        if block["type"] == "image"]
        if visual_slots != [f"\nFrame from 00:{slot:02d}:" for slot in SLOT_SECONDS]:
            raise ValueError("native video prompt changed its neutral slot timestamps")
    prompt = processor.apply_chat_template(messages, add_generation_prompt=True, tokenize=False)
    if (not prompt.endswith(ANSWER_PREFIX)
            or prompt.count(processor.image_token) != (FRAMES if video is not None else 0)):
        raise ValueError("unexpected SmolVLM chat prompt or visual-token count")
    return prompt


def tensor_sha256(torch, *tensors):
    value = sha256()
    for tensor in tensors:
        value.update(wire({"shape": list(tensor.shape), "dtype": str(tensor.dtype)}))
        value.update(tensor.contiguous().view(-1).view(dtype=torch.uint8).numpy())
    return value.hexdigest()


def contextual_tokens(tokenizer, prompt, input_ids, legal, add_special_tokens):
    prefix = tokenizer.encode(prompt, add_special_tokens=add_special_tokens)
    actual_text = tokenizer.decode(input_ids, clean_up_tokenization_spaces=False)
    if not actual_text.endswith(ANSWER_PREFIX) or input_ids[-1] != prefix[-1]:
        raise ValueError("model input does not retain the verified assistant prefix")
    token_ids = {}
    for letter in legal:
        completion = " " + letter
        joined = tokenizer.encode(prompt + completion, add_special_tokens=add_special_tokens)
        if joined[:-1] != prefix:
            raise ValueError(f"choice {letter} does not extend the assistant prefix by one token")
        token = joined[-1]
        if (tokenizer.decode([token], clean_up_tokenization_spaces=False) != completion
                or tokenizer.decode(input_ids + [token], clean_up_tokenization_spaces=False)
                != actual_text + completion):
            raise ValueError(f"choice {letter} is not an exact token continuation")
        token_ids[letter] = token
    if len(set(token_ids.values())) != len(legal):
        raise ValueError("legal choices share a token ID")
    return token_ids


def verify_pixel_order(torch, processor, video, frame_digests, inputs, checked_frames, dtype):
    pixels, masks = inputs["pixel_values"], inputs["pixel_attention_mask"]
    if (pixels.ndim != 5 or tuple(pixels.shape[:3]) != (1, FRAMES, 3)
            or tuple(masks.shape) != (1, FRAMES, *pixels.shape[-2:])
            or max(pixels.shape[-2:]) > MAX_EDGE):
        raise ValueError("native video processor changed the frame count or its bounded tensor layout")
    pixels = pixels.to(dtype=dtype)
    if not torch.all(pixels.ne(0).flatten(2).any(dim=-1)):
        raise ValueError("native model would discard an all-zero video frame as padding")
    inputs["pixel_values"] = pixels
    for slot, (raw_digest, frame) in enumerate(zip(frame_digests, video, strict=True)):
        key = (frame.shape, raw_digest)
        if key not in checked_frames:
            # Verify each slot against independent single-frame preprocessing,
            # using exactly the native video configuration and output precision.
            reference = processor.image_processor(
                [[frame]], do_image_splitting=False, size=processor.video_size,
                input_data_format="channels_last", return_tensors="pt")
            checked_frames[key] = tensor_sha256(
                torch, reference["pixel_values"][0, 0].to(dtype=dtype), reference["pixel_attention_mask"][0, 0])
        if checked_frames[key] != tensor_sha256(torch, pixels[0, slot], masks[0, slot]):
            raise ValueError(f"native video processor changed frame order at slot {slot}")
    return tensor_sha256(torch, pixels, masks)


def prepare(torch, np, processor, model, row, clip, checked_frames, dtype):
    video, ordered_digest, frame_digests = None, None, []
    if clip is not None:
        video, ordered_digest, frame_digests = ordered_video(np, row, clip)
    prompt = model_prompt(processor, row, video)
    bos = processor.tokenizer.bos_token
    add_special_tokens = bos is None or not prompt.startswith(bos)
    inputs = processor(text=prompt, videos=video, add_special_tokens=add_special_tokens,
                       input_data_format="channels_last", return_tensors="pt")
    visual_digest = None
    if video is not None:
        visual_digest = verify_pixel_order(torch, processor, video, frame_digests, inputs, checked_frames, dtype)
    elif "pixel_values" in inputs or "pixel_attention_mask" in inputs:
        raise ValueError("text-only request produced model pixel inputs")
    tokens = inputs["input_ids"]
    expected_count = FRAMES * processor.image_seq_len if video is not None else 0
    if (tokens.ndim != 2 or tokens.shape[0] != 1 or not 1 <= tokens.shape[1] <= MAX_INPUT_TOKENS
            or (tokens == model.config.image_token_id).sum().item() != expected_count):
        raise ValueError("model token inputs violate their length or video-slot bound")
    answer_tokens = contextual_tokens(processor.tokenizer, prompt, tokens[0].tolist(), row["legal"],
                                      add_special_tokens)
    if any(not 0 <= token < model.config.vocab_size for token in answer_tokens.values()):
        raise ValueError("legal token falls outside the model logit vocabulary")
    observation = {
        "id": row["id"],
        "delivery": "smolvlm2_native_video" if video is not None else "text_only",
        "clip_sha256": clip["sha256"] if clip is not None else None,
        "prompt_sha256": digest(row["prompt"].encode()),
        "model_prompt_sha256": digest(prompt.encode()),
        "input_ids_sha256": digest(tokens[0].numpy().astype("<i8", copy=False).tobytes()),
        "input_tokens": tokens.shape[1],
        "ordered_rgb_sha256": ordered_digest,
        "frame_rgb_sha256": frame_digests,
        "slot_seconds": SLOT_SECONDS if video is not None else [],
        "pixel_input_sha256": visual_digest,
        "answer_token_ids": answer_tokens,
    }
    return inputs, observation


def emit(value):
    sys.stdout.buffer.write(wire(value))
    sys.stdout.buffer.flush()


def main():
    started = monotonic_ns()
    with (INPUTS / "requests.json").open("rb") as stream:
        raw = stream.read(MAX_PROJECTION_BYTES + 1)
    if len(sys.argv) != 2 or digest(raw) != sys.argv[1]:
        raise ValueError("candidate projection differs from the verified host manifest")
    clips, requests = read_projection(raw)

    import docopt
    import numpy as np
    import torch
    import transformers
    from transformers import SmolVLMForConditionalGeneration, SmolVLMProcessor

    actual = {"torch": torch.__version__, "cuda": torch.version.cuda, "transformers": transformers.__version__,
              "num2words": version("num2words"), "docopt": docopt.__version__}
    if actual != VERSIONS:
        raise ValueError(f"runtime versions differ from their pins: {actual}")
    visible = os.environ.get("CUDA_VISIBLE_DEVICES", "")
    if not re.fullmatch(r"GPU-[0-9a-fA-F-]{36}", visible) or torch.cuda.device_count() != 1:
        raise ValueError("expected one explicitly scoped CUDA GPU")
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.backends.cuda.matmul.allow_tf32 = False
    torch.backends.cudnn.allow_tf32 = False
    device = torch.device("cuda:0")
    dtype = torch.float16
    ambient_before = torch.cuda.mem_get_info(device)
    load_started = monotonic_ns()
    processor = SmolVLMProcessor.from_pretrained(CHECKPOINT, local_files_only=True, trust_remote_code=False)
    if processor.image_seq_len != 64 or processor.do_video_splitting:
        raise ValueError("unexpected checkpoint video tokenization configuration")
    # In 4.51.3 the videos= branch reads the shared image splitting flag.
    processor.do_image_splitting = processor.do_video_splitting
    model = SmolVLMForConditionalGeneration.from_pretrained(
        CHECKPOINT, local_files_only=True, trust_remote_code=False, torch_dtype=dtype,
        attn_implementation="sdpa", use_safetensors=True).eval().to(device)
    if (model.dtype != dtype or model.config._attn_implementation != "sdpa"
            or model.config.vision_config._attn_implementation != "sdpa"
            or model.config.text_config._attn_implementation != "sdpa"):
        raise ValueError("model did not retain the requested CUDA precision and SDPA configuration")
    torch.cuda.synchronize(device)
    inference_started = monotonic_ns()
    checked_frames = {}
    with torch.inference_mode():
        for row in requests:
            prepare_started = monotonic_ns()
            inputs, observation = prepare(torch, np, processor, model, row, clips.get(row["clip"]),
                                          checked_frames, dtype)
            forward_started = monotonic_ns()
            selected = list(observation["answer_token_ids"].values())
            logits = model(**inputs.to(device), use_cache=False, logits_to_keep=1).logits
            if tuple(logits.shape) != (1, 1, model.config.vocab_size):
                raise ValueError("model returned an unexpected next-token logit shape")
            legal = logits[0, 0, selected].float().tolist()
            if not all(map(math.isfinite, legal)):
                raise ValueError(f"nonfinite legal logits for {row['id']}")
            observation["logits"] = dict(zip(row["legal"], legal, strict=True))
            observation["timing_ns"] = {"prepare": forward_started - prepare_started,
                                        "forward": monotonic_ns() - forward_started}
            emit(observation)
    ambient_after = torch.cuda.mem_get_info(device)
    emit({"kind": "runtime", "batch_size": 1, "versions": actual | {"numpy": np.__version__,
          "python": sys.version.split()[0]}, "dtype": str(dtype), "attention": "sdpa",
          "cuda_device_name": torch.cuda.get_device_name(device), "namespace_pid": os.getpid(),
          "startup_ns": inference_started - started, "model_load_ns": inference_started - load_started,
          "inference_ns": monotonic_ns() - inference_started,
          "ambient_before": dict(zip(("free_bytes", "total_bytes"), ambient_before, strict=True)),
          "ambient_after": dict(zip(("free_bytes", "total_bytes"), ambient_after, strict=True)),
          "peak_cuda_allocated_bytes": torch.cuda.max_memory_allocated(device),
          "peak_cuda_reserved_bytes": torch.cuda.max_memory_reserved(device),
          "peak_rss_kib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss})


if __name__ == "__main__":
    main()
