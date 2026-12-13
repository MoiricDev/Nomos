#!/usr/bin/env python3
"""Run frozen CLIP on one isolated still-image shortlist projection."""

from argparse import ArgumentParser
from hashlib import file_digest, sha1
from importlib.util import module_from_spec, spec_from_file_location
import os
from pathlib import Path
import stat
from struct import pack
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic_ns


HERE = Path(__file__).resolve().parent
NAMED = HERE.parent / "named"
REFERRING = HERE.parent / "referring"
sys.path.insert(0, str(NAMED))
from invoke_detector import EXPERIMENTS, LEARNED, OFFLINE, TIMEOUT_NS, candidate_output, remaining, runtime_mounts
from invoke_detector import single_gpu, verified_bytes
from predict import GPU_HARD_MIB, SCALE, VERSIONS, digest, exact_fields, hex_digest, need, parse_json, wire


def load_local(name, path):
    spec = spec_from_file_location(name, path)
    module = module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


referring_invoke = load_local("referring_invoke", REFERRING / "invoke.py")
sys.modules["referring"] = referring_invoke.referring
ranking = load_local("ranking_predict", HERE / "predict.py")

REVISION = "1a25a446712ba5ee05982a381eed697ef9b435cf"
LICENSE = "mit"
RELEASE_FILES = {
    "README.md": (7464, "f98c15535900ca2429412e47fdee969e15f4bd23"),
    "config.json": (4355, "d26170f0026871b515cf2bd1107a3143f0530a65"),
    "merges.txt": (524618, "80954e3a66452c700b68842dcebc85e08dd3306a"),
    "model.safetensors": (605157884, ranking.WEIGHTS_SHA256),
    "preprocessor_config.json": (316, "5a12a1eb250987a4eee0e3e7d7338c4b22724be1"),
    "special_tokens_map.json": (389, "9bfb42aa97dcd61e89f279ccaee988bccb4fabae"),
    "tokenizer.json": (2224041, "564c0ebd5ce29c4ee4864004aee693deadd3128c"),
    "tokenizer_config.json": (904, "e3e138b103e00cb9cfb2ab6ef11d96b47ddd9e04"),
    "vocab.json": (862328, "182766ce89b439768edadda342519f33802f5364"),
}


def source_identity():
    source = referring_invoke.source_identity()
    root = EXPERIMENTS.parent
    for path in (HERE / "invoke.py", HERE / "predict.py"):
        name = path.relative_to(root).as_posix()
        committed = subprocess.check_output(["git", "-C", str(root), "show", f"{source['commit']}:{name}"], timeout=5)
        need(OFFLINE.safe_read(path, OFFLINE.SOURCE_LIMIT) == committed,
             f"working file differs from committed source: {name}")
        source["files_sha256"][name] = digest(committed)
    return source


def checkpoint_mounts(manifest, manifest_sha, staging):
    release = parse_json(verified_bytes(manifest, manifest_sha, 16 * 1024))
    need(exact_fields(release, "schema model revision license files")
         and (release["schema"], release["model"], release["revision"], release["license"])
         == ("violet-clip-release-v1", ranking.MODEL, REVISION, LICENSE), "unexpected CLIP release identity")
    files = release["files"]
    need(isinstance(files, dict) and set(files) == RELEASE_FILES.keys(), "unexpected checkpoint files")
    directory = manifest.parent / "checkpoint"
    need(directory.is_dir() and not directory.is_symlink()
         and {path.name for path in directory.iterdir()} == RELEASE_FILES.keys(), "unexpected checkpoint directory")
    mounts = []
    for name, (size, release_identity) in RELEASE_FILES.items():
        info, source = files[name], directory / name
        need(exact_fields(info, "size sha256 release_identity") and type(info["size"]) is int and info["size"] == size
             and hex_digest(info["sha256"]) and info["release_identity"] == release_identity,
             f"invalid release entry: {name}")
        if name == "model.safetensors":
            need(info["sha256"] == ranking.WEIGHTS_SHA256, "invalid pinned weights digest")
            fd = os.open(source, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
            with os.fdopen(fd, "rb") as stream:
                details = os.fstat(stream.fileno())
                need(stat.S_ISREG(details.st_mode) and details.st_size == size
                     and file_digest(stream, "sha256").hexdigest() == ranking.WEIGHTS_SHA256,
                     "weights differ from the pinned release")
        else:
            raw = verified_bytes(source, info["sha256"], size)
            git_blob = sha1(f"blob {size}\0".encode("ascii") + raw).hexdigest()
            need(len(raw) == size and git_blob == release_identity, f"file differs from the pinned release: {name}")
            if name == "README.md":
                continue
            source = staging / name
            OFFLINE.write_new(source, raw)
        mounts.append((source, f"/checkpoint/{name}"))
    return mounts, release | {"release_sha256": manifest_sha, "weights_sha256": ranking.WEIGHTS_SHA256}


def projection_mounts(directory, manifest_sha, staging):
    need(directory.is_dir() and not directory.is_symlink(), "expected an independent lane directory")
    manifest = verified_bytes(directory / "manifest.json", manifest_sha, ranking.MANIFEST_LIMIT)
    rows = ranking.read_manifest(manifest)
    local_manifest = staging / "manifest.json"
    OFFLINE.write_new(local_manifest, manifest)
    mounts = [(local_manifest, "/input/manifest.json")]
    for row in rows:
        name = row["id"] + ".jpg"
        raw = verified_bytes(directory / name, row["image_sha256"], referring_invoke.referring.IMAGE_LIMIT)
        need(raw, f"empty JPEG input: {name}")
        local_image = staging / name
        OFFLINE.write_new(local_image, raw)
        mounts.append((local_image, f"/input/{name}"))
    return mounts, rows


def cosine_array(values, box_count):
    return (isinstance(values, list) and len(values) == box_count
            and all(type(value) is int and -SCALE <= value <= SCALE for value in values))


def digest_array(values, count):
    return isinstance(values, list) and len(values) == count and all(map(hex_digest, values))


def verify_image(line, observed, row):
    case, box_count = row["id"], len(row["boxes_ppm"])
    prompt_ids = [prompt["id"] for prompt in row["prompts"]]
    reply = parse_json(line)
    need(exact_fields(reply, "id image_sha256 prompts") and reply["id"] == case
         and reply["image_sha256"] == row["image_sha256"] and isinstance(reply["prompts"], list)
         and len(reply["prompts"]) == ranking.PROMPTS and wire(reply) == line + b"\n",
         f"prediction identity differs: {case}")
    for prediction, key in zip(reply["prompts"], prompt_ids, strict=True):
        need(exact_fields(prediction, "id crop_micros blur_micros") and prediction["id"] == key
             and cosine_array(prediction["crop_micros"], box_count) and cosine_array(prediction["blur_micros"], box_count),
             f"prompt identity or cosine arrays differ: {case}, {key}")
    need(exact_fields(observed, "kind id image_sha256 source_size source_mode decoded_rgb_sha256 model_boxes_xyxy "
                                "model_image_shape model_pixel_sha256 cosine_shape prompt_ids prompt_sha256 token_width "
                                "active_tokens model_token_ids_sha256 model_attention_mask_sha256 prediction_sha256 elapsed_ns")
         and observed["kind"] == "image" and observed["id"] == case and observed["image_sha256"] == row["image_sha256"]
         and observed["source_size"] == [row["width"], row["height"]]
         and observed["source_mode"] in referring_invoke.referring.JPEG_MODES and hex_digest(observed["decoded_rgb_sha256"])
         and observed["model_boxes_xyxy"] == ranking.pixel_boxes(row)
         and observed["model_image_shape"] == [2 * box_count, 3, ranking.IMAGE_SIZE, ranking.IMAGE_SIZE]
         and observed["cosine_shape"] == [ranking.PROMPTS, 2 * box_count]
         and digest_array(observed["model_pixel_sha256"], 2 * box_count)
         and observed["prompt_ids"] == prompt_ids and observed["prediction_sha256"] == digest(line + b"\n")
         and observed["prompt_sha256"] == [digest(prompt.encode("ascii")) for prompt in ranking.rendered_prompts(row)]
         and type(observed["elapsed_ns"]) is int and 0 < observed["elapsed_ns"] < TIMEOUT_NS,
         f"CLIP readback differs from the input or predictions: {case}")
    counts, width = observed["active_tokens"], observed["token_width"]
    need(type(width) is int and ranking.MIN_TEXT_TOKENS <= width <= ranking.MAX_TEXT_TOKENS
         and isinstance(counts, list) and len(counts) == ranking.PROMPTS
         and all(type(count) is int and ranking.MIN_TEXT_TOKENS <= count <= width for count in counts)
         and max(counts) == width and digest_array(observed["model_token_ids_sha256"], ranking.PROMPTS),
         f"invalid prompt token readback: {case}")
    masks = [digest(pack(f"<{width}q", *([1] * count + [0] * (width - count)))) for count in counts]
    need(observed["model_attention_mask_sha256"] == masks, f"attention padding differs: {case}")


def verify_output(raw, errors, rows, manifest_sha, gpu):
    need(raw.endswith(b"\n") and len(raw.splitlines()) == len(rows), "incomplete predictions")
    diagnostics = [parse_json(line.removeprefix(ranking.DIAGNOSTIC))
                   for line in errors.splitlines() if line.startswith(ranking.DIAGNOSTIC)]
    need(len(diagnostics) == len(rows) + 1, "incomplete sandbox readback")
    for row, line, observed in zip(rows, raw.splitlines(), diagnostics[:-1], strict=True):
        verify_image(line, observed, row)
    runtime = diagnostics[-1]
    expected = {
        "kind": "runtime", "manifest_sha256": manifest_sha, "checkpoint_bytes_sha256": ranking.WEIGHTS_SHA256,
        "gpu_uuid": gpu, "versions": VERSIONS, "dtype": "torch.bfloat16", "score_dtype": "torch.float32",
        "attention": "eager", "custom_kernels": False, "eval": True, "deterministic": True,
        "image_size": ranking.IMAGE_SIZE, "fill_rgb": list(ranking.FILL), "blur_radius": ranking.BLUR_RADIUS,
        "text_microbatch": ranking.PROMPTS, "vision_microbatch": ranking.VISION_MICROBATCH,
        "projection_dim": ranking.PROJECTION_DIM, "parameters": ranking.PARAMETERS, "cases": len(rows),
    }
    need(all(type(runtime[key]) is type(value) and runtime[key] == value for key, value in expected.items()),
         "runtime readback differs from the declared CLIP evaluator")
    need(0 < runtime["peak_cuda_allocated_bytes"] <= runtime["peak_cuda_reserved_bytes"] <= GPU_HARD_MIB * 1024**2
         and runtime["peak_rss_kib"] > 0 and 0 < runtime["model_load_ns"] <= runtime["startup_ns"] < TIMEOUT_NS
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
        "schema": "violet-referring-rank-inference-v1", "candidate": ranking.MODEL,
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
        runtime, environment, receipt["runtime_pins"] = runtime_mounts()
        environment["CUDA_VISIBLE_DEVICES"] = gpu
        candidate = [(HERE / "predict.py", "/candidate/ranking.py"), (REFERRING / "predict.py", "/candidate/referring.py"),
                     (NAMED / "detect.py", "/candidate/detect.py"), (LEARNED / "predict.py", "/candidate/predict.py")]
        command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/ranking.py", args.input_manifest_sha256]
        with TemporaryDirectory(prefix=".input-", dir=args.output.absolute()) as staging:
            mounts, rows = projection_mounts(args.input_dir.absolute(), args.input_manifest_sha256, Path(staging))
            weights, receipt["checkpoint"] = checkpoint_mounts(
                args.checkpoint_release.absolute(), args.checkpoint_release_sha256, Path(staging))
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
        print(f"CLIP referring rank adapter: {error}", file=sys.stderr)
    finally:
        receipt["wall_ns"] = monotonic_ns() - started
        OFFLINE.write_new(args.output / "receipt.json", wire(receipt))
        print(wire(receipt).decode(), end="")
    return 0 if receipt["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
