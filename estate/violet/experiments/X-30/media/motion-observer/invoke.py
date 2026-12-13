#!/usr/bin/env python3
"""Run one answer-free SmolVLM2 projection under the reviewed GPU runtime."""

import argparse
from hashlib import file_digest, sha256
import math
import os
from pathlib import Path
import re
import resource
import stat
import subprocess
import sys
import tempfile
from time import monotonic_ns


HERE = Path(__file__).resolve().parent
EXPERIMENTS = HERE.parents[2]
PILOT = EXPERIMENTS / "X-31" / "gpu"
sys.path.insert(0, str(HERE))
import predict
sys.path.insert(0, str(PILOT))
import pilot


OFFLINE = pilot.inference.OFFLINE
MODEL = "HuggingFaceTB/SmolVLM2-256M-Video-Instruct"
REVISION = "9cda5c165b28c68a52e9bb542d2b89f0f6963709"
WEIGHTS = "dcc8f4c00d30d70bb3028a1bfc373e1b1972e25919f8788183cae4ae72431ce2"
REVIEWED_PILOT = "4915a6d9b84f31cbc4073b981e08f3aac02d86636173d52254e6685f9027936c"
SUPPLEMENT = Path("/data/violet/x30-nextgqa-intake/motion-v1/dependencies")
SUPPLEMENT_SHA256 = "8f067b0ac197f98e3cffac24377a47df063b270b54791d191dab70dab387b41e"
NUM2WORDS = "num2words-0.5.14-py3-none-any.whl"
TIMEOUT_NS = 700 * 10**9
STDOUT_LIMIT = 1024 * 1024
ANSWER_IDS = {"A": 330, "B": 389, "C": 340, "D": 422, "E": 414, "F": 426}
PREDICTION_FIELDS = ("id delivery clip_sha256 prompt_sha256 model_prompt_sha256 input_ids_sha256 "
                     "input_tokens ordered_rgb_sha256 frame_rgb_sha256 slot_seconds pixel_input_sha256 "
                     "answer_token_ids logits timing_ns")


def single_gpu():
    uuid = os.environ.get("VIOLET_GPU_UUID", "")
    if (not re.fullmatch(r"GPU-[0-9a-fA-F-]{36}", uuid)
            or os.environ.get("CUDA_VISIBLE_DEVICES") != uuid
            or os.environ.get("VIOLET_GPU_HARD_MIB") != "3584"):
        raise ValueError("motion observer requires the qualified 3584 MiB Violet GPU worker")
    return uuid


def source_identity():
    root = EXPERIMENTS.parent
    command = ["git", "-C", str(root)]
    revision = subprocess.check_output(command + ["rev-parse", "HEAD"], timeout=5).decode().strip()
    sources = [HERE / "invoke.py", HERE / "predict.py", PILOT / "pilot.py", PILOT / "pilot.json",
               HERE.parent / "inference.py", HERE.parent / "media.py", OFFLINE.HERE / "run.py"]
    fingerprints = {}
    for path in sources:
        name = path.relative_to(root).as_posix()
        committed = subprocess.check_output(command + ["show", f"{revision}:{name}"], timeout=5)
        if OFFLINE.safe_read(path, OFFLINE.SOURCE_LIMIT) != committed:
            raise ValueError(f"motion observer source differs from committed content: {name}")
        fingerprints[name] = predict.digest(committed)
    return {"commit": revision, "files_sha256": fingerprints}


def verified_bytes(path, expected, limit):
    raw = OFFLINE.safe_read(path, limit)
    if not predict.hex_digest(expected) or predict.digest(raw) != expected:
        raise ValueError(f"artifact digest changed: {path.name}")
    return raw


def verify_file(path, size, expected):
    if type(size) is not int or size < 1 or not predict.hex_digest(expected):
        raise ValueError(f"invalid artifact size or digest pin: {path.name}")
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        details = os.fstat(stream.fileno())
        if (not stat.S_ISREG(details.st_mode) or details.st_size != size
                or file_digest(stream, "sha256").hexdigest() != expected):
            raise ValueError(f"artifact content differs from its pinned release: {path.name}")


def checkpoint_mounts(manifest, manifest_sha):
    release = predict.parse_json(verified_bytes(manifest, manifest_sha, 16 * 1024))
    if ((release.get("model"), release.get("revision"), release.get("license"))
            != (MODEL, REVISION, "Apache-2.0")):
        raise ValueError("unexpected SmolVLM2 model release identity")
    files = release.get("files")
    required = set(pilot.inference.MODEL_FILES["vision"])
    if not isinstance(files, dict) or set(files) != required | {"README.md"}:
        raise ValueError("unexpected checkpoint file roster")
    if not isinstance(files["model.safetensors"], dict) or files["model.safetensors"].get("sha256") != WEIGHTS:
        raise ValueError("SmolVLM2 weights differ from the reviewed release")
    checkpoint = manifest.parent / "checkpoint"
    if checkpoint.is_symlink():
        raise ValueError("checkpoint directory must be local and regular")
    for name, info in files.items():
        if (not predict.exact_fields(info, "size sha256 release_identity")
                or not isinstance(info["release_identity"], str)
                or not re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", info["release_identity"])):
            raise ValueError(f"invalid checkpoint manifest entry: {name}")
        verify_file(checkpoint / name, info["size"], info["sha256"])
    mounts = [(checkpoint / name, f"/checkpoint/{name}") for name in sorted(required)]
    identity = {"model": MODEL, "revision": REVISION, "license": "Apache-2.0",
                "release_sha256": manifest_sha, "weights_sha256": WEIGHTS, "files": files}
    return mounts, identity


def runtime_mounts():
    pins = predict.parse_json(verified_bytes(PILOT / "pilot.json", REVIEWED_PILOT, 32 * 1024))["cuda"]
    inference = pilot.inference
    names = OFFLINE.RUNTIME_LIBS + inference.LIB_NAMES + pilot.DRIVERS
    mounted = {f"/lib64/{name}": Path("/usr/lib64") / name for name in names}
    mounted.update({"/runtime/python": inference.RUNTIME / "python/cpython-3.12-linux-x86_64-gnu",
                    "/runtime/packages": inference.RUNTIME / "venv/lib/python3.12/site-packages",
                    "/runtime/cuda": pilot.CUDA / "site-packages"})
    mounted.update({f"/runtime/pillow/{name}": inference.PILLOW / name
                    for name in ("PIL", "pillow.libs", "pillow-12.2.0.dist-info")})
    expected = {target: digest for target, digest in pins["mounts_sha256"].items()
                if not target.startswith("/checkpoint/")}
    fingerprints = pilot.fingerprints(mounted)
    if fingerprints != expected:
        changed = sorted(target for target in fingerprints.keys() | expected.keys()
                         if fingerprints.get(target) != expected.get(target))
        raise ValueError(f"runtime/driver mounts differ from X-31 CUDA review: {', '.join(changed)}")
    installed = pins["installed_manifest_sha256"]
    verified_bytes(pilot.CUDA / "installed.json", installed, 4 * 1024 * 1024)
    supplement = predict.parse_json(verified_bytes(SUPPLEMENT / "release.json", SUPPLEMENT_SHA256, 16 * 1024))
    supplement_files = supplement["packages"]
    for package, name in (("num2words", NUM2WORDS), ("docopt", "docopt.py")):
        release = supplement_files[package]
        if release["mount"]["name"] != name or release["version"] != predict.VERSIONS[package]:
            raise ValueError(f"unexpected supplemental package identity: {package}")
        for artifact in (release["source"], release["mount"]):
            verify_file(SUPPLEMENT / artifact["name"], artifact["size"], artifact["sha256"])
        mounted[f"/runtime/extras/{name}"] = SUPPLEMENT / name
    files = [(source, target) for target, source in sorted(mounted.items())
             if target.removeprefix("/lib64/") not in OFFLINE.RUNTIME_LIBS]
    identity = {"x31_pilot_sha256": REVIEWED_PILOT, "mounts_sha256": fingerprints,
                "installed_manifest_sha256": installed, "supplement_release_sha256": SUPPLEMENT_SHA256,
                "supplement": supplement_files}
    environment = inference.ENV | {
        "PYTHONPATH": f"/runtime/cuda:/runtime/packages:/runtime/pillow:/runtime/extras/{NUM2WORDS}:/runtime/extras",
        "LD_LIBRARY_PATH": "/lib64",
    }
    return files, environment, identity


def projection_mounts(projection, projection_sha):
    if projection.is_symlink() or not projection.is_dir():
        raise ValueError("expected one local projection directory")
    manifest = projection / "requests.json"
    raw = verified_bytes(manifest, projection_sha, predict.MAX_PROJECTION_BYTES)
    clips, requests = predict.read_projection(raw)
    mounts = [(manifest, "/inputs/requests.json")]
    media_evidence = {}
    for clip_id, clip in clips.items():
        filename = f"{clip_id}.rgb"
        path = projection / filename
        size = predict.extent(clip)
        raw = verified_bytes(path, clip["sha256"], predict.FRAMES * size)
        if len(raw) != predict.FRAMES * size:
            raise ValueError(f"projected RGB extent mismatch: {filename}")
        frames = [memoryview(raw)[offset:offset + size] for offset in range(0, len(raw), size)]
        frame_digests = [predict.digest(frame) for frame in frames]
        for row in requests:
            if row["clip"] != clip_id:
                continue
            order = row["permutation"]
            ordered = sha256()
            for slot in order:
                ordered.update(frames[slot])
            media_evidence[row["id"]] = {"clip_sha256": clip["sha256"], "ordered_rgb_sha256": ordered.hexdigest(),
                                         "frame_rgb_sha256": [frame_digests[slot] for slot in order],
                                         "slot_seconds": predict.SLOT_SECONDS}
        mounts.append((path, f"/inputs/{filename}"))
    identity = {"requests_sha256": projection_sha, "request_count": len(requests), "clip_count": len(clips),
                "clips_sha256": {clip_id: clip["sha256"] for clip_id, clip in clips.items()}}
    return mounts, requests, media_evidence, identity


def output_limits():
    resource.setrlimit(resource.RLIMIT_FSIZE, (STDOUT_LIMIT, STDOUT_LIMIT))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def candidate_output(command, mounts, environment, started, receipt):
    argv = OFFLINE.sandbox_argv(command, mounts, environment=environment, dev_null=True)
    devices = ["--proc", "/proc", "--dev-bind", "/dev/urandom", "/dev/urandom"]
    for device in pilot.DEVICES:
        devices.extend(["--dev-bind", device, device])
    argv[1:1] = devices
    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        remaining = (TIMEOUT_NS - (monotonic_ns() - started)) / 10**9
        if remaining <= 0:
            raise ValueError("host verification exhausted the motion observer deadline")
        launch_started = monotonic_ns()
        with subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=stdout, stderr=stderr, env={},
                              preexec_fn=output_limits) as sandbox:
            receipt["sandbox_pid"] = sandbox.pid
            try:
                returncode = sandbox.wait(timeout=remaining)
            except subprocess.TimeoutExpired:
                sandbox.kill()
                sandbox.wait()
                receipt["sandbox_timed_out"] = True
                returncode = 124
        receipt.update(sandbox_exit=returncode, sandbox_wall_ns=monotonic_ns() - launch_started)
        stderr.seek(0)
        diagnostics = stderr.read(STDOUT_LIMIT + 1)
        receipt["stderr_sha256"] = predict.digest(diagnostics)
        if diagnostics:
            receipt["stderr_tail"] = diagnostics[-8192:].decode(errors="replace")
        stdout.seek(0)
        raw = stdout.read(STDOUT_LIMIT + 1)
        receipt["candidate_stdout_sha256"] = predict.digest(raw)
        receipt["candidate_stdout_bytes"] = len(raw)
        if len(raw) >= STDOUT_LIMIT:
            raise ValueError("candidate reached its stdout byte limit")
        if returncode:
            raise ValueError(f"candidate exited with status {returncode}")
        return raw


def verify_output(raw, requests, media_evidence):
    if not raw.endswith(b"\n"):
        raise ValueError("candidate stdout is not complete JSON Lines")
    lines = raw.split(b"\n")[:-1]
    if len(lines) != len(requests) + 1:
        raise ValueError("candidate stdout does not have one row per request and a runtime record")
    predictions = []
    for line, request in zip(lines[:-1], requests, strict=True):
        row = predict.parse_json(line)
        name = request["id"]
        expected = media_evidence.get(name)
        legal = {letter: ANSWER_IDS[letter] for letter in request["legal"]}
        if (not predict.exact_fields(row, PREDICTION_FIELDS)
                or row["id"] != name or row["answer_token_ids"] != legal
                or not isinstance(row["logits"], dict) or row["logits"].keys() != legal.keys()
                or not all(type(value) in (float, int) and math.isfinite(value) for value in row["logits"].values())
                or row["prompt_sha256"] != predict.digest(request["prompt"].encode())
                or not predict.hex_digest(row["input_ids_sha256"])
                or not predict.hex_digest(row["model_prompt_sha256"])
                or type(row["input_tokens"]) is not int or not 1 <= row["input_tokens"] <= predict.MAX_INPUT_TOKENS
                or not predict.exact_fields(row["timing_ns"], "prepare forward")
                or not all(type(value) is int and value >= 0 for value in row["timing_ns"].values())):
            raise ValueError(f"invalid prediction row or legal logits: {name}")
        if expected is None:
            expected = {"delivery": "text_only", "clip_sha256": None, "ordered_rgb_sha256": None,
                        "frame_rgb_sha256": [], "slot_seconds": [], "pixel_input_sha256": None}
        else:
            if not predict.hex_digest(row["pixel_input_sha256"]):
                raise ValueError(f"video prediction lacks a bounded model pixel-input digest: {name}")
            expected = expected | {"delivery": "smolvlm2_native_video"}
        if any(row[key] != value for key, value in expected.items()):
            raise ValueError(f"prediction delivery differs from independently checked projected bytes: {name}")
        predictions.append(line + b"\n")
    runtime = predict.parse_json(lines[-1])
    if (not isinstance(runtime, dict) or runtime.get("kind") != "runtime" or runtime.get("batch_size") != 1
            or runtime.get("dtype") != "torch.float16" or runtime.get("attention") != "sdpa"
            or not isinstance(runtime.get("versions"), dict)
            or any(runtime["versions"].get(name) != version for name, version in predict.VERSIONS.items())
            or any(type(runtime.get(name)) is not int or runtime[name] <= 0 for name in
                   ("namespace_pid", "startup_ns", "model_load_ns", "inference_ns", "peak_cuda_allocated_bytes",
                    "peak_cuda_reserved_bytes", "peak_rss_kib"))):
        raise ValueError("candidate runtime record differs from the pinned execution profile")
    for key in ("ambient_before", "ambient_after"):
        ambient = runtime.get(key)
        if (not predict.exact_fields(ambient, "free_bytes total_bytes")
                or any(type(value) is not int for value in ambient.values())
                or not 0 <= ambient["free_bytes"] <= ambient["total_bytes"]):
            raise ValueError("invalid CUDA ambient memory sample")
    return b"".join(predictions), runtime


def main():
    started = monotonic_ns()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("projection", type=Path)
    parser.add_argument("projection_sha256")
    parser.add_argument("checkpoint_release", type=Path)
    parser.add_argument("checkpoint_release_sha256")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    args.output.mkdir(mode=0o700)
    receipt = {"schema": "violet-nextgqa-motion-candidate-v1", "scope": "answer-free legal next-token logits",
               "status": "failed", "host_pid": os.getpid(), "timeout_seconds": TIMEOUT_NS // 10**9,
               "stdout_limit_bytes": STDOUT_LIMIT}
    try:
        gpu = single_gpu()
        receipt.update(gpu_uuid=gpu, gpu_hard_mib=3584, source=source_identity())
        data_mounts, requests, evidence, receipt["projection"] = projection_mounts(
            args.projection.absolute(), args.projection_sha256)
        weights, receipt["checkpoint"] = checkpoint_mounts(
            args.checkpoint_release.absolute(), args.checkpoint_release_sha256)
        runtime_files, environment, receipt["runtime_pins"] = runtime_mounts()
        environment["CUDA_VISIBLE_DEVICES"] = gpu
        candidate = [(HERE / "predict.py", "/candidate/predict.py")]
        command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/predict.py", args.projection_sha256]
        raw = candidate_output(command, runtime_files + weights + data_mounts + candidate, environment, started, receipt)
        predictions, receipt["runtime"] = verify_output(raw, requests, evidence)
        OFFLINE.write_new(args.output / "predictions.jsonl", predictions)
        receipt.update(status="passed", predictions_sha256=predict.digest(predictions), prediction_count=len(requests))
    except (OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.SubprocessError) as error:
        receipt["error"] = str(error)
        print(f"motion observer: {error}", file=sys.stderr)
        if receipt.get("stderr_tail"):
            print(receipt["stderr_tail"], file=sys.stderr, end="")
    finally:
        receipt["wall_ns"] = monotonic_ns() - started
        raw_receipt = predict.wire(receipt)
        OFFLINE.write_new(args.output / "receipt.json", raw_receipt)
        print(predict.wire({"status": receipt["status"], "receipt_sha256": predict.digest(raw_receipt)}).decode(),
              end="")
    return 0 if receipt["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
