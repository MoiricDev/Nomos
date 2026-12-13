"""Measure two ready submissions with identical native width and fresh adapters."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import resource
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
EXPECTED = "221296200a00e77deaac3c44de8b333b59734b47f87e6b26715876804936d688"


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def child_seconds():
    used = resource.getrusage(resource.RUSAGE_CHILDREN)
    return used.ru_utime + used.ru_stime


def cpu_usage_counter():
    group = next(row[3:] for row in Path("/proc/self/cgroup").read_text().splitlines()
                 if row.startswith("0::/"))
    path = Path("/sys/fs/cgroup") / group.lstrip("/")
    if path.name != "violet-research.service":
        raise RuntimeError("pool trial requires the bounded Violet worker")
    return path / "cpu.stat"


def cpu_usec(counter):
    return int(dict(line.split() for line in counter.read_text().splitlines())["usage_usec"])


def trial(binary, group, shards, attempt, model, width):
    path = attempt / group
    path.mkdir()
    module = {"sudoku": "ncm-sudoku-easy", "tinystories": "ncm-tinystories"}[model]
    launcher = ["--", "sh", "-c", 'echo "adapter-start $$"; exec python3 -B "$@"', "sh",
                str(ROOT / "experiments/intelligence-modules/ncm/sandbox.py"),
                "adapter", model, "--batch-size", str(width)]
    outputs = []
    commands = []
    if group == "pooled":
        outputs.append(path / "both")
        commands.append([binary, "invoke-many", module, outputs[0], *shards, *launcher])
    else:
        for i, shard in enumerate(shards):
            outputs.append(path / str(i))
            commands.append([binary, "invoke", module, shard, outputs[-1], *launcher])

    counter = cpu_usage_counter()
    service_start = cpu_usec(counter)
    cpu_start = child_seconds()
    start = time.monotonic_ns()
    for command in commands:
        subprocess.run(command, check=True, stdout=subprocess.PIPE, timeout=180)
    elapsed = time.monotonic_ns() - start
    cpu = child_seconds() - cpu_start
    service_end = cpu_usec(counter)
    artifacts = []
    for out in outputs:
        lines = (out / "launcher.stdout").read_text().splitlines()
        starts = [line for line in lines if line.startswith("adapter-start ") and line[14:].isdigit()]
        if len(starts) != 1:
            raise ValueError(f"expected a single adapter start in {out}")
        artifacts.append({"attempt": out.relative_to(attempt).as_posix(), "launcher": starts[0],
                          "requests_sha256": digest(out / "requests.jsonl"),
                          "predictions_sha256": digest(out / "predictions.jsonl"),
                          "native_predictions_sha256": digest(out / "native/predictions.jsonl"),
                          "trace_sha256": digest(out / "native/trace.jsonl")})
    return {"arm": group, "wall_ns": elapsed, "child_cpu_seconds": cpu,
            "worker_cgroup_cpu": {"usage_start_usec": service_start, "usage_end_usec": service_end,
                                  "usage_usec": service_end - service_start},
            "commands": [list(map(str, cmd)) for cmd in commands], "artifacts": artifacts}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("cases", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if digest(args.cases) != EXPECTED:
        parser.error("unexpected public Sudoku projection")
    args.output.mkdir(mode=0o700)
    lines = args.cases.read_bytes().splitlines(keepends=True)
    if len(lines) != 16:
        raise ValueError("expected sixteen boards")
    shards = [args.output / f"shard-{i}.jsonl" for i in range(2)]
    for i, shard in enumerate(shards):
        shard.write_bytes(b"".join(lines[8*i:8*i+8]))
    book = {"model": "sudoku", "native_width": 8, "threads": 4,
            "revision": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
            "binary_sha256": digest(binary), "input_sha256": EXPECTED,
            "shards": [{"sha256": digest(p), "bytes": p.stat().st_size, "rows": 8} for p in shards],
            "blocks": []}
    for idx, order in enumerate([("split", "pooled"), ("split", "pooled"),
                                 ("pooled", "split"), ("split", "pooled")]):
        path = args.output / f"block-{idx}"
        path.mkdir()
        results = [trial(binary, group, shards, path, "sudoku", 8) for group in order]
        book["blocks"].append({"block": path.name, "warmup": idx == 0, "results": results})
        (path / "timings.json").write_text(json.dumps(results, indent=2) + "\n")
    (args.output / "pool.json").write_text(json.dumps(book, indent=2) + "\n")

    # Independent seeded jobs may reuse weights while keeping a separate RNG reset per story.
    path = args.output / "seed-check"
    path.mkdir()
    stories = []
    for seed in (42, 43):
        story = path / f"seed-{seed}.jsonl"
        story.write_text(json.dumps({"id": f"tinystories-seed-{seed}",
                                     "case": {"kind": "story_seed", "seed": seed}}) + "\n")
        stories.append(story)
    seed_result = [trial(binary, arm, stories, path, "tinystories", 1) for arm in ("split", "pooled")]
    (path / "runs.json").write_text(json.dumps(seed_result, indent=2) + "\n")


if __name__ == "__main__":
    main()
