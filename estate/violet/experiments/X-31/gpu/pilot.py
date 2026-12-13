#!/usr/bin/env python3
"""Run the fixed NOAA development vision trial with the sealed local input profile."""

from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from time import monotonic

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "X-30" / "media"))
import inference
from media import digest, read_json, seal, wire

ARCHIVE = Path("/data/violet/x31-runs/gpu")
DATA = ARCHIVE / "noaa-development"
CUDA = Path.home() / ".cache/violet/x31-gpu-cu126"
INPUT_SHA256 = "3cfba7159ea60a845014ccbc4eaef80d92d1cf83c4be1011eb46fc8dee383cdb"
DRIVERS = ("libcuda.so.1", "libnvidia-ptxjitcompiler.so.1", "libnvidia-nvvm.so.4")
DEVICES = ("/dev/nvidia0", "/dev/nvidiactl", "/dev/nvidia-uvm")


def tree_sha256(directory):
    rows = []
    for path in sorted(directory.rglob("*")):
        name = path.relative_to(directory).as_posix()
        if path.is_symlink():
            rows.append([name, "link", os.readlink(path)])
        elif path.is_file():
            rows.append([name, "file", digest(path)])
        elif path.is_dir():
            rows.append([name, "directory"])
        else:
            raise ValueError(f"unsupported runtime entry {name}")
    return sha256(wire(rows)).hexdigest()


def mounts_for(mode):
    mounts, environment, checkpoint = inference.profile("vision")
    mounts.extend((Path("/usr/lib64") / library, f"/lib64/{library}")
                  for library in inference.OFFLINE.RUNTIME_LIBS)
    if mode == "cuda":
        mounts.extend((Path("/usr/lib64") / library, f"/lib64/{library}") for library in DRIVERS)
        mounts.append((CUDA / "site-packages", "/runtime/cuda"))
        environment["PYTHONPATH"] = "/runtime/cuda:" + environment["PYTHONPATH"]
        environment["LD_LIBRARY_PATH"] = "/lib64"
    return dict((target, source) for source, target in mounts), environment, checkpoint


def fingerprints(mounts):
    return {target: tree_sha256(source) if source.is_dir() else digest(source)
            for target, source in sorted(mounts.items())}


def input_rows():
    file = DATA / "provenance.json"
    if digest(file) != INPUT_SHA256:
        raise ValueError("NOAA development provenance differs from the frozen registration")
    rows = read_json(file)["rows"]
    expected = [f"w{i:04d}" for i in range(8)]
    if [row["id"] for row in rows] != expected:
        raise ValueError("unexpected development window roster")
    result, mounts = [], []
    for row in rows:
        name = row["id"]
        path = DATA / "contact" / f"{name}.png"
        if path.is_symlink() or digest(path) != row["sha256"] or row["prompt"] != inference.VISION_PROMPT:
            raise ValueError(f"unexpected development input or vision prompt for {name}")
        mount = f"/inputs/{name}.png"
        mounts.append((path, mount))
        result.append({"id": name, "file": mount, "sha256": row["sha256"], "prompt": row["prompt"]})
    return result, mounts


def profile(mode):
    mounts, environment, checkpoint = mounts_for(mode)
    values = {"mounts_sha256": fingerprints(mounts), "checkpoint": checkpoint}
    if mode == "cuda":
        values["installed_manifest_sha256"] = digest(CUDA / "installed.json")
    return mounts, environment, values


def freeze():
    input_rows()
    cpu = profile("cpu")[2]
    cuda = profile("cuda")[2]
    return {"study": "X-31", "input_sha256": INPUT_SHA256, "cpu": cpu, "cuda": cuda}


def run(mode):
    started = monotonic()
    pins = read_json(HERE / "pilot.json")
    if pins.get("study") != "X-31" or pins.get("input_sha256") != INPUT_SHA256:
        raise ValueError("unexpected pilot manifest scope")
    mounts, environment, actual = profile(mode)
    if actual != pins[mode]:
        raise ValueError(f"{mode} sandbox content differs from the reviewed pilot manifest")
    rows, visuals = input_rows()
    gpu = mode == "cuda"
    if gpu:
        uuid = os.environ.get("VIOLET_GPU_UUID", "")
        if not re.fullmatch(r"GPU-[0-9a-fA-F-]{36}", uuid) or os.environ.get("VIOLET_GPU_HARD_MIB") != "3584":
            raise ValueError("CUDA pilot requires the qualified workstation GPU worker")
        environment["CUDA_VISIBLE_DEVICES"] = uuid
        output = ARCHIVE / "vision-cuda-pilot-01"
    else:
        output = Path(os.environ["VIOLET_X30_ARTIFACTS"]) / "vision-cpu-pilot"
    output.mkdir(mode=0o700)
    files = [(source, target) for target, source in mounts.items()
             if target.removeprefix("/lib64/") not in inference.OFFLINE.RUNTIME_LIBS]
    files += [(HERE / "vision.py", "/candidate/vision.py")]
    outcomes = []
    configurations = [("eager", 1)]
    if gpu:
        configurations.extend([("eager", 2), ("eager", 4), ("split", 2), ("split", 4)])
    for method, batch in configurations:
        for offset in range(0, len(rows), 4):
            request = rows[offset:offset + 4]
            command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/vision.py", mode, str(batch)]
            if method == "split":
                command.append("--split-vision")
            argv = inference.OFFLINE.sandbox_argv(command, files + visuals[offset:offset + 4],
                                                   environment=inference.ENV | environment, dev_null=True)
            devices = ["--dev-bind", "/dev/urandom", "/dev/urandom", "--proc", "/proc"]
            for device in DEVICES if gpu else ():
                devices.extend(["--dev-bind", device, device])
            argv[1:1] = devices
            stdout = output / f"{method}-{batch}-group-{offset}.jsonl"
            stderr = output / f"{method}-{batch}-group-{offset}.stderr"
            group_start = monotonic()
            with stdout.open("xb") as out, stderr.open("xb") as err:
                try:
                    code = subprocess.run(argv, input=wire(request), env={}, stdout=out, stderr=err,
                                          timeout=360, check=False).returncode
                except subprocess.TimeoutExpired:
                    code = 124
            seconds = monotonic() - group_start
            if code == 0:
                predictions = [json.loads(line) for line in stdout.read_bytes().splitlines()]
                inference.check_prediction(request, predictions, "vision")
                if any(not isinstance(row["generated_token_ids"], list) for row in predictions):
                    raise ValueError("pilot output lacks generated token identities")
            outcomes.append({"method": method, "batch": batch, "offset": offset, "exit": code, "seconds": seconds,
                             "rows": len(request), "stdout_sha256": digest(stdout), "stderr_sha256": digest(stderr)})
    receipt = {"mode": mode, "input_sha256": INPUT_SHA256, "manifest_sha256": digest(HERE / "pilot.json"),
               "candidate_sha256": digest(HERE / "vision.py"), "groups": outcomes,
               "whole_pilot_seconds": monotonic() - started}
    seal(output / "receipt.json", wire(receipt))
    print(json.dumps({"mode": mode, "completed_groups": sum(row["exit"] == 0 for row in outcomes),
                      "groups": len(outcomes), "receipt_sha256": digest(output / "receipt.json")}))
    return int(not any(row["exit"] == 0 for row in outcomes) or (not gpu and any(row["exit"] for row in outcomes)))


if __name__ == "__main__":
    os.umask(0o077)
    if sys.argv[1:] == ["freeze"]:
        print(json.dumps(freeze(), indent=2))
    elif sys.argv[1:] in (["cpu"], ["cuda"]):
        sys.exit(run(sys.argv[1]))
    else:
        sys.exit("usage: pilot.py cpu|cuda|freeze")
