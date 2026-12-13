"""Stage and verify one bounded offline GPT-2/Mamba trace cohort."""

from argparse import ArgumentParser
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic_ns

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "experiments/public-models/rust-tune"))
from model_run import OUTPUT_LIMIT, SYSTEM_LIBS, encode, file_hash, safe_read, sandbox_argv, write_new

MANIFEST = HERE / "paired_forward.json"
BRIDGE = HERE / "paired_forward.py"
SOURCE_PATHS = (
    MANIFEST, BRIDGE, Path(__file__).resolve(),
    ROOT / "experiments/public-models/rust-tune/model_run.py",
    ROOT / "experiments/local-benchmarks/run.py",
    ROOT / "experiments/composite/proposals/python-resolved.txt",
)
ARMS = ("gpt2", "mamba-130m")
PHASES = ("no_hook", "with_hooks")


def require_hash(path, expected):
    actual = file_hash(path)
    if actual != expected:
        raise ValueError(f"unexpected SHA-256 for {path.name}: {actual}")
    return actual


def pinned_sources():
    revision = subprocess.check_output(["git", "-C", ROOT, "rev-parse", "HEAD"], text=True).strip()
    sources = {}
    for path in SOURCE_PATHS:
        relative = str(path.relative_to(ROOT))
        frozen = subprocess.check_output(["git", "-C", ROOT, "show", f"{revision}:{relative}"])
        sources[relative] = require_hash(path, sha256(frozen).hexdigest())
    return revision, sources


def core_partitions():
    available = sorted(os.sched_getaffinity(0))
    core_cpus = {}
    for cpu in available:
        topology = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology")
        siblings = (topology / "thread_siblings_list").read_text().strip()
        core_cpus.setdefault(siblings, cpu)
    cpus = list(core_cpus.values())[:6]
    if len(cpus) != 6:
        raise ValueError("paired forward requires six available physical cores")
    return [cpus[:3], cpus[3:]], {cpu: siblings for siblings, cpu in core_cpus.items() if cpu in cpus}


def intersection(results, phase):
    timings = [result["timing"][phase] for result in results]
    start = max(timing["start_ns"] for timing in timings)
    end = min(timing["end_ns"] for timing in timings)
    return {
        "start_ns": start, "end_ns": end, "overlap_ns": max(0, end - start),
        "enclosing_wall_ns": max(timing["end_ns"] for timing in timings)
        - min(timing["start_ns"] for timing in timings),
    }


def verify(results, manifest, partitions, row, releases):
    prefix = sha256(row["case"]["text"].encode()).hexdigest()
    for arm, result, cpus in zip(ARMS, results, partitions, strict=True):
        if result["bundle_id"] != arm or result["status"] != "measured":
            raise ValueError(f"checkpoint identity or exact observation parity failed: {arm}")
        if result["input"]["case_id"] != row["id"] or result["input"]["prefix_sha256"] != prefix:
            raise ValueError("worker did not observe the bound prefix")
        if result["runtime"]["logical_cpu_affinity"] != cpus:
            raise ValueError("worker CPU affinity disagrees with disjoint cohort partition")
        for package in ("torch", "transformers"):
            if result["runtime"][package] != manifest["runtime"][package]:
                raise ValueError(f"unexpected {package} version in {arm}")
        intervals = result["timing"]
        if not (intervals["loaded_monotonic_ns"] < releases["no_hook"]
                <= intervals["no_hook"]["start_ns"] < intervals["no_hook"]["end_ns"]
                < releases["with_hooks"] <= intervals["with_hooks"]["start_ns"]
                < intervals["with_hooks"]["end_ns"]):
            raise ValueError("invalid load/forward clock ordering")
        stages = result["stages"]
        for stage in stages:
            if stage["calls"] and not all(
                field["finite"]
                for field in stage["first_call"]["input"] + stage["first_call"]["output"]
            ):
                raise ValueError(f"non-finite observed tensor in {arm}/{stage['path']}")
        roots = [stage for stage in stages if stage["path"] == ""]
        if len(roots) != 1 or roots[0]["calls"] != 1:
            raise ValueError(f"no observed full forward for {arm}")
        layers = "transformer.h." if arm == "gpt2" else "backbone.layers."
        count = 12 if arm == "gpt2" else 24
        live = {stage["path"] for stage in stages if stage["calls"] == 1}
        if any(f"{layers}{index}" not in live for index in range(count)):
            raise ValueError(f"missing expected native block for {arm}")
    overlaps = {phase: intersection(results, phase) for phase in PHASES}
    if not all(window["overlap_ns"] > 0 for window in overlaps.values()):
        raise ValueError("the measured real forward intervals did not overlap")
    return overlaps


def run(args):
    revision, sources = pinned_sources()
    manifest = json.loads(MANIFEST.read_text())
    original = safe_read(args.fixture, 1024 * 1024)
    source_sha = sha256(original).hexdigest()
    if source_sha != manifest["fixture"]["file_sha256"]:
        raise ValueError("wrong fixture projection")
    row = json.loads(original.splitlines()[manifest["fixture"]["record_index"]])
    if row["id"] != manifest["fixture"]["case_id"] or row["case"]["kind"] != "article":
        raise ValueError("wrong article identity")
    python = (args.venv / "bin/python").resolve(strict=True)
    require_hash(python, manifest["runtime"]["python_binary_sha256"])
    require_hash(SOURCE_PATHS[-1], manifest["runtime"]["python_package_lock_sha256"])
    packages = (args.venv / "lib/python3.12/site-packages").resolve(strict=True)
    mounts = [
        (python, "/runtime/python/bin/python3.12"),
        (python.parent.parent / "lib", "/runtime/python/lib"),
        (packages, "/runtime/packages"),
        (BRIDGE, "/candidate/paired_forward.py"),
    ]
    for arm, source in zip(ARMS, (args.gpt2, args.mamba), strict=True):
        for name, digest in manifest["checkpoints"][arm]["checkpoint_sha256"].items():
            path = (source / name).resolve(strict=True)
            require_hash(path, digest)
            mounts.append((path, f"/checkpoints/{arm}/{name}"))
    for filename in SYSTEM_LIBS:
        library = Path("/usr/lib64") / filename
        if library.is_file():
            mounts.append((library.resolve(strict=True), f"/lib64/{filename}"))
    environment = {
        "PYTHONHOME": "/runtime/python", "PYTHONPATH": "/runtime/packages",
        "PYTHONDONTWRITEBYTECODE": "1", "PYTHONNOUSERSITE": "1", "HOME": "/out",
        "HF_HOME": "/out", "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1",
        "HF_HUB_DISABLE_TELEMETRY": "1", "OMP_NUM_THREADS": "3", "MKL_NUM_THREADS": "3",
        "OPENBLAS_NUM_THREADS": "3", "NUMEXPR_NUM_THREADS": "3",
        "TOKENIZERS_PARALLELISM": "false", "MALLOC_ARENA_MAX": "2", "CUDA_VISIBLE_DEVICES": "",
    }
    partitions, topology = core_partitions()
    child = ["/runtime/python/bin/python3.12", "-s", "/candidate/paired_forward.py"]
    child.extend(",".join(map(str, cpus)) for cpus in partitions)
    args.output.mkdir(mode=0o700)
    fixture = encode(row)
    with TemporaryDirectory() as scratch:
        projection = Path(scratch) / "prefix.json"
        write_new(projection, fixture)
        mounts.append((projection, "/fixture/prefix.json"))
        command = sandbox_argv(child, mounts, environment=environment, dev_null=True)
        command[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
        with (args.output / "sandbox.json").open("xb") as stdout, (args.output / "sandbox.stderr").open("xb") as stderr:
            start = monotonic_ns()
            status = subprocess.run(command, stdout=stdout, stderr=stderr, env={}, timeout=240).returncode
            elapsed = monotonic_ns() - start
    if status:
        raise ValueError(f"offline cohort exited {status}, see {args.output / 'sandbox.stderr'}")
    raw = safe_read(args.output / "sandbox.json", OUTPUT_LIMIT)
    evidence = json.loads(raw)
    results = evidence["results"]
    overlaps = verify(results, manifest, partitions, row, evidence["releases"])
    arms = {}
    for result in results:
        arm = result["bundle_id"]
        result.update(manifest["checkpoints"][arm], source_revision=revision,
                      fixture_file_sha256=source_sha)
        path = args.output / f"{arm}.json"
        write_new(path, encode(result))
        arms[arm] = {"path": str(path), "sha256": file_hash(path)}
    write_new(args.output / "cohort.json", encode({
        "source_revision": revision, "source_sha256": sources,
        "fixture": manifest["fixture"] | {
            "row_projection_sha256": sha256(fixture).hexdigest(),
            "prefix_sha256": results[0]["input"]["prefix_sha256"],
        },
        "status": "measured",
        "execution_boundary": "one bounded CPU service, one network-isolated sandbox, one resident process per checkpoint",
        "environment": {key: environment[key] for key in (
            "OMP_NUM_THREADS", "MKL_NUM_THREADS", "OPENBLAS_NUM_THREADS", "NUMEXPR_NUM_THREADS",
        )},
        "cpu_partitions": dict(zip(ARMS, partitions, strict=True)),
        "physical_core_logical_siblings": topology,
        "clock": "Linux CLOCK_MONOTONIC nanoseconds, barrier before each native forward",
        "releases_ns": evidence["releases"], "interval_intersections": overlaps,
        "sandbox_wall_ns_including_import_load_warmup_forwards_and_reporting": elapsed,
        "sandbox_raw_sha256": sha256(raw).hexdigest(), "arms": arms,
    }))


def main():
    parser = ArgumentParser(description=__doc__)
    for name in ("fixture", "gpt2", "mamba", "venv", "output"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    run(parser.parse_args())


if __name__ == "__main__":
    main()
