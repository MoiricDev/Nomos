"""Refresh the existing GPU qualification under the ordinary Violet worker."""
from datetime import datetime, timezone
import fcntl
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

import gpu_worker as gpu


def prepare_probe(toolkit, cache, cpu):
    inputs = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "kernel.cu",
              *(path.relative_to(gpu.PROBE).as_posix() for path in sorted((gpu.PROBE / "src").glob("*.rs")))]
    nvcc = toolkit / "bin/nvcc"
    cargo_home = Path(os.getenv("CARGO_HOME", Path.home() / ".cargo"))
    rustup = shutil.which("rustup") or cargo_home / "bin/rustup"
    rust = [rustup, "run", "1.100.1"]
    compiler = subprocess.check_output([*rust, "rustc", "-vV"], cwd=gpu.PROBE, text=True, timeout=10)
    fingerprint = sha256(json.dumps(
        [compiler, gpu.digest(nvcc), *(gpu.digest(gpu.PROBE / path) for path in inputs)]
    ).encode()).hexdigest()
    stamp = cache / "probe.json"
    try:
        if json.loads(stamp.read_text()) == dict(source=fingerprint, **gpu.probe_identity()):
            return
    except (OSError, ValueError):
        pass

    with TemporaryDirectory(dir=cache) as directory:
        output = Path(directory) / "sm86.cubin"
        subprocess.run([cpu, "--", *rust, "cargo", "build", "--locked", "--offline",
                        "--manifest-path", gpu.PROBE / "Cargo.toml", "--target-dir", gpu.PROBE / "target"],
                       stdout=sys.stderr, check=True)
        subprocess.run([cpu, "--", nvcc, "-arch=sm_86", "--cubin", gpu.PROBE / "kernel.cu", "-o", output],
                       stdout=sys.stderr, check=True)
        output.replace(gpu.CUBIN)
        temporary = Path(directory) / "probe.json"
        temporary.write_text(json.dumps(dict(source=fingerprint, **gpu.probe_identity())) + "\n")
        temporary.replace(stamp)


def ensure(toolkit, archive, cpu, qualify, *, x50_inference=False):
    cache = archive / ".auto"
    cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (cache / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        policy_path = gpu.HERE / "policy.json"
        policy = json.loads(policy_path.read_text())
        info = {**gpu.hardware_identity(policy["gpu_operating_mib"]), **gpu.toolkit_identity(toolkit)}
        prepare_probe(toolkit, cache, cpu)
        info.update(gpu.probe_identity())
        record = dict(boot_id=Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
                      kernel=platform.release(), cgroup=f"/{gpu.worker_leaf().relative_to('/sys/fs/cgroup')}",
                      policy_sha256=gpu.digest(policy_path), runner_sha256=gpu.runner_digest(), gpu=info)
        key = sha256(json.dumps(gpu.gate_identity(record), sort_keys=True).encode()).hexdigest()
        attempts = cache / ("x50-inference" if x50_inference else key)
        if x50_inference:
            attempts /= key
        for path in sorted(attempts.glob("*/gate.json"), reverse=True):
            try:
                gpu.verify_gate(record, path, x50_inference=x50_inference)
                return path
            except (OSError, ValueError, KeyError, subprocess.SubprocessError):
                continue

        tag = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S-%fZ")
        out = attempts / tag
        out.mkdir(parents=True)
        print(f"Qualifying the GPU for this configuration. Evidence directory: {out}", file=sys.stderr)
        qualify(out, toolkit, x50_inference=x50_inference)
        path = out / "gate.json"
        gpu.verify_gate(record, path, x50_inference=x50_inference)
        return path
