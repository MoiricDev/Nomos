#!/usr/bin/env python3
"""Run the frozen Grounding DINO detector on one isolated JPEG projection."""

from argparse import ArgumentParser
from importlib.util import module_from_spec, spec_from_file_location
import os
from pathlib import Path
from struct import pack
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic_ns


HERE = Path(__file__).resolve().parent
NAMED = HERE.parent / "named"
sys.path.insert(0, str(NAMED))
from invoke_detector import (
    EXPERIMENTS, LEARNED, OFFLINE, TIMEOUT_NS, candidate_output, checkpoint_mounts,
    remaining, runtime_mounts, single_gpu, source_identity as named_source_identity, verified_bytes,
)
from detect import DIAGNOSTIC, MAX_DETECTIONS, MAX_TEXT_TOKENS, PARAMETERS, SIZE, WEIGHTS_SHA256
from predict import GPU_HARD_MIB, SCALE, VERSIONS, digest, exact_fields, hex_digest, need, parse_json, valid_box, wire


SPEC = spec_from_file_location("referring_predict", HERE / "predict.py")
referring = module_from_spec(SPEC)
SPEC.loader.exec_module(referring)


def source_identity():
    source = named_source_identity()
    root = EXPERIMENTS.parent
    for path in (HERE / "invoke.py", HERE / "predict.py"):
        name = path.relative_to(root).as_posix()
        committed = subprocess.check_output(
            ["git", "-C", str(root), "show", f"{source['commit']}:{name}"], timeout=5)
        need(OFFLINE.safe_read(path, OFFLINE.SOURCE_LIMIT) == committed,
             f"working file differs from committed source: {name}")
        source["files_sha256"][name] = digest(committed)
    return source


def projection_mounts(directory, manifest_sha, staging):
    need(directory.is_dir() and not directory.is_symlink(), "expected an independent lane directory")
    manifest = verified_bytes(directory / "manifest.json", manifest_sha, referring.MANIFEST_LIMIT)
    rows = referring.read_manifest(manifest)
    local_manifest = staging / "manifest.json"
    OFFLINE.write_new(local_manifest, manifest)
    mounts = [(local_manifest, "/input/manifest.json")]
    for row in rows:
        name = row["id"] + ".jpg"
        raw = verified_bytes(directory / name, row["image_sha256"], referring.IMAGE_LIMIT)
        need(raw, f"empty JPEG input: {name}")
        local_image = staging / name
        OFFLINE.write_new(local_image, raw)
        mounts.append((local_image, f"/input/{name}"))
    return mounts, rows


def valid_detections(detections):
    if not isinstance(detections, list) or len(detections) > MAX_DETECTIONS:
        return False
    seen = set()
    previous = SCALE
    for entry in detections:
        if not (exact_fields(entry, "box_ppm score_ppm") and valid_box(entry["box_ppm"])
                and type(entry["score_ppm"]) is int and 0 <= entry["score_ppm"] <= previous):
            return False
        box = tuple(entry["box_ppm"])
        if box in seen:
            return False
        seen.add(box)
        previous = entry["score_ppm"]
    return True


def verify_image(line, observed, row):
    case = row["id"]
    reply = parse_json(line)
    prompt_ids = [prompt["id"] for prompt in row["prompts"]]
    need(exact_fields(reply, "id image_sha256 predictions") and reply["id"] == case
         and reply["image_sha256"] == row["image_sha256"] and isinstance(reply["predictions"], list)
         and len(reply["predictions"]) == referring.MICROBATCH, f"prediction identity differs: {case}")
    for prediction, key in zip(reply["predictions"], prompt_ids, strict=True):
        need(exact_fields(prediction, "id detections") and prediction["id"] == key
             and valid_detections(prediction["detections"]), f"prompt identity or detections differ: {case}, {key}")
    width, height = row["width"], row["height"]
    need(exact_fields(observed, "kind id image_sha256 source_size source_mode decoded_rgb_sha256 model_image_shape "
                                 "model_pixel_sha256 prompt_ids prompt_sha256 token_width active_tokens "
                                 "model_token_ids_sha256 model_attention_mask_sha256 prediction_sha256 elapsed_ns")
         and observed["kind"] == "image" and observed["id"] == case and observed["image_sha256"] == row["image_sha256"]
         and observed["source_size"] == [width, height] and observed["source_mode"] in referring.JPEG_MODES
         and hex_digest(observed["decoded_rgb_sha256"]) and hex_digest(observed["model_pixel_sha256"])
         and observed["model_image_shape"] == referring.pixel_shape(width, height)
         and observed["prompt_ids"] == prompt_ids and observed["prediction_sha256"] == digest(line + b"\n")
         and observed["prompt_sha256"] == [digest((prompt["text"] + ".").encode("ascii"))
                                           for prompt in row["prompts"]]
         and type(observed["elapsed_ns"]) is int and 0 < observed["elapsed_ns"] < TIMEOUT_NS,
         f"detector readback differs from the input or predictions: {case}")
    counts, token_width = observed["active_tokens"], observed["token_width"]
    need(type(token_width) is int and 4 <= token_width <= MAX_TEXT_TOKENS
         and isinstance(counts, list) and len(counts) == referring.MICROBATCH
         and all(type(count) is int and 4 <= count <= token_width for count in counts)
         and max(counts) == token_width, f"invalid token widths: {case}")
    token_hashes = observed["model_token_ids_sha256"]
    need(isinstance(token_hashes, list) and len(token_hashes) == referring.MICROBATCH
         and all(hex_digest(value) for value in token_hashes), f"invalid token ID digests: {case}")
    masks = [digest(pack(f"<{token_width}q", *([1] * count + [0] * (token_width - count)))) for count in counts]
    need(observed["model_attention_mask_sha256"] == masks, f"attention padding differs: {case}")


def verify_output(raw, errors, rows, manifest_sha, gpu):
    need(raw.endswith(b"\n") and len(raw.splitlines()) == len(rows), "incomplete predictions")
    diagnostics = [parse_json(line.removeprefix(DIAGNOSTIC))
                   for line in errors.splitlines() if line.startswith(DIAGNOSTIC)]
    need(len(diagnostics) == len(rows) + 1, "incomplete sandbox readback")
    for row, line, observed in zip(rows, raw.splitlines(), diagnostics[:-1], strict=True):
        verify_image(line, observed, row)
    runtime = diagnostics[-1]
    need(runtime["kind"] == "runtime" and runtime["manifest_sha256"] == manifest_sha
         and runtime["checkpoint_bytes_sha256"] == WEIGHTS_SHA256 and runtime["gpu_uuid"] == gpu
         and runtime["versions"] == VERSIONS and runtime["dtype"] == runtime["autocast"] == "torch.bfloat16"
         and runtime["attention"] == "eager" and runtime["custom_kernels"] is False
         and runtime["deterministic"] is True and runtime["eval"] is True and runtime["resize"] == SIZE
         and runtime["microbatch"] == referring.MICROBATCH
         and runtime["parameters"] == PARAMETERS and runtime["cases"] == len(rows),
         "runtime readback differs from the declared Grounding DINO detector")
    need(0 < runtime["peak_cuda_allocated_bytes"] <= runtime["peak_cuda_reserved_bytes"]
         <= GPU_HARD_MIB * 1024**2 and runtime["peak_rss_kib"] > 0
         and 0 < runtime["model_load_ns"] <= runtime["startup_ns"] < TIMEOUT_NS
         and 0 < runtime["inference_ns"] < TIMEOUT_NS, "invalid sandbox resource readback")
    return runtime, diagnostics[:-1]


def main():
    started = monotonic_ns()
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("input_dir", type=Path)
    parser.add_argument("input_manifest_sha256")
    parser.add_argument("checkpoint_release", type=Path)
    parser.add_argument("checkpoint_release_sha256")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    args.output.mkdir(mode=0o700)
    lane = {}
    receipt = {
        "schema": "violet-referring-expression-inference-v1", "candidate": "grounding-dino-tiny",
        "status": "failed", "manifest_sha256": args.input_manifest_sha256,
        "timeout_seconds": TIMEOUT_NS // 10**9, "lane": lane,
    }
    try:
        gpu = single_gpu()
        source = source_identity()
        fingerprints = source["files_sha256"]
        checkout = EXPERIMENTS.parent
        receipt.update(source=source, host_pid=os.getpid(), gpu_uuid=gpu, gpu_hard_mib=GPU_HARD_MIB,
                       invoke_sha256=fingerprints[(HERE / "invoke.py").relative_to(checkout).as_posix()],
                       predictor_sha256=fingerprints[(HERE / "predict.py").relative_to(checkout).as_posix()],
                       sandbox_sha256=fingerprints[(OFFLINE.HERE / "run.py").relative_to(checkout).as_posix()])
        weights, receipt["checkpoint"] = checkpoint_mounts(
            args.checkpoint_release.absolute(), args.checkpoint_release_sha256)
        runtime, environment, receipt["runtime_pins"] = runtime_mounts()
        environment["CUDA_VISIBLE_DEVICES"] = gpu
        candidate = [(HERE / "predict.py", "/candidate/referring.py"), (NAMED / "detect.py", "/candidate/detect.py"),
                     (LEARNED / "predict.py", "/candidate/predict.py")]
        command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/referring.py",
                   args.input_manifest_sha256]
        with TemporaryDirectory(prefix=".input-", dir=args.output.absolute()) as staging:
            mounts, rows = projection_mounts(args.input_dir.absolute(), args.input_manifest_sha256, Path(staging))
            lane["count"] = len(rows)
            raw, errors = candidate_output(command, runtime + weights + candidate + mounts, environment, started,
                                           args.output, "candidate", lane)
        lane["runtime"], lane["images"] = verify_output(raw, errors, rows, args.input_manifest_sha256, gpu)
        remaining(started)
        OFFLINE.write_new(args.output / "predictions.jsonl", raw)
        lane["prediction_sha256"] = digest(raw)
        receipt["status"] = "passed"
    except (OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.SubprocessError) as error:
        receipt["error"] = str(error)
        print(f"Grounding DINO referring-expression adapter: {error}", file=sys.stderr)
    finally:
        receipt["wall_ns"] = monotonic_ns() - started
        OFFLINE.write_new(args.output / "receipt.json", wire(receipt))
        print(wire(receipt).decode(), end="")
    return 0 if receipt["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
