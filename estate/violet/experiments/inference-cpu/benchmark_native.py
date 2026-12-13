#!/usr/bin/env python3
"""Compare loaded NCM CPU configurations with the existing offline adapter."""

import argparse
from hashlib import file_digest
import json
import os
from pathlib import Path
import resource
import subprocess
import sys
from time import perf_counter, process_time
from unittest.mock import patch


SUDOKU_INPUT_SHA256 = "221296200a00e77deaac3c44de8b333b59734b47f87e6b26715876804936d688"
SUDOKU_WEIGHTS_SHA256 = {
    "config.yaml": "68d74fe310e909ca1892338258a2d7143293e685ec1c4747265d9134013d1605",
    "generator.pt": "1cefebcd1eae0e210b7e991fdce0e86964d0e897e94a3b432d1008ab92d9926e",
    "tokenizer.pt": "3f9c87e99fd49900929cd650181f55bf00530280416992b11ddc4ea869b39d68",
}
SUDOKU_PLAN = (
    ("width", 4, (0, 1, 2, 3), ((1, 4, 16), (4, 16, 1), (16, 1, 4))),
    ("incumbent", None, None, ((16,),) * 3),
    ("physical2", 2, (0, 1), ((16,),) * 3),
    ("smt12", 12, tuple(range(12)), ((16,),) * 3),
    ("physical6", 6, tuple(range(6)), ((16,),) * 3),
    ("width-repeat", 4, (0, 1, 2, 3), ((16, 1), (1, 16), (16, 1))),
)


def sha256(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def write_json(path, data):
    with path.open("x", encoding="utf-8") as stream:
        json.dump(data, stream, indent=2)
        stream.write("\n")


def usage():
    return {
        "wall_seconds": perf_counter(),
        "cpu_seconds": process_time(),
    }


def elapsed(start):
    now = usage()
    return {key: now[key] - value for key, value in start.items()}


def measure():
    start = usage()
    sys.path.insert(0, "/app")
    from predict import add_model_arguments, load_model, read_cases, validate_model_arguments, write_jsonl

    parser = argparse.ArgumentParser(description=__doc__)
    add_model_arguments(parser)
    parser.add_argument("--passes", type=json.loads, required=True)
    args = parser.parse_args(sys.argv[2:])
    validate_model_arguments(parser, args)

    cases = read_cases(args.cases, args.model)
    loading = usage()
    model = load_model(args)
    loaded = elapsed(loading)
    loaded_since_entry = elapsed(start)
    import torch

    output = Path("/outputs")
    dispatch_widths = []
    native_generate = model.generate

    def generate(prefixes, level0=None):
        dispatch_widths.append(len(prefixes))
        return native_generate(prefixes, level0)

    passes = []
    with patch.object(model, "generate", generate):
        for phase, round_number, width in args.passes:
            dispatch_widths.clear()
            started = usage()
            predictions, trace = model.predict(args.model, cases, width)
            timing = elapsed(started)
            label = f"{len(passes):02d}-b{width}"
            predictions_name = f"predictions-{label}.jsonl"
            trace_name = f"trace-{label}.jsonl"
            write_jsonl(output / predictions_name, predictions)
            write_jsonl(output / trace_name, trace)
            passes.append({
                "label": label,
                "phase": phase,
                "round": round_number,
                "batch_width": width,
                "dispatch_widths": list(dispatch_widths),
                "cases": len(cases),
                **timing,
                "cases_per_second": len(cases) / timing["wall_seconds"],
                "core_equivalents": timing["cpu_seconds"] / timing["wall_seconds"],
                "peak_rss_bytes_to_date": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * 1024,
                "predictions": predictions_name,
                "predictions_sha256": sha256(output / predictions_name),
                "trace": trace_name,
                "trace_sha256": sha256(output / trace_name),
            })
    write_json(output / "timings.json", {
        "model": args.model,
        "model_load": loaded,
        "ready_since_script_entry": loaded_since_entry,
        "first_panel_since_script_entry_seconds": loaded_since_entry["wall_seconds"] + passes[0]["wall_seconds"],
        "peak_rss_bytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * 1024,
        "affinity": sorted(os.sched_getaffinity(0)),
        "torch_version": torch.__version__,
        "torch_threads": torch.get_num_threads(),
        "torch_interop_threads": torch.get_num_interop_threads(),
        "torch_parallel_info": torch.__config__.parallel_info(),
        "passes": passes,
    })


def cpu_topology():
    topology = {}
    for cpu in sorted(os.sched_getaffinity(0)):
        directory = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology")
        topology[cpu] = {name: (directory / name).read_text().strip()
                         for name in ("physical_package_id", "core_id", "thread_siblings_list")}
    return topology


def physical_core(topology, cpu):
    entry = topology[cpu]
    return entry["physical_package_id"], entry["core_id"]


def validate_topology(topology):
    logical = set(range(12))
    if not logical <= topology.keys():
        raise ValueError(f"Expected logical CPUs 0–11 available, received {list(topology)}")
    physical = {physical_core(topology, cpu) for cpu in range(6)}
    siblings = {physical_core(topology, cpu) for cpu in range(6, 12)}
    if len(physical) != 6 or physical != siblings:
        raise ValueError("Expected CPUs 0–5 on six physical cores and CPUs 6–11 as their SMT siblings")


def schedule(rounds):
    return ([("warmup", 0, width) for width in rounds[0]]
            + [("measured", number, width) for number, widths in enumerate(rounds, 1) for width in widths])


def run():
    root = Path(__file__).resolve().parents[2]
    sys.path.insert(0, str(root / "experiments/intelligence-modules/ncm"))
    from sandbox import DEFAULT_REGISTRY, DEFAULT_RUNTIME, PUBLIC_REVISION, WEIGHTS, isolated_command

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cases", type=Path)
    parser.add_argument("output_root", type=Path)
    parser.add_argument("--protocol", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True, help="Independent predictions and trace directory")
    parser.add_argument("--worker-receipt", type=Path, required=True)
    args = parser.parse_args()
    if sha256(args.cases) != SUDOKU_INPUT_SHA256:
        parser.error("expected the preregistered public Sudoku panel")
    args.output_root.mkdir(mode=0o700, exist_ok=True)
    args.mode, args.model, args.timeout = "adapter", "sudoku", 180
    args.registry, args.runtime = DEFAULT_REGISTRY, DEFAULT_RUNTIME
    identifier, directory = WEIGHTS[args.model]
    weights = args.registry / "baselines" / identifier / PUBLIC_REVISION / directory
    for name, digest in SUDOKU_WEIGHTS_SHA256.items():
        if sha256(weights / name) != digest:
            raise ValueError(f"{weights / name}: checkpoint digest differs from protocol")
    topology = cpu_topology()
    validate_topology(topology)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    index = {
        "input": str(args.cases.resolve()),
        "input_sha256": sha256(args.cases),
        "weights_sha256": SUDOKU_WEIGHTS_SHA256,
        "source_revision": revision,
        "protocol": str(args.protocol.resolve()),
        "protocol_sha256": sha256(args.protocol),
        "worker_receipt": str(args.worker_receipt.resolve()),
        "topology": topology,
        "arms": [{
            "name": "historical-width16",
            "predictions": str((args.reference / "predictions.jsonl").resolve()),
            "trace": str((args.reference / "trace.jsonl").resolve()),
        }],
        "launches": [],
    }
    for label, args.threads, affinity, rounds in SUDOKU_PLAN:
        print(f"Sudoku {label}", flush=True)
        args.output_directory = args.output_root / f"sudoku-{label}"
        settings = ["--passes", json.dumps(schedule(rounds), separators=(",", ":"))]
        command = isolated_command(args, measurement=(Path(__file__).resolve(), settings))
        if affinity is not None:
            command = ["/usr/bin/taskset", "--cpu-list", ",".join(map(str, affinity)), *command]
        started = perf_counter()
        subprocess.run(command, env={}, stdin=subprocess.DEVNULL, check=True)
        wall = perf_counter() - started
        timings_path = args.output_directory / "timings.json"
        timings = json.loads(timings_path.read_text())
        if timings["affinity"] != list(affinity or topology.keys()) or timings["torch_threads"] != (args.threads or 4):
            raise ValueError(f"{label}: execution affinity or intra-op threads differ from plan")
        index["launches"].append({
            "name": label,
            "process_wall_seconds": wall,
            "timings": str(timings_path.resolve()),
            "timings_sha256": sha256(timings_path),
        })
        for panel in timings["passes"]:
            index["arms"].append({
                "name": f"{label}-{panel['label']}-{panel['phase']}",
                "predictions": str((args.output_directory / panel["predictions"]).resolve()),
                "trace": str((args.output_directory / panel["trace"]).resolve()),
            })
    write_json(args.output_root / "sudoku-native.json", index)


if __name__ == "__main__":
    if sys.argv[1:2] == ["measure"]:
        measure()
    else:
        run()
