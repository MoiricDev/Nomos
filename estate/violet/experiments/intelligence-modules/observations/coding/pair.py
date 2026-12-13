"""Synchronize both isolated inference processes while sharing one CPU worker."""

from contextlib import ExitStack
from pathlib import Path
from select import select
from tempfile import TemporaryFile
from time import monotonic_ns
import json
import os
import subprocess

from model_run import OUTPUT_LIMIT, encode, file_hash, sandbox_argv, write_new


PHASES = ("untraced", "traced")


def physical_affinity():
    keys = set()
    representatives = []
    for cpu in sorted(os.sched_getaffinity(0)):
        topology = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology")
        key = tuple((topology / name).read_text().strip() for name in ("physical_package_id", "core_id"))
        if key not in keys:
            keys.add(key)
            representatives.append(cpu)
    if len(representatives) < 6:
        raise ValueError("paired coding instrumentation requires six available physical cores")
    return representatives[:3], representatives[3:6]


def terminate(child):
    if child.poll() is None:
        child.kill()
    child.communicate(timeout=10)


def start(cleanup, run, affinity):
    environment = run.environment | {"OMP_NUM_THREADS": "3", "MKL_NUM_THREADS": "3"}
    argv = sandbox_argv(run.command + ["3"], run.mounts, environment=environment, dev_null=True)
    argv[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
    cpus = ",".join(map(str, affinity))
    diagnostics = cleanup.enter_context(TemporaryFile())
    started = monotonic_ns()
    child = subprocess.Popen(["/usr/bin/taskset", "--cpu-list", cpus, *argv], env={},
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=diagnostics)
    cleanup.callback(terminate, child)
    child.stdin.write(run.data)
    child.stdin.flush()
    return child, diagnostics, started


def read_diagnostics(diagnostics):
    diagnostics.seek(0)
    return diagnostics.read(16_384).decode("utf-8", errors="replace").strip()


def release(children, phase):
    sentinel = f"ready {phase}\n".encode()
    for child, diagnostics, _ in children:
        readable, _, _ = select([child.stdout], [], [], 180)
        if not readable or child.stdout.readline(len(sentinel) + 1) != sentinel:
            raise ValueError(f"paired child failed to reach {phase} gate: {read_diagnostics(diagnostics)}")
    start = f"start {phase}\n".encode()
    for child, _, _ in children:
        child.stdin.write(start)
        child.stdin.flush()


def observed_overlap(results):
    overlap = {}
    for phase in PHASES:
        [(start_a, end_a), (start_b, end_b)] = [
            result["forward_intervals_monotonic_ns"][phase] for result in results
        ]
        span = min(end_a, end_b) - max(start_a, start_b)
        if not 0 <= start_a < end_a or not 0 <= start_b < end_b or span <= 0:
            raise ValueError(f"paired {phase} forward intervals failed to overlap")
        overlap[phase] = span
    return overlap


def compare_isolated(module, result, archive):
    path = archive / f"{module}.json"
    baseline = json.loads(path.read_bytes())
    if any(result[key] != baseline[key] for key in ("checkpoint_id", "weights_sha256", "case_sha256", "inputs")):
        raise ValueError(f"paired execution differs from isolated inputs for {module}")
    decision_key = "operator" if module == "qwen-coder-instruct" else "independent_slot_argmax"
    if result["result"][decision_key] != baseline["result"][decision_key]:
        raise ValueError(f"paired execution changed the scoped readout for {module}")
    return {"artifact": str(path), "sha256": file_hash(path),
            "exact_readout_equal": result["result"] == baseline["result"], "decision_equal": True}


def execute(prepared, archive, output, revision, record):
    isolated_receipt = archive / "isolated-01.worker.json"
    worker = json.loads(isolated_receipt.read_bytes())
    if worker["status"] != "passed" or worker["memory_peak_bytes"] > worker["effective"]["effective_ram_bytes"] // 3:
        raise ValueError("isolated worker did not establish the required memory headroom")
    affinity = physical_affinity()
    output.mkdir(mode=0o700)
    completed = []
    with ExitStack() as cleanup:
        children = [start(cleanup, run, cpus) for run, cpus in zip(prepared, affinity, strict=True)]
        for phase in PHASES:
            release(children, phase)
        for child, diagnostic, started in children:
            raw, _ = child.communicate(timeout=180)
            if child.returncode or len(raw) > OUTPUT_LIMIT:
                raise ValueError(f"paired child failed ({child.returncode}): {read_diagnostics(diagnostic)}")
            completed.append((raw, monotonic_ns() - started))
    results = [record(run, raw, elapsed, output, revision)
               for run, (raw, elapsed) in zip(prepared, completed, strict=True)]
    overlap = observed_overlap(results)
    write_new(output / "pair.json", encode({
        "source_revision": revision, "affinity_logical_cpu_ids": dict(zip((p.module for p in prepared), affinity)),
        "placement": "Three separate physical cores per child, one logical CPU per physical core",
        "intra_threads_after_model_initialization": 3,
        "overlap_ns": overlap, "isolated_worker_sha256": file_hash(isolated_receipt),
        "isolated_worker_memory_peak_bytes": worker["memory_peak_bytes"],
        "models": {p.module: {"result_sha256": r["result_sha256"],
                              "trace_sha256": file_hash(output / f"{p.module}.json"),
                              "isolated_comparison": compare_isolated(p.module, r, archive)}
                   for p, r in zip(prepared, results, strict=True)},
    }))
