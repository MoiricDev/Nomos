#!/usr/bin/env python3
"""Run the frozen Grounding DINO detector in two independent GPU sandboxes."""

from argparse import ArgumentParser
from hashlib import file_digest
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic_ns


HERE = Path(__file__).resolve().parent
LEARNED = HERE.parent / "learned"
sys.path.insert(0, str(LEARNED))
sys.path.insert(0, str(HERE))
from invoke import (
    EXPERIMENTS, OFFLINE, ORIENTATIONS, OUTPUT_LIMIT, TIMEOUT_NS, candidate_output, remaining,
    runtime_mounts, single_gpu, source_identity as learned_source_identity, verified_bytes,
)

import detect
from predict import (
    CHECKPOINTS, FRAMES, GPU_HARD_MIB, MANIFEST_LIMIT, SCALE, STRIDE, VERSIONS, digest,
    exact_fields, hex_digest, need, parse_json, valid_box, wire,
)


MODEL = "IDEA-Research/grounding-dino-tiny"
REVISION = "a2bb814dd30d776dcf7e30523b00659f4f141c71"
LICENSE = "Apache-2.0"
REGISTRY_SHA256 = "228d936d6011417ef0e161ee6edae901597f95231a924b9428774d702f657a1a"
CHECKPOINT_SHA256 = {
    "README.md": "cf46f74c7b6850f1d5cbe406028324d8798148726016d46a69a365b4a2d3e89f",
    "added_tokens.json": "909e96cb32d92ce728a01bc99850cbba26196d74115c17ebeb019275412588f2",
    "config.json": "eec82c5ab66e16df12a9a212e68ac011779927c2536cf9078658e35d85f0c67a",
    "model.safetensors": detect.WEIGHTS_SHA256,
    "preprocessor_config.json": "8454179ba95e2ad22947835aad7b45862a601fc0055ab88bf1ee70892d3aea60",
    "special_tokens_map.json": "b6d346be366a7d1d48332dbc9fdf3bf8960b5d879522b7799ddba59e76237ee3",
    "tokenizer.json": "d241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66",
    "tokenizer_config.json": "d40ab645b68211910b9170d22433d43186a6ec8ee6fd10ba170524b25bf4fb56",
    "vocab.txt": "07eced375cec144d27c900241f3e339478dec958f92fddbc551f295c992038a3",
}


def source_identity():
    source = learned_source_identity()
    root = EXPERIMENTS.parent
    for path in (HERE / "invoke_detector.py", HERE / "detect.py", HERE / "README.md"):
        name = path.relative_to(root).as_posix()
        committed = subprocess.check_output(["git", "-C", str(root), "show", f"{source['commit']}:{name}"], timeout=5)
        need(OFFLINE.safe_read(path, OFFLINE.SOURCE_LIMIT) == committed,
             f"working file differs from committed source: {name}")
        source["files_sha256"][name] = digest(committed)
    return source


def checkpoint_mounts(manifest, manifest_sha):
    release = parse_json(verified_bytes(manifest, manifest_sha, 16 * 1024))
    need(exact_fields(release, "model revision license files release_registry_sha256")
         and (release["model"], release["revision"], release["license"], release["release_registry_sha256"])
         == (MODEL, REVISION, LICENSE, REGISTRY_SHA256), "unexpected Grounding DINO release identity")
    files = release["files"]
    need(isinstance(files, dict) and set(files) == CHECKPOINT_SHA256.keys(), "unexpected checkpoint files")
    directory = manifest.parent / "checkpoint"
    need(directory.is_dir() and not directory.is_symlink(), "expected the local checkpoint directory")
    mounts = []
    for name, expected in CHECKPOINT_SHA256.items():
        info, path = files[name], directory / name
        need(exact_fields(info, "size sha256 release_identity")
             and type(info["size"]) is int and info["size"] > 0 and info["sha256"] == expected
             and isinstance(info["release_identity"], str)
             and re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", info["release_identity"]),
             f"invalid release entry: {name}")
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as stream:
            details = os.fstat(stream.fileno())
            need(stat.S_ISREG(details.st_mode) and details.st_size == info["size"]
                 and file_digest(stream, "sha256").hexdigest() == expected, f"artifact differs from its release: {name}")
        if name != "README.md":
            mounts.append((path, f"/checkpoint/{name}"))
    return mounts, release | {"release_sha256": manifest_sha, "weights_sha256": detect.WEIGHTS_SHA256}


def projection_mounts(directory, manifest_sha, staging):
    need(directory.is_dir() and not directory.is_symlink(), "expected an independent lane directory")
    manifest = directory / "clips.json"
    manifest_raw = verified_bytes(manifest, manifest_sha, MANIFEST_LIMIT)
    rows = detect.read_manifest(manifest_raw)
    local_manifest = staging / "clips.json"
    OFFLINE.write_new(local_manifest, manifest_raw)
    mounts = [(local_manifest, "/input/clips.json")]
    evidence = {}
    for row in rows:
        case = row["id"]
        name = case + ".rgb"
        raw = verified_bytes(directory / name, row["rgb_sha256"], FRAMES * STRIDE)
        need(len(raw) == FRAMES * STRIDE, f"invalid RGB extent: {name}")
        frames = [raw[slot * STRIDE:(slot + 1) * STRIDE] for slot in CHECKPOINTS]
        for slot, frame in zip(CHECKPOINTS, frames, strict=True):
            target = detect.frame_name(case, slot)
            local_frame = staging / target
            OFFLINE.write_new(local_frame, frame)
            mounts.append((local_frame, f"/input/{target}"))
        evidence[case] = ([digest(frame) for frame in frames], digest(b"".join(frames)))
    return mounts, rows, evidence


def valid_detections(detections):
    if not isinstance(detections, list) or len(detections) != len(CHECKPOINTS):
        return False
    for slot in detections:
        if not isinstance(slot, list) or len(slot) > detect.MAX_DETECTIONS:
            return False
        boxes = set()
        previous = SCALE
        for entry in slot:
            if not (exact_fields(entry, "box_ppm score_ppm") and valid_box(entry["box_ppm"])
                    and type(entry["score_ppm"]) is int
                    and round(detect.BOX_THRESHOLD * SCALE) <= entry["score_ppm"] <= previous):
                return False
            box = tuple(entry["box_ppm"])
            if box in boxes:
                return False
            boxes.add(box)
            previous = entry["score_ppm"]
    return True


def verify_output(raw, errors, rows, frames, manifest_sha, gpu):
    need(raw.endswith(b"\n") and len(raw.splitlines()) == len(rows), "incomplete predictions")
    diagnostics = [parse_json(line.removeprefix(detect.DIAGNOSTIC))
                   for line in errors.splitlines() if line.startswith(detect.DIAGNOSTIC)]
    need(len(diagnostics) == len(rows) + 1, "incomplete sandbox readback")
    for row, line, observed in zip(rows, raw.splitlines(), diagnostics[:-1], strict=True):
        reply = parse_json(line)
        case = row["id"]
        need(exact_fields(reply, "id rgb_sha256 detections") and reply["id"] == case
             and reply["rgb_sha256"] == row["rgb_sha256"] and valid_detections(reply["detections"]),
             f"prediction identity or detections differ: {case}")
        slot_hashes, ordered_hash = frames[case]
        model_hashes = observed["model_frame_pixel_sha256"]
        need(observed["kind"] == "clip" and observed["id"] == case
             and observed["ordered_rgb_sha256"] == row["rgb_sha256"]
             and observed["slots"] == list(CHECKPOINTS) and observed["frame_rgb_sha256"] == slot_hashes
             and observed["ordered_checkpoint_rgb_sha256"] == ordered_hash and observed["prompt"] == row["query"] + "."
             and isinstance(model_hashes, list) and len(model_hashes) == len(CHECKPOINTS)
             and all(hex_digest(sha) for sha in model_hashes) and hex_digest(observed["model_pixel_input_sha256"])
             and hex_digest(observed["model_token_ids_sha256"])
             and type(observed["elapsed_ns"]) is int and 0 < observed["elapsed_ns"] < TIMEOUT_NS,
             f"detector readback differs from the ordered input: {case}")
    runtime = diagnostics[-1]
    need(runtime["kind"] == "runtime" and runtime["manifest_sha256"] == manifest_sha
         and runtime["checkpoint_bytes_sha256"] == detect.WEIGHTS_SHA256 and runtime["gpu_uuid"] == gpu
         and runtime["versions"] == VERSIONS and runtime["dtype"] == runtime["autocast"] == "torch.bfloat16"
         and runtime["attention"] == "eager" and runtime["custom_kernels"] is False
         and runtime["deterministic"] is True and runtime["eval"] is True and runtime["resize"] == detect.SIZE
         and runtime["image_shape"] == list(detect.PIXEL_SHAPE) and runtime["microbatch"] == len(CHECKPOINTS)
         and runtime["parameters"] == detect.PARAMETERS and runtime["clips"] == len(rows)
         and runtime["box_threshold_ppm"] == round(detect.BOX_THRESHOLD * SCALE)
         and runtime["text_threshold_ppm"] == round(detect.TEXT_THRESHOLD * SCALE),
         "runtime readback differs from the declared Grounding DINO detector")
    need(0 < runtime["peak_cuda_allocated_bytes"] <= runtime["peak_cuda_reserved_bytes"]
         <= GPU_HARD_MIB * 1024**2 and runtime["peak_rss_kib"] > 0
         and 0 < runtime["model_load_ns"] <= runtime["startup_ns"] < TIMEOUT_NS
         and 0 < runtime["inference_ns"] < TIMEOUT_NS, "invalid sandbox resource readback")
    return runtime, diagnostics[:-1]


def main():
    started = monotonic_ns()
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("projection", type=Path)
    parser.add_argument("binding_sha256")
    parser.add_argument("checkpoint_release", type=Path)
    parser.add_argument("checkpoint_release_sha256")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    args.output.mkdir(mode=0o700)
    orientations = {}
    receipt = {"schema": "violet-object-motion-inference-v1", "candidate": "grounding-dino-tiny",
               "status": "failed", "binding_sha256": args.binding_sha256, "timeout_seconds": TIMEOUT_NS // 10**9,
               "orientations": orientations}
    try:
        gpu = single_gpu()
        source = source_identity()
        fingerprints = source["files_sha256"]
        checkout = EXPERIMENTS.parent
        receipt.update(source=source, host_pid=os.getpid(), gpu_uuid=gpu, gpu_hard_mib=GPU_HARD_MIB,
                       invoke_sha256=fingerprints[(HERE / "invoke_detector.py").relative_to(checkout).as_posix()],
                       predictor_sha256=fingerprints[(HERE / "detect.py").relative_to(checkout).as_posix()],
                       sandbox_sha256=fingerprints[(OFFLINE.HERE / "run.py").relative_to(checkout).as_posix()])
        projection = args.projection.absolute()
        binding = parse_json(verified_bytes(projection / "binding.json", args.binding_sha256, OUTPUT_LIMIT))
        need(exact_fields(binding, "schema manifests key_sha256 rows")
             and binding["schema"] == "violet-object-motion-binding-v1" and hex_digest(binding["key_sha256"])
             and exact_fields(binding["manifests"], "forward reverse"), "invalid projection bindings")
        weights, receipt["checkpoint"] = checkpoint_mounts(
            args.checkpoint_release.absolute(), args.checkpoint_release_sha256)
        runtime, environment, receipt["runtime_pins"] = runtime_mounts()
        environment["CUDA_VISIBLE_DEVICES"] = gpu
        candidate = [(HERE / "detect.py", "/candidate/detect.py"), (LEARNED / "predict.py", "/candidate/predict.py")]
        command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/detect.py"]
        predictions = {}
        for mode in ORIENTATIONS:
            manifest_sha = binding["manifests"][mode]
            with TemporaryDirectory(prefix=f".{mode}-", dir=args.output.absolute()) as staging:
                mounts, rows, frames = projection_mounts(projection / mode, manifest_sha, Path(staging))
                lane = {"manifest_sha256": manifest_sha, "count": len(rows)}
                orientations[mode] = lane
                remaining(started)
                raw, errors = candidate_output(command + [manifest_sha], runtime + weights + candidate + mounts,
                                               environment, started, args.output, mode, lane)
            lane["runtime"], lane["clips"] = verify_output(raw, errors, rows, frames, manifest_sha, gpu)
            predictions[mode] = raw
        remaining(started)
        for mode, raw in predictions.items():
            OFFLINE.write_new(args.output / f"{mode}.jsonl", raw)
            orientations[mode]["prediction_sha256"] = digest(raw)
        receipt["status"] = "passed"
    except (OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.SubprocessError) as error:
        receipt["error"] = str(error)
        print(f"Grounding DINO adapter: {error}", file=sys.stderr)
    finally:
        receipt["wall_ns"] = monotonic_ns() - started
        OFFLINE.write_new(args.output / "receipt.json", wire(receipt))
        print(wire(receipt).decode(), end="")
    return 0 if receipt["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
