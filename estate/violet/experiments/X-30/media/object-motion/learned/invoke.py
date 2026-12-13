#!/usr/bin/env python3
"""Run each seeded tracking lane in an independent SAM 2.1 GPU sandbox."""

from argparse import ArgumentParser
from hashlib import file_digest
import os
from pathlib import Path
import re
import resource
import stat
import subprocess
import sys
from tempfile import TemporaryFile
from time import monotonic_ns


HERE = Path(__file__).resolve().parent
EXPERIMENTS = HERE.parents[3]
PILOT = EXPERIMENTS / "X-31" / "gpu"
sys.path.insert(0, str(HERE))
import predict

sys.path.insert(0, str(PILOT))
import pilot


OFFLINE = pilot.inference.OFFLINE
ORIENTATIONS = ("forward", "reverse")
CROP_BINDING_SCHEMA = "violet-crop-tracking-binding-v1"
HANDOFF_LANES = {
    "violet-davis-tracking-binding-v1": ("mapped", "free", "reference"),
    "violet-creator-tracking-binding-v1": ("mapped", "reference"),
    CROP_BINDING_SCHEMA: ("full", "low_detail_crop", "native_detail_crop"),
}
MODEL = "facebook/sam2.1-hiera-tiny"
REVISION = "de431c4043854a71d8101e17995dfe596bf101a5"
LICENSE = "Apache-2.0"
REGISTRY_SHA256 = "41f6af0cf5f484ae697e9bb60064349be2d889d58c78b5879686a4a9d178d973"
CHECKPOINT_SHA256 = {
    "README.md": "dfa401b1b9358b9650ae487dd2f2bb336fd745c3609e3244adf2e97a22343857",
    "config.json": "860aff9751b139d83a4ad7df1e5535416fded533e0ead02625edbefcb9953cce",
    "model.safetensors": predict.WEIGHTS_SHA256,
    "preprocessor_config.json": "6ebf229ee259368ce4a8d4f2fe893a72b053023710853e257253939e601f583d",
    "processor_config.json": "f8a68e865cfad115c1c2763f3d93eca7b1c622da06da2a9273eb437fb2389b6d",
    "video_preprocessor_config.json": "9fccfe5f464ec38c2f236d0e6a68e95511c80c22132fc2fa4b9f7b65f24fad95",
}
X31_PROFILE_SHA256 = "4915a6d9b84f31cbc4073b981e08f3aac02d86636173d52254e6685f9027936c"
X29_DEPS = Path("/data/violet/x29-runs/dynamics/assets/xlstm/deps")
X29_VISION = Path("/data/violet/x29-runs/video-control/runtime/torchvision")
OVERLAY_SHA256 = {
    "transformers": "38ef4277904983aa27832b6b31da4370e5ee04c3815cf8de5c909ce658ce393f",
    "transformers-4.57.6.dist-info": "7c84c8cae234140d871cc2766082c6893cc6c95a1bfb2bd922c2034d960c43a6",
    "tokenizers": "9db902016cf4605eb56b68ba1a0cda3ce2fb6f1b457f5f3679d633746252dd22",
    "tokenizers-0.22.2.dist-info": "c793bb324cd44daa77a73bd28b096932a4dca20e162b4714fee244dcc1eef72b",
    "torchvision": "fc70512a94da53c3a1f903d464373b5573f4f9c85f354b3a3827bd520a196d86",
    "torchvision-0.23.0+cpu.dist-info": "5947f9c5e15b43029898d9c4d92596266aed0a5d3802d89b63fd94700a3ada30",
    "torchvision.libs": "df6f9d5eee18f5003508ed892fc81180bfba25f49ca19087bf0aca5ab0e4860f",
}
TIMEOUT_NS = 600 * 10**9
OUTPUT_LIMIT = 256 * 1024


def single_gpu():
    gpu = os.environ.get("VIOLET_GPU_UUID", "")
    predict.need(re.fullmatch(r"GPU-[0-9a-fA-F-]{36}", gpu) and os.environ.get("CUDA_VISIBLE_DEVICES") == gpu
                 and os.environ.get("VIOLET_GPU_HARD_MIB") == str(predict.GPU_HARD_MIB),
                 "expected the qualified 3584 MiB Violet GPU worker")
    return gpu


def source_identity():
    root = EXPERIMENTS.parent
    command = ["git", "-C", str(root)]
    revision = subprocess.check_output(command + ["rev-parse", "HEAD"], timeout=5).decode().strip()
    sources = (HERE / "invoke.py", HERE / "predict.py", HERE / "README.md", PILOT / "pilot.py", PILOT / "pilot.json",
               HERE.parents[1] / "inference.py", HERE.parents[1] / "media.py", OFFLINE.HERE / "run.py")
    fingerprints = {}
    for path in sources:
        name = path.relative_to(root).as_posix()
        committed = subprocess.check_output(command + ["show", f"{revision}:{name}"], timeout=5)
        predict.need(OFFLINE.safe_read(path, OFFLINE.SOURCE_LIMIT) == committed,
                     f"working file differs from committed source: {name}")
        fingerprints[name] = predict.digest(committed)
    return {"commit": revision, "files_sha256": fingerprints}


def verified_bytes(path, expected, limit):
    raw = OFFLINE.safe_read(path, limit)
    predict.need(predict.hex_digest(expected) and predict.digest(raw) == expected,
                 f"artifact digest differs: {path.name}")
    return raw


def checkpoint_mounts(manifest, manifest_sha):
    release = predict.parse_json(verified_bytes(manifest, manifest_sha, 16 * 1024))
    predict.need(predict.exact_fields(release, "model revision license files release_registry_sha256")
                 and (release["model"], release["revision"], release["license"], release["release_registry_sha256"])
                 == (MODEL, REVISION, LICENSE, REGISTRY_SHA256), "unexpected SAM 2.1 release identity")
    files = release["files"]
    predict.need(isinstance(files, dict) and set(files) == CHECKPOINT_SHA256.keys(), "unexpected checkpoint files")
    directory = manifest.parent / "checkpoint"
    predict.need(directory.is_dir() and not directory.is_symlink(), "expected the local checkpoint directory")
    mounts = []
    for name, expected in CHECKPOINT_SHA256.items():
        info, path = files[name], directory / name
        predict.need(predict.exact_fields(info, "size sha256 release_identity")
                     and type(info["size"]) is int and info["size"] > 0 and info["sha256"] == expected
                     and isinstance(info["release_identity"], str)
                     and re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", info["release_identity"]),
                     f"invalid release entry: {name}")
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as stream:
            details = os.fstat(stream.fileno())
            predict.need(stat.S_ISREG(details.st_mode) and details.st_size == info["size"]
                         and file_digest(stream, "sha256").hexdigest() == expected,
                         f"artifact differs from its release: {name}")
        if name != "README.md":
            mounts.append((path, f"/checkpoint/{name}"))
    return mounts, release | {"release_sha256": manifest_sha, "weights_sha256": predict.WEIGHTS_SHA256}


def runtime_mounts():
    pins = predict.parse_json(verified_bytes(PILOT / "pilot.json", X31_PROFILE_SHA256, 32 * 1024))["cuda"]
    inference = pilot.inference
    libs = OFFLINE.RUNTIME_LIBS + inference.LIB_NAMES + pilot.DRIVERS
    mounted = {f"/lib64/{name}": Path("/usr/lib64") / name for name in libs}
    mounted.update({"/runtime/python": inference.RUNTIME / "python/cpython-3.12-linux-x86_64-gnu",
                    "/runtime/packages": inference.RUNTIME / "venv/lib/python3.12/site-packages",
                    "/runtime/cuda": pilot.CUDA / "site-packages"})
    mounted.update({f"/runtime/pillow/{name}": inference.PILLOW / name
                    for name in ("PIL", "pillow.libs", "pillow-12.2.0.dist-info")})
    expected = {target: digest for target, digest in pins["mounts_sha256"].items()
                if not target.startswith("/checkpoint/")}
    fingerprints = pilot.fingerprints(mounted)
    changed = sorted(target for target in fingerprints.keys() | expected.keys()
                     if fingerprints.get(target) != expected.get(target))
    predict.need(not changed, f"runtime or driver differs from X-31 CUDA review: {', '.join(changed)}")
    installed = pins["installed_manifest_sha256"]
    verified_bytes(pilot.CUDA / "installed.json", installed, 4 * 1024 * 1024)

    overlay = {name: (X29_VISION if name.startswith("torchvision") else X29_DEPS) / name for name in OVERLAY_SHA256}
    predict.need(all(path.is_dir() and not path.is_symlink() for path in overlay.values()),
                 "expected the staged SAM 2 runtime overlay directories")
    observed_overlay = pilot.fingerprints(overlay)
    predict.need(observed_overlay == OVERLAY_SHA256, "SAM 2 runtime overlay differs from its tree digests")
    mounted.update({f"/runtime/overlay/{name}": path for name, path in overlay.items()})
    mounts = [(source, target) for target, source in sorted(mounted.items())
              if target.removeprefix("/lib64/") not in OFFLINE.RUNTIME_LIBS]
    environment = inference.ENV | {
        "PYTHONPATH": "/runtime/overlay:/runtime/cuda:/runtime/packages:/runtime/pillow",
        "LD_LIBRARY_PATH": "/lib64",
        "PYTHONHASHSEED": "0",
        "CUBLAS_WORKSPACE_CONFIG": ":4096:8",
        "HF_HUB_DISABLE_PROGRESS_BARS": "1",
    }
    identity = {"x31_pilot_sha256": X31_PROFILE_SHA256, "mounts_sha256": fingerprints,
                "installed_manifest_sha256": installed, "overlay_sha256": observed_overlay}
    return mounts, environment, identity


def projection_mounts(directory, manifest_sha):
    predict.need(directory.is_dir() and not directory.is_symlink(), "expected an independent lane directory")
    manifest = directory / "clips.json"
    rows = predict.read_manifest(verified_bytes(manifest, manifest_sha, predict.MANIFEST_LIMIT))
    mounts = [(manifest, "/input/clips.json")]
    evidence = {}
    for row in rows:
        name = row["id"] + ".rgb"
        path = directory / name
        raw = verified_bytes(path, row["rgb_sha256"], predict.FRAMES * predict.STRIDE)
        predict.need(len(raw) == predict.FRAMES * predict.STRIDE, f"invalid RGB extent: {name}")
        evidence[row["id"]] = [predict.digest(frame) for frame in predict.source_frames(raw)]
        mounts.append((path, "/input/" + name))
    return mounts, rows, evidence


def binding_manifests(binding):
    schema, manifests = binding["schema"], binding["manifests"]
    if schema in HANDOFF_LANES:
        lanes = HANDOFF_LANES[schema]
        required = set(lanes) if schema == CROP_BINDING_SCHEMA else {"reference"}
        predict.need(predict.exact_fields(binding, "schema manifests") and isinstance(manifests, dict)
                     and required <= manifests.keys() <= set(lanes)
                     and all(predict.hex_digest(sha) for sha in manifests.values()),
                     "invalid seed-comparison tracking bindings")
        return {mode: manifests[mode] for mode in lanes if mode in manifests}
    predict.need(schema == "violet-object-motion-binding-v1"
                 and set(manifests) == set(ORIENTATIONS), "invalid projection bindings")
    return {mode: manifests[mode] for mode in ORIENTATIONS}


def verify_handoff_chronology(projections, schema):
    if schema == CROP_BINDING_SCHEMA:
        roster = [row["id"] for row in projections["full"][1]]
        predict.need(len(roster) in (9, 12) and all([row["id"] for row in rows] == roster
                     for _, rows, _ in projections.values()), "crop views do not have the same ordered roster")
        return
    _, reference_rows, _ = projections["reference"]
    reference_rgb = {row["id"]: row["rgb_sha256"] for row in reference_rows}
    for mode, (_, rows, _) in projections.items():
        predict.need(all(reference_rgb.get(row["id"]) == row["rgb_sha256"] for row in rows),
                     f"{mode} lane differs from the reference RGB chronology")


def remaining(started):
    seconds = (TIMEOUT_NS - (monotonic_ns() - started)) / 10**9
    predict.need(seconds > 0, "exhausted the 600 second inference deadline")
    return seconds


def output_limits():
    resource.setrlimit(resource.RLIMIT_FSIZE, (OUTPUT_LIMIT, OUTPUT_LIMIT))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def candidate_output(command, mounts, environment, started, output, mode, lane):
    argv = OFFLINE.sandbox_argv(command, mounts, environment=environment, dev_null=True)
    device_mounts = ["--proc", "/proc", "--dev-bind", "/dev/urandom", "/dev/urandom"]
    for device in pilot.DEVICES:
        device_mounts.extend(["--dev-bind", device, device])
    argv[1:1] = device_mounts
    with TemporaryFile() as stdout, TemporaryFile() as stderr:
        timeout = remaining(started)
        launched = monotonic_ns()
        with subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=stdout, stderr=stderr,
                              env={}, preexec_fn=output_limits) as sandbox:
            lane["sandbox_pid"] = sandbox.pid
            try:
                code = sandbox.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                sandbox.kill()
                sandbox.wait()
                lane["sandbox_timed_out"] = True
                code = 124
        lane.update(seconds=(monotonic_ns() - launched) / 10**9, sandbox_exit=code)
        stdout.seek(0)
        stderr.seek(0)
        raw, errors = stdout.read(OUTPUT_LIMIT + 1), stderr.read(OUTPUT_LIMIT + 1)
    OFFLINE.write_new(output / f"{mode}.stderr", errors)
    lane.update(stderr_sha256=predict.digest(errors), candidate_stdout_sha256=predict.digest(raw))
    predict.need(code == 0 and max(len(raw), len(errors)) < OUTPUT_LIMIT,
                 f"{mode} sandbox incomplete or oversized (exit {code})")
    return raw, errors


def verify_output(raw, errors, rows, frames, manifest_sha, gpu):
    predict.need(raw.endswith(b"\n") and len(raw.splitlines()) == len(rows), "incomplete predictions")
    diagnostics = [predict.parse_json(line.removeprefix(predict.DIAGNOSTIC))
                   for line in errors.splitlines() if line.startswith(predict.DIAGNOSTIC)]
    predict.need(len(diagnostics) == len(rows) + 1, "incomplete sandbox readback")
    for row, line, observed in zip(rows, raw.splitlines(), diagnostics[:-1], strict=True):
        reply = predict.parse_json(line)
        name = row["id"]
        predict.need(predict.exact_fields(reply, "id rgb_sha256 arms") and reply["id"] == name
                     and reply["rgb_sha256"] == row["rgb_sha256"] and predict.exact_fields(reply["arms"], "learned"),
                     f"prediction identity differs: {name}")
        boxes = reply["arms"]["learned"]
        predict.need(isinstance(boxes, list) and len(boxes) == len(predict.CHECKPOINTS) and boxes[0] == row["seed_ppm"]
                     and all(box is None or predict.valid_box(box) for box in boxes), f"invalid box series: {name}")
        predict.need(observed["kind"] == "clip" and observed["id"] == name
                     and observed["ordered_rgb_sha256"] == row["rgb_sha256"]
                     and observed["frame_rgb_sha256"] == frames[name] and observed["frame_count"] == predict.FRAMES
                     and observed["seed_source_xyxy"] == predict.seed_pixels(row["seed_ppm"])
                     and predict.hex_digest(observed["model_pixel_input_sha256"])
                     and type(observed["elapsed_ns"]) is int and observed["elapsed_ns"] > 0,
                     f"tracking readback differs from the ordered input: {name}")
        samples = observed["masks"]
        predict.need([sample["slot"] for sample in samples] == list(predict.CHECKPOINTS[1:]),
                     f"missing source-resolution masks: {name}")
        for box, sample in zip(boxes[1:], samples, strict=True):
            count = sample["foreground_pixels"]
            predict.need(type(count) is int and 0 <= count <= predict.WIDTH * predict.HEIGHT
                         and (box is None) == (count in (0, predict.WIDTH * predict.HEIGHT))
                         and predict.hex_digest(sample["mask_sha256"]), f"invalid mask readback: {name}")
    runtime = diagnostics[-1]
    predict.need(runtime["kind"] == "runtime" and runtime["manifest_sha256"] == manifest_sha
                 and runtime["checkpoint_bytes_sha256"] == predict.WEIGHTS_SHA256 and runtime["gpu_uuid"] == gpu
                 and runtime["versions"] == predict.VERSIONS and runtime["dtype"] == "torch.bfloat16"
                 and runtime["attention"] == "sdpa" and runtime["sdpa_backends"] == ["flash", "efficient"]
                 and runtime["video_device"] == runtime["state_device"] == "cpu"
                 and runtime["deterministic"] is True and runtime["eval"] is True
                 and runtime["image_size"] == predict.IMAGE_SIZE and runtime["parameters"] == predict.PARAMETERS
                 and runtime["clips"] == len(rows), "runtime readback differs from the declared SAM 2 evaluator")
    predict.need(0 < runtime["peak_cuda_allocated_bytes"] <= runtime["peak_cuda_reserved_bytes"]
                 <= predict.GPU_HARD_MIB * 1024**2 and runtime["peak_rss_kib"] > 0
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
    receipt = {"schema": "violet-object-motion-inference-v1", "candidate": "sam2.1-hiera-tiny",
               "status": "failed", "binding_sha256": args.binding_sha256, "timeout_seconds": TIMEOUT_NS // 10**9,
               "orientations": orientations}
    try:
        gpu = single_gpu()
        source = source_identity()
        fingerprints = source["files_sha256"]
        checkout = EXPERIMENTS.parent
        receipt.update(source=source, host_pid=os.getpid(), gpu_uuid=gpu, gpu_hard_mib=predict.GPU_HARD_MIB,
                       invoke_sha256=fingerprints[(HERE / "invoke.py").relative_to(checkout).as_posix()],
                       predictor_sha256=fingerprints[(HERE / "predict.py").relative_to(checkout).as_posix()],
                       sandbox_sha256=fingerprints[(OFFLINE.HERE / "run.py").relative_to(checkout).as_posix()])
        projection = args.projection.absolute()
        binding = predict.parse_json(verified_bytes(projection / "binding.json", args.binding_sha256, OUTPUT_LIMIT))
        manifests = binding_manifests(binding)
        projections = {mode: projection_mounts(projection / mode, sha) for mode, sha in manifests.items()}
        if binding["schema"] in HANDOFF_LANES:
            verify_handoff_chronology(projections, binding["schema"])
            receipt.update(binding_schema=binding["schema"],
                           absent_lanes=[mode for mode in HANDOFF_LANES[binding["schema"]] if mode not in manifests])
        weights, receipt["checkpoint"] = checkpoint_mounts(
            args.checkpoint_release.absolute(), args.checkpoint_release_sha256)
        runtime, environment, receipt["runtime_pins"] = runtime_mounts()
        environment["CUDA_VISIBLE_DEVICES"] = gpu
        candidate = [(HERE / "predict.py", "/candidate/predict.py")]
        command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/predict.py"]
        predictions = {}
        for mode, (mounts, rows, frames) in projections.items():
            manifest_sha = manifests[mode]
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
            orientations[mode]["prediction_sha256"] = predict.digest(raw)
        receipt["status"] = "passed"
    except (OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.SubprocessError) as error:
        receipt["error"] = str(error)
        print(f"SAM 2.1 adapter: {error}", file=sys.stderr)
    finally:
        receipt["wall_ns"] = monotonic_ns() - started
        OFFLINE.write_new(args.output / "receipt.json", predict.wire(receipt))
        print(predict.wire(receipt).decode(), end="")
    return 0 if receipt["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
