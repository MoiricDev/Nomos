"""Run frozen V-JEPA 2 video controls in the offline sandbox."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from math import isfinite
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryFile
from time import monotonic_ns

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "visual-control"))
from launch import LIBS, PILLOW, RUNTIME, digest, sandbox_argv, write_new


MODEL_REVISION = "4aa02df83918538fc21cfaf576382fa20e489a80"
WEIGHTS_SHA256 = "35aeab96e8513d9cc60ee08c1642dd121c86452c926ce3599b3317896a320396"
TORCHVISION_SHA256 = "ae459d4509d3b837b978dc6c66106601f916b6d2cda75c137e3f5f48324ce1da"
ASSETS = ("config.json", "model.safetensors", "video_preprocessor_config.json")
MOTION_ASSET_HASHES = {
    "config.json": "9ea266370f726ba85ba03080abab9632233d0742a084f0106d90d909772e4aab",
    "video_preprocessor_config.json": "6a5687451deda1331cb4c0ba08fc440a21e285a8905522e3537004eddfca13bb",
}
DEPENDENCIES = Path("/data/violet/x29-runs/dynamics/assets/xlstm/deps")
DEPS = ("transformers", "transformers-4.57.6.dist-info", "tokenizers", "tokenizers-0.22.2.dist-info")
IDS = [f"clip-{index:02}" for index in range(4)]
MODES = ("video", "frame_7_repeated")
BYTE_LIMIT = 128 * 1024
SHA256_PATTERN = re.compile("[0-9a-f]{64}")
MOTION_SCHEDULES = {
    "ordered": tuple(range(16)),
    "reversed": tuple(reversed(range(16))),
    "interior_scrambled": (0, *reversed(range(1, 15)), 15),
}


def unique_json_object(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("duplicate JSON object field")
    return fields


def is_sha256(value):
    return isinstance(value, str) and SHA256_PATTERN.fullmatch(value) is not None


def motion_manifest(records, cohort_sha256):
    with records.open("rb") as stream:
        data = stream.read(BYTE_LIMIT + 1)
    if len(data) > BYTE_LIMIT or sha256(data).hexdigest() != cohort_sha256:
        raise ValueError("clip manifest differs from --cohort-sha256 or exceeds its size limit")
    clips = json.loads(data, object_pairs_hook=unique_json_object)
    if not isinstance(clips, list) or len(clips) not in (8, 10, 12):
        raise ValueError("motion-order trial requires 8, 10 or 12 ordered clips")
    for index, clip in enumerate(clips):
        if not isinstance(clip, dict) or set(clip) != {"id", "width", "height", "frames", "rgb_sha256"}:
            raise ValueError("clip manifest has unexpected fields")
        if (clip["id"] != f"clip-{index:02}" or type(clip["frames"]) is not int or clip["frames"] != 16
                or type(clip["width"]) is not int or not 0 < clip["width"] <= 640
                or type(clip["height"]) is not int or not 0 < clip["height"] <= 480
                or not is_sha256(clip["rgb_sha256"])):
            raise ValueError(f"invalid motion-order manifest row {index}")
    return clips


def expected_motion_operations(clips, inputs):
    operations = []
    modes = tuple(MOTION_SCHEDULES)
    for index, clip in enumerate(clips):
        frame_bytes = clip["width"] * clip["height"] * 3
        clip_bytes = frame_bytes * 16
        with (inputs / f"{clip['id']}.rgb").open("rb") as stream:
            raw = stream.read(clip_bytes + 1)
        if len(raw) != clip_bytes or sha256(raw).hexdigest() != clip["rgb_sha256"]:
            raise ValueError(f"decoded RGB bytes differ from the manifest for {clip['id']}")
        frames = memoryview(raw)
        for position in range(len(modes)):
            mode = modes[(index + position) % len(modes)]
            indices = MOTION_SCHEDULES[mode]
            reordered = sha256()
            for frame in indices:
                offset = frame * frame_bytes
                reordered.update(frames[offset:offset + frame_bytes])
            operations.append({
                "id": clip["id"],
                "mode": mode,
                "frame_indices": list(indices),
                "reordered_rgb_sha256": reordered.hexdigest(),
            })
    return operations


def validate_motion_rows(rows, clips, operations):
    if len(rows) != len(operations):
        raise ValueError("prediction count differs from the frozen motion schedule")
    source_hashes = {clip["id"]: clip["rgb_sha256"] for clip in clips}
    for row, expected in zip(rows, operations, strict=True):
        if any(row[field] != value for field, value in expected.items()):
            raise ValueError("prediction frame order or reordered RGB differs from the frozen motion schedule")
        if any(type(index) is not int for index in row["frame_indices"]):
            raise ValueError("frame indices must be integers")
        if row["source_rgb_sha256"] != source_hashes[expected["id"]]:
            raise ValueError("candidate did not read the same source clip")
        if (row["pixel_shape"] != [1, 16, 3, 256, 256] or row["feature_shape"] != [1, 2048, 1024]
                or any(not is_sha256(row[field]) for field in ("pixel_sha256", "feature_sha256", "logits_sha256"))):
            raise ValueError("invalid model tensor evidence")
        predicted = row["predicted"]
        if (not isinstance(predicted, list) or len(predicted) != 5
                or any(type(index) is not int or not 0 <= index < 174 for index in predicted)
                or len(set(predicted)) != 5):
            raise ValueError("invalid predicted class list")
        logits = row["direction_logits"]
        if (not isinstance(logits, list) or len(logits) != 2
                or any(type(value) not in (int, float) or not isfinite(value) for value in logits)):
            raise ValueError("invalid direction logits for classes [43, 45]")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--motion-order", action="store_true", help="run three frame-order conditions")
    parser.add_argument("--cohort-sha256", help="SHA-256 of the exact motion-order clips.json bytes")
    args = parser.parse_args()
    if args.motion_order != (args.cohort_sha256 is not None):
        parser.error("--motion-order and --cohort-sha256 must be used together")
    if args.motion_order and not is_sha256(args.cohort_sha256):
        parser.error("--cohort-sha256 must be 64 lowercase hexadecimal characters")
    git_revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    if git_revision != args.commit:
        raise ValueError("runner differs from immutable requested commit")
    subprocess.run(["git", "diff", "--exit-code", git_revision, "--", str(HERE)], check=True)
    records = args.inputs / "clips.json"
    if args.motion_order:
        clips = motion_manifest(records, args.cohort_sha256)
        operations = expected_motion_operations(clips, args.inputs)
        clip_ids = [clip["id"] for clip in clips]
    release_file = args.bundle / "model-manifest.json"
    release = json.loads(release_file.read_bytes())
    checkpoint = args.bundle / "model"
    hashes = {row["path"]: row["sha256"] for row in release["files"]}
    if release["revision"] != MODEL_REVISION or hashes["model.safetensors"] != WEIGHTS_SHA256:
        raise ValueError("unexpected V-JEPA 2 checkpoint identity")
    if args.motion_order and any(hashes[name] != expected for name, expected in MOTION_ASSET_HASHES.items()):
        raise ValueError("model config or video preprocessing differs from the pinned release")
    if any(digest(checkpoint / name) != hashes[name] for name in ASSETS):
        raise ValueError("checkpoint assets differ from registry")
    torchvision = args.bundle / "runtime/torchvision"
    wheel = torchvision.parent / "torchvision-0.23.0+cpu-cp312-cp312-manylinux_2_28_x86_64.whl"
    if digest(wheel) != TORCHVISION_SHA256:
        raise ValueError("torchvision wheel differs from the pinned CPU registry")
    if not args.motion_order:
        clips = json.loads(records.read_bytes())
        if [row["id"] for row in clips] != IDS:
            raise ValueError("expected four ordered validation clips")
        clip_ids = IDS
    args.output.mkdir(mode=0o700)
    mounts = [
        (RUNTIME / "python/cpython-3.12-linux-x86_64-gnu", "/runtime/python"),
        (RUNTIME / "venv/lib/python3.12/site-packages", "/runtime/packages"),
        (HERE / "predict.py", "/candidate/predict.py"),
        (records, "/input/clips.json"),
        (torchvision, "/runtime/torchvision"),
    ]
    mounts.extend((PILLOW / name, f"/runtime/pillow/{name}")
                  for name in ("PIL", "pillow.libs", "pillow-12.2.0.dist-info"))
    mounts.extend((DEPENDENCIES / name, f"/runtime/deps/{name}") for name in DEPS)
    mounts.extend((checkpoint / name, f"/checkpoint/{name}") for name in ASSETS)
    mounts.extend((args.inputs / f"{clip_id}.rgb", f"/input/{clip_id}.rgb") for clip_id in clip_ids)
    mounts.extend((Path("/usr/lib64") / name, f"/lib64/{name}") for name in LIBS)
    env = {
        "PYTHONPATH": "/runtime/deps:/runtime/torchvision:/runtime/packages:/runtime/pillow",
        "HOME": "/out",
        "HF_HOME": "/out",
        "HF_HUB_OFFLINE": "1",
        "TRANSFORMERS_OFFLINE": "1",
        "HF_HUB_DISABLE_TELEMETRY": "1",
        "PYTHONNOUSERSITE": "1",
        "TOKENIZERS_PARALLELISM": "false",
        "CUDA_VISIBLE_DEVICES": "",
        "OMP_NUM_THREADS": "4",
        "MKL_NUM_THREADS": "4",
    }
    command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/predict.py"]
    if args.motion_order:
        command.extend(["--motion-order", "--cohort-sha256", args.cohort_sha256])
    sandbox = sandbox_argv(command, mounts, environment=env, dev_null=True)
    sandbox[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
    timeout = 850 if args.motion_order else 420
    start = monotonic_ns()
    with TemporaryFile() as stdout, TemporaryFile() as stderr:
        try:
            status = subprocess.run(sandbox, env={}, stdout=stdout, stderr=stderr, timeout=timeout).returncode
        except subprocess.TimeoutExpired:
            status = 124
        except OSError as error:
            if not args.motion_order:
                raise
            status = 92
            stderr.write(f"{error}\n".encode())
        elapsed = monotonic_ns() - start
        stdout.seek(0)
        stderr.seek(0)
        output = stdout.read(BYTE_LIMIT + 1)
        diagnostic = stderr.read(BYTE_LIMIT)
    write_new(args.output / "stderr.log", diagnostic)
    write_new(args.output / "candidate.stdout", output)
    sandbox_status = status
    if len(output) > BYTE_LIMIT:
        status = 90
    malformed = None
    if status == 0 and args.motion_order:
        try:
            rows = [json.loads(line, object_pairs_hook=unique_json_object) for line in output.splitlines()]
            validate_motion_rows(rows, clips, operations)
        except (KeyError, TypeError, ValueError, OverflowError) as error:
            malformed = str(error)
            status = 91
    elif status == 0:
        try:
            rows = [json.loads(line) for line in output.splitlines()]
            seen = {(row["id"], row["mode"]) for row in rows}
            expected = {(clip["id"], mode) for clip in clips for mode in MODES}
            if seen != expected or len(rows) != len(seen):
                raise ValueError("prediction frame disagrees with the frozen clips and arms")
            hashes = {clip["id"]: clip["rgb_sha256"] for clip in clips}
            for row in rows:
                if row["source_rgb_sha256"] != hashes[row["id"]]:
                    raise ValueError("candidate did not read the same source clip")
                predicted = row["predicted"]
                if len(set(predicted)) != 5 or len(predicted) != 5 or any(type(i) is not int or not 0 <= i < 174 for i in predicted):
                    raise ValueError("invalid predicted class list")
        except (KeyError, TypeError, ValueError) as error:
            malformed = str(error)
            status = 91
    evidence = {
        "source_revision": git_revision,
        "model_revision": MODEL_REVISION,
        "weights_sha256": WEIGHTS_SHA256,
        "model_manifest_sha256": digest(release_file),
        "dataset_sha256": args.cohort_sha256 if args.motion_order else digest(records),
        "candidate_sha256": digest(HERE / "predict.py"),
        "torchvision_wheel_sha256": TORCHVISION_SHA256,
        "torch_record_sha256": digest(RUNTIME / "venv/lib/python3.12/site-packages/torch-2.8.0+cpu.dist-info/RECORD"),
        "transformers_record_sha256": digest(DEPENDENCIES / "transformers-4.57.6.dist-info/RECORD"),
        "command_wall_ns": elapsed,
        "candidate_exit": status,
        "malformed": malformed,
    }
    if args.motion_order:
        evidence.update(
            schema_version=1,
            trial="motion_order",
            status="completed" if status == 0 else "attempted_incomplete",
            cohort_sha256=args.cohort_sha256,
            direction_class_indices=[43, 45],
            expected_operations=operations,
            launcher_sha256=digest(Path(__file__)),
            model_config_sha256=MOTION_ASSET_HASHES["config.json"],
            video_preprocessor_sha256=MOTION_ASSET_HASHES["video_preprocessor_config.json"],
            sandbox_exit=sandbox_status,
            sandbox_timeout_seconds=timeout,
            candidate_stdout_sha256=sha256(output).hexdigest(),
        )
    if status == 0:
        write_new(args.output / "predictions.jsonl", output)
        evidence["prediction_sha256"] = digest(args.output / "predictions.jsonl")
    write_new(args.output / "inference.json", (json.dumps(evidence, indent=2) + "\n").encode())
    if status:
        sys.stderr.write(diagnostic.decode(errors="replace"))
    return status


if __name__ == "__main__":
    raise SystemExit(main())
