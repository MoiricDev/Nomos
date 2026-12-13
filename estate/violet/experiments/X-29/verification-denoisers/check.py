"""Verify saved DiT and JiT denoising traces without model inference."""

import argparse
import hashlib
import io
import itertools
import json
import math
from pathlib import Path
import stat
import tarfile
import zlib

import numpy as np
from PIL import Image
import torch


REVISION = "7d79c6cf4dc7bd1285fbe5ec6ec0a03441b3e282"
REPAIR_REVISION = "b9c3b77ba260454599e96aedf2463f5e5ee2a849"
REPAIRED_RUN = "5de2fc3728724bd1ebcb65f1325b61789677aa2c167f2aa2e6f26dd3275fbbb0"
COMPILER_REVISION = "9c89dcd70abab6b29ccab7dd76df62081ad04543"
COMPILER_RUN = "f598b5ac41e10e31cfc65f2cc663c0c7374001002249ede5952fc6d13f9573bf"
LAUNCHES = {
    "prepare": ("prepare-resume.worker.json", REVISION),
    "dit": ("dit-resume.worker.json", REVISION),
    "jit": ("jit-compiler.worker.json", COMPILER_REVISION),
}
STUDY_FILES = {
    "protocol.md": "436a2b4f82ae4c9f060445ce57ca11e0a101ccb36c52c706b5b0adcc5a525f9c",
    "assets.json": "c243a92c738a13bf9558b42bfe60c79d9a1e17ab4afb782d2e787015b67cfa8d",
    "run": "15741246c3072bbf0a921adfe59a960a14c269bbb6f74c075223703a6b605bcc",
    "forward.py": "c2ea41ba7c8d03abb852cb97e6a4ef0368a3f22608a4479c6f3819df6b8a3be8",
    "prepare.py": "8967bf621b591c190e7272d0ed55d1444a223edbe71393b93ccce85127f67a07",
    "score.py": "f18914002a9f58b84b91b71c65c12ed9e0134fb647731356482ba494d1050fa8",
    "stage_jit.py": "51a6ad83c2bd5bf37bb3211eba44080c54c7ca85946649dd1a17c5da862f9c93",
}
JIT_SHA256 = "4ebcf24698748548d13bef1b4c3b26c72c6ec2bc633002b3f558697920cb2695"
JIT_SIZE = 1576057392
JIT_CRC32 = 2764280061
JIT_SOURCES = {
    "model_jit.py": "0293a23c01312317701c96704b85e7fe00b15d9261aa845731ea434103fd7563",
    "util/model_util.py": "f4f35cc86a41b374d9e3654c8a2cddc12fbb11d41a28d24f05cf667c008b912e",
}
SHAPES = {"dit": (8, 4, 32, 32), "jit": (8, 3, 256, 256)}
ARMS = ("correct", "wrong", "null", "simple")
SCORE_TOLERANCE = 1e-12


def digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def read_json(path):
    return json.loads(path.read_text())


def verify_assets(archive, study):
    for name, expected in STUDY_FILES.items():
        if name != "run":
            assert digest(study / name) == expected, name
    compiled = (study / "run").read_bytes()
    assert hashlib.sha256(compiled).hexdigest() == COMPILER_RUN
    compiler_environment = (
        b"--setenv PATH /usr/bin\n"
        b"               --ro-bind /etc/alternatives/ld /etc/alternatives/ld\n"
        b"               --setenv TORCHINDUCTOR_COMPILE_THREADS 1\n"
        b"               "
    )
    assert compiled.count(compiler_environment) == 1
    repaired = compiled.replace(compiler_environment, b"")
    cache_user = b"--setenv USER violet-worker "
    assert hashlib.sha256(repaired).hexdigest() == REPAIRED_RUN
    assert repaired.count(cache_user) == 1
    unchanged = repaired.replace(cache_user, b"")
    assert hashlib.sha256(unchanged).hexdigest() == STUDY_FILES["run"]
    asset_hashes = {}
    for asset in read_json(study / "assets.json"):
        path = archive / "assets" / asset["path"]
        assert path.stat().st_size == asset["bytes"], asset["path"]
        actual = digest(path)
        assert actual == asset["sha256"], asset["path"]
        asset_hashes[asset["path"]] = actual

    checkpoint = archive / "assets/jit-b-16.pth"
    assert checkpoint.stat().st_size == JIT_SIZE
    sha256, crc = hashlib.sha256(), 0
    with checkpoint.open("rb") as data:
        while chunk := data.read(4 * 1024 * 1024):
            sha256.update(chunk)
            crc = zlib.crc32(chunk, crc)
    assert sha256.hexdigest() == JIT_SHA256 and crc == JIT_CRC32
    asset_hashes["jit-b-16.pth"] = sha256.hexdigest()

    cpu_modules = {}
    for name, expected in JIT_SOURCES.items():
        original = (archive / "src" / name).read_bytes()
        adapted = (archive / "src_cpu" / name).read_bytes()
        assert hashlib.sha256(original).hexdigest() == expected, name
        if name == "model_jit.py":
            needle = b"dtype=query.dtype).cuda()"
            replacement = b"dtype=query.dtype, device=query.device)"
            changed_allocations = 1
        else:
            needle, replacement = b".cuda()", b""
            changed_allocations = 4
        assert original.count(needle) == changed_allocations, name
        assert adapted == original.replace(needle, replacement), name
        cpu_modules[name] = {
            "original_sha256": expected,
            "cpu_sha256": hashlib.sha256(adapted).hexdigest(),
            "changed_allocations": changed_allocations,
        }
    return {"sha256": asset_hashes, "jit_crc32": crc, "jit_modules": cpu_modules}


def freeze_snapshot(files):
    checksums = {}
    for path in files:
        mode = path.stat().st_mode
        assert stat.S_ISREG(mode) and not mode & 0o222, f"not frozen: {path}"
        checksums[path] = digest(path)
    return checksums


def terminal(archive, kind):
    filename, revision = LAUNCHES[kind]
    path = archive / filename
    receipt = read_json(path)
    assert receipt["status"] == "passed" and receipt["finished_at"], kind
    assert receipt["worker_exit"] == receipt["service_exit"] == 0, kind
    assert receipt["source_revision"] == revision, kind
    command = receipt["command"]
    assert any(command_part.endswith("image-diffusion/run") for command_part in command), kind
    assert command[-1] == kind, kind
    return {
        "sha256": digest(path),
        "source_revision": receipt["source_revision"],
        "worker_seconds": receipt["elapsed_seconds"],
        "peak_bytes": receipt["memory_peak_bytes"],
    }


def verify_jit_startup_failures(archive):
    attempts = {
        "resume": (REVISION, "getpass.getuser()", "jit-attempt1-import"),
        "repair": (REPAIR_REVISION, "cannot execute ‘cc1plus’", "jit-attempt2-compiler"),
    }
    reports = {}
    for attempt, (revision, reason, empty_output) in attempts.items():
        receipt_path = archive / f"jit-{attempt}.worker.json"
        failure = read_json(receipt_path)
        assert failure["status"] == "failed" and failure["finished_at"], attempt
        assert failure["worker_exit"] == failure["service_exit"] == 1, attempt
        assert failure["source_revision"] == revision and failure["command"][-1] == "jit", attempt
        log = archive / f"jit-{attempt}.log"
        assert reason in log.read_text(), attempt
        assert not any((archive / "results" / empty_output).iterdir()), attempt
        reports[attempt] = {"receipt_sha256": digest(receipt_path), "log_sha256": digest(log)}
    return reports

def verify_selection(archive):
    labels = read_json(archive / "inputs/labels.json")
    annotated = read_json(archive / "targets/records.json")
    class_ids = {
        synset: int(key)
        for key, (synset, _) in read_json(archive / "assets/imagenet_class_index.json").items()
    }
    winners = {}
    with tarfile.open(archive / "assets/imagenette2-320.tgz", mode="r|gz") as source:
        for member in source:
            fields = member.name.split("/")
            if len(fields) != 4 or fields[1] != "val" or not member.isfile():
                continue
            _, _, synset, filename = fields
            if not filename.lower().endswith(".jpeg"):
                continue
            if synset not in winners or member.name < winners[synset][0]:
                with source.extractfile(member) as image:
                    winners[synset] = (member.name, image.read())
    assert len(winners) == 10
    chosen = sorted(winners)[:8]
    samples = []
    for synset, row, label in zip(chosen, annotated, labels, strict=True):
        path, encoded = winners[synset]
        assert label == row["class"] == class_ids[synset]
        assert path == row["path"] and hashlib.sha256(encoded).hexdigest() == row["sha256"]
        samples.append(encoded)
    return labels, samples


def fp32_array(path, kind):
    value = np.load(path, allow_pickle=False)
    assert isinstance(value, np.ndarray) and value.shape == SHAPES[kind], path
    assert value.dtype == np.float32 and np.isfinite(value).all(), path
    return value


def verify_inputs(visible, target, samples):
    for ordinal, encoded in enumerate(samples):
        seed = 2900 + ordinal
        generator = torch.Generator(device="cpu").manual_seed(seed)
        expected_noise = torch.randn(SHAPES["dit"][1:], generator=generator)
        assert np.array_equal(expected_noise.numpy(), target["dit"][ordinal]), seed

        with Image.open(io.BytesIO(encoded)) as jpeg:
            rgb = jpeg.convert("RGB")
            dimensions = tuple(round(256 * (side / min(rgb.size))) for side in rgb.size)
            enlarged = rgb.resize(dimensions, resample=Image.Resampling.BICUBIC)
            left = (enlarged.width - 256) // 2
            top = (enlarged.height - 256) // 2
            pixels = np.asarray(enlarged.crop((left, top, left + 256, top + 256)))
        clean = np.moveaxis(pixels, 2, 0).astype(np.float32) / np.float32(127.5) - np.float32(1)
        np.testing.assert_allclose(clean, target["jit"][ordinal], atol=2e-7, rtol=0)
        generator.manual_seed(seed)
        independent_noise = torch.randn(SHAPES["jit"][1:], generator=generator).numpy()
        corrupted = (target["jit"][ordinal] + independent_noise) * np.float32(0.5)
        assert np.array_equal(corrupted, visible["jit"][ordinal]), seed


def mse(prediction, target):
    pairs = zip(prediction.ravel().tolist(), target.ravel().tolist(), strict=True)
    return math.fsum((left - right) ** 2 for left, right in pairs) / target.size


def score_lane(archive, kind, visible, target, pinned):
    output = archive / "results" / kind
    published = read_json(output / "score.json")
    assert published["development_images"] == 8
    assert set(published["arms"]) == set(ARMS)
    observed = {}
    for arm in ARMS:
        path = output / f"{arm}.npy"
        original = published["arms"][arm]
        if arm == "simple":
            predicted = np.zeros_like(target) if kind == "dit" else visible
        else:
            predicted = fp32_array(path, kind)
            assert original["sha256"] == pinned[path], f"prediction hash mismatch: {kind}/{arm}"
        errors = [mse(pred, truth) for pred, truth in zip(predicted, target, strict=True)]
        average = math.fsum(errors) / len(errors)
        deltas = [abs(left - right) for left, right in zip(errors, original["image_mse"], strict=True)]
        maximum_error = max(*deltas, abs(average - original["mean"]))
        assert maximum_error <= SCORE_TOLERANCE, (kind, arm, maximum_error)
        observed[arm] = {"mean": average, "image_mse": errors, "max_score_delta": maximum_error}

    pairs = {}
    for left, right in itertools.combinations(ARMS, 2):
        comparison = tuple(zip(observed[left]["image_mse"], observed[right]["image_mse"], strict=True))
        lower = sum(a < b for a, b in comparison)
        higher = sum(a > b for a, b in comparison)
        expected = published["arms"]
        original = tuple(zip(expected[left]["image_mse"], expected[right]["image_mse"], strict=True))
        assert (lower, higher) == (sum(a < b for a, b in original), sum(a > b for a, b in original))
        pairs[f"{left}/{right}"] = {"left_lower": lower, "equal": 8 - lower - higher, "right_lower": higher}

    recorded = read_json(output / "run.json")
    assert len(recorded["forward_seconds"]) == 24
    assert recorded["parameters"] > 0 and recorded["load_seconds"] > 0
    assert all(math.isfinite(value) and value > 0 for value in recorded["forward_seconds"])
    return {"arms": observed, "paired": pairs, "native_run": recorded}


def run(archive, study):
    torch.set_num_threads(1)
    torch.set_num_interop_threads(1)
    receipts = {kind: terminal(archive, kind) for kind in LAUNCHES}
    startup_failures = verify_jit_startup_failures(archive)
    inputs = [archive / "inputs" / name for name in ("labels.json", "dit.npy", "jit.npy")]
    targets = [archive / "targets" / name for name in ("records.json", "dit.npy", "jit.npy")]
    results = [
        archive / "results" / kind / name
        for kind in SHAPES
        for name in ("correct.npy", "wrong.npy", "null.npy", "run.json", "score.json")
    ]
    frozen = freeze_snapshot(inputs + targets + results)
    assets = verify_assets(archive, study)
    labels, samples = verify_selection(archive)

    visible = {kind: fp32_array(archive / "inputs" / f"{kind}.npy", kind) for kind in SHAPES}
    target = {kind: fp32_array(archive / "targets" / f"{kind}.npy", kind) for kind in SHAPES}
    verify_inputs(visible, target, samples)
    score = {
        kind: score_lane(archive, kind, visible[kind], target[kind], frozen)
        for kind in SHAPES
    }
    assert freeze_snapshot(frozen) == frozen
    assert {kind: terminal(archive, kind) for kind in receipts} == receipts
    return {
        "assets": assets,
        "source": {
            **STUDY_FILES,
            "run_with_cache_user": REPAIRED_RUN,
            "run_with_compiler_environment": COMPILER_RUN,
        },
        "terminal": receipts,
        "jit_startup_failures": startup_failures,
        "frozen_files": {str(path.relative_to(archive)): sha256 for path, sha256 in frozen.items()},
        "labels": {"correct": labels, "wrong": labels[1:] + labels[:1], "null": [1000] * 8},
        "checked_rows": 8,
        "verified": score,
        "rng_and_pixel_custody": {
            "dit_target_seed": 8,
            "jit_target_decoded_crop": 8,
            "jit_input_seeded_corruption": 8,
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("study", type=Path)
    args = parser.parse_args()
    print(json.dumps(run(args.archive, args.study), indent=2, sort_keys=True, allow_nan=False))


if __name__ == "__main__":
    main()
