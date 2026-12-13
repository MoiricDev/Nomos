#!/usr/bin/env python3
"""Check paired NOAA vision outputs and report measured CUDA benefit."""

from collections import defaultdict
from hashlib import file_digest
import json
from pathlib import Path

ROOT = Path("/data/violet/x31-runs")
GPU = ROOT / "gpu"
CPU = ROOT / "attempts/x31-gpu-cpu-pilot-01"
REFERENCE = GPU / "noaa-development/reference/vision-predictions.jsonl"
REFERENCE_SHA256 = "648475bd4af7ef81c301b5a7273d2356b49b86f8eb648e321717f1b694761136"


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def read(path):
    return json.loads(path.read_bytes())


def read_lines(path):
    return [json.loads(line) for line in path.read_bytes().splitlines()]


def load(directory, receipt):
    groups = defaultdict(list)
    for group in receipt["groups"]:
        key = (group["method"], group["batch"])
        stem = f"{key[0]}-{key[1]}-group-{group['offset']}"
        prediction = directory / (stem + ".jsonl")
        if digest(prediction) != group["stdout_sha256"] or digest(directory / (stem + ".stderr")) != group["stderr_sha256"]:
            raise ValueError(f"prediction output differs from receipt for {stem}")
        groups[key].append((group, read_lines(prediction) if group["exit"] == 0 else []))
    return groups


def summarize(groups):
    if [group["offset"] for group, _ in groups] != [0, 4]:
        raise ValueError("expected the two frozen four-sheet groups in order")
    rows = [row for _, predictions in groups for row in predictions]
    timing = [predictions[0]["timing"] for _, predictions in groups if predictions]
    if len(rows) == 8 and [row["id"] for row in rows] != [f"w{i:04d}" for i in range(8)]:
        raise ValueError("completed output reordered the admitted sheets")
    values = {"delivered": len(rows), "exit_codes": [group["exit"] for group, _ in groups],
              "whole_process_seconds": sum(group["seconds"] for group, _ in groups),
              "cold_load_and_inference_seconds": sum(t["model_load_ns"] + t["cold"]["wall_ns"] for t in timing) / 1e9,
              "warm_inference_seconds": sum(t["warm"]["wall_ns"] for t in timing) / 1e9}
    if rows and "peak_cuda_allocated_bytes" in rows[0]["memory"]:
        values.update({key: max(row["memory"][key] for row in rows) for key in
                       ("peak_cuda_allocated_bytes", "peak_cuda_reserved_bytes")})
    return rows, values


def main():
    cpu = CPU / "evidence/vision-cpu-pilot"
    cuda = GPU / "vision-cuda-pilot-01"
    cpu_worker = read(CPU / "worker.json")
    cuda_worker = read(GPU / "vision-cuda-pilot-01.worker.json")
    gpu = cuda_worker["gpu"]
    if (cpu_worker["status"] != "passed" or cuda_worker["status"] != "passed"
            or cpu_worker["cpu_placement"]["effective_cpus"] != cuda_worker["cpu_placement"]["effective_cpus"]
            or gpu["initial_bytes"] != 0 or gpu["final_bytes"] != 0
            or not 0 < gpu["sampled_peak_bytes"] <= gpu["hard_bytes"]):
        raise ValueError("worker evidence does not qualify a paired comparison")
    terminal = read(CPU / "terminal.json")
    for path in cpu.iterdir():
        if digest(path) != terminal["files"][str(path.relative_to(CPU))]["sha256"]:
            raise ValueError("CPU output differs from its closed attempt")
    cpu_receipt = read(cpu / "receipt.json")
    gpu_receipt = read(cuda / "receipt.json")
    for key in ("input_sha256", "manifest_sha256", "candidate_sha256"):
        if cpu_receipt[key] != gpu_receipt[key]:
            raise ValueError(f"paired trial uses different {key}")
    rows, cpu_values = summarize(load(cpu, cpu_receipt)[("eager", 1)])
    if digest(REFERENCE) != REFERENCE_SHA256:
        raise ValueError("CPU reference predictions differ from their frozen digest")
    original = {row["id"]: row for row in read_lines(REFERENCE)}
    fields = ("id", "input_sha256", "prompt_sha256", "text")
    identity = lambda row, keys: tuple(row[k] for k in keys)
    if len(rows) != 8 or any(identity(row, fields) != identity(original[row["id"]], fields) for row in rows):
        raise ValueError("paired CPU run did not reproduce the original decoded text and inputs")
    fields += ("generated_token_ids",)
    expected = [identity(row, fields) for row in rows]
    results = []
    for (method, batch), groups in load(cuda, gpu_receipt).items():
        device_rows, values = summarize(groups)
        values.update(method=method, batch=batch, exact_equal=[identity(row, fields) for row in device_rows] == expected)
        values["measured_speedup"] = (cpu_values["whole_process_seconds"] / values["whole_process_seconds"]
                                      if len(device_rows) == 8 else None)
        values["qualified_speedup"] = bool(values["exact_equal"] and values["measured_speedup"] > 1)
        results.append(values)
    print(json.dumps({"scope": "first eight NOAA development windows", "cpu": cpu_values,
                      "cuda": results, "sampled_gpu_peak_bytes": gpu["sampled_peak_bytes"],
                      "gpu_limit_bytes": gpu["hard_bytes"], "gpu_final_bytes": gpu["final_bytes"]}, indent=2))


if __name__ == "__main__":
    main()
