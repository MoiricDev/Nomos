"""Run the frozen public ScienceWorld development pairs with an offline controller."""

from argparse import ArgumentParser
from functools import partial
from hashlib import file_digest
from importlib.util import module_from_spec, spec_from_file_location
import json
from pathlib import Path
import subprocess
from time import monotonic

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SPEC = spec_from_file_location("violet_offline", ROOT / "experiments/local-benchmarks/run.py")
OFFLINE = module_from_spec(SPEC)
SPEC.loader.exec_module(OFFLINE)

CASES = (("boil", 14), ("find-plant", 150))
ARMS = (
    ("direct", "flat"), ("observation-policy", "structured"),
    ("observation-policy", "flat"), ("direct", "structured"),
)


def sha(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def immutable_file(revision, relative_path):
    expected = subprocess.check_output(["git", "show", f"{revision}:{relative_path}"], cwd=ROOT)
    if expected != (ROOT / relative_path).read_bytes():
        raise ValueError(f"working file differs from {revision}: {relative_path}")


def run_arm(args, task, variation, policy, shape, output):
    isolated = OFFLINE.sandbox_argv(
        ["/candidate/program", policy], [(args.candidate, "/candidate/program")]
    )
    world = [
        str(args.runtime / "bin/python"), "-B", str(HERE / "scienceworld_bridge.py"),
        "--jar", str(args.jar), "serve", task, str(variation), shape, str(output),
    ]
    with (args.output / f"{output.name}.candidate.stderr").open("xb") as candidate_log:
        with (args.output / f"{output.name}.simulator.stderr").open("xb") as world_log:
            with subprocess.Popen(
                isolated, env={}, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=candidate_log, preexec_fn=partial(OFFLINE.limits, False),
            ) as candidate:
                try:
                    with subprocess.Popen(
                        world, env={
                            "PATH": "/usr/bin:/bin",
                            "PYTHONPATH": str(args.runtime / "upstream"),
                        },
                        stdin=candidate.stdout, stdout=candidate.stdin, stderr=world_log,
                    ) as simulator:
                        candidate.stdin.close()
                        candidate.stdout.close()
                        try:
                            if simulator.wait(timeout=1215):
                                raise RuntimeError(f"ScienceWorld failed on {output.name}")
                        finally:
                            if simulator.poll() is None:
                                simulator.kill()
                    if candidate.wait(timeout=5):
                        raise RuntimeError(f"isolated controller failed on {output.name}")
                finally:
                    if candidate.poll() is None:
                        candidate.kill()
    result = json.loads((output / "result.json").read_bytes())
    result["policy"] = policy
    result["trajectory_sha256"] = sha(output / "trajectory.jsonl")
    return result


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("bridge_revision")
    parser.add_argument("candidate_revision")
    parser.add_argument("candidate", type=lambda path: Path(path).resolve())
    parser.add_argument("runtime", type=lambda path: Path(path).resolve())
    parser.add_argument("jar", type=lambda path: Path(path).resolve())
    parser.add_argument("inventory", type=lambda path: Path(path).resolve())
    parser.add_argument("output", type=lambda path: Path(path).resolve())
    parser.add_argument("--candidate-sha256", required=True)
    parser.add_argument("--control", choices=("passive", "matched"), required=True)
    args = parser.parse_args()
    for path in (Path(__file__).resolve(), HERE / "scienceworld_bridge.py",
                 ROOT / "experiments/local-benchmarks/run.py"):
        immutable_file(args.bridge_revision, path.relative_to(ROOT))
    subprocess.run(
        ["git", "cat-file", "-e", f"{args.candidate_revision}^{{commit}}"],
        cwd=ROOT, check=True,
    )
    if sha(args.candidate) != args.candidate_sha256:
        raise ValueError("controller executable differs from the preregistered build")
    inventory = {
        row["task"]: row
        for row in json.loads(args.inventory.read_bytes())["tasks"]
    }
    if any(variation not in inventory[task]["dev"] or variation in inventory[task]["test"]
           for task, variation in CASES):
        raise ValueError("a development variation intersects the official test split")

    args.output.mkdir(mode=0o700)
    started = monotonic()
    results = []
    with (args.output / "comparisons.jsonl").open("xb") as partial_results:
        for index, (task, variation) in enumerate(CASES):
            for policy, shape in reversed(ARMS) if index % 2 else ARMS:
                label = f"{task}-{variation}-{policy}-{shape}"
                result = run_arm(args, task, variation, policy, shape, args.output / label)
                partial_results.write(json.dumps(result, ensure_ascii=False).encode() + b"\n")
                partial_results.flush()
                results.append(result)
    for task, variation in CASES:
        starts = {
            row["initial_observation"] for row in results
            if (row["task"], row["variation"]) == (task, variation)
        }
        if len(starts) != 1:
            raise ValueError("paired resets did not yield the same public observation")
    manifest = {
        "scope": "two official development variations",
        "control": {
            "passive": "passive look-only floor",
            "matched": "matched public parser and ranking with history disabled",
        }[args.control],
        "bridge_revision": args.bridge_revision, "candidate_revision": args.candidate_revision,
        "candidate_sha256": args.candidate_sha256, "inventory_sha256": sha(args.inventory),
        "jar_sha256": sha(args.jar), "comparisons_sha256": sha(args.output / "comparisons.jsonl"),
        "episodes": len(results), "elapsed_seconds": monotonic() - started,
    }
    with (args.output / "admission.json").open("xb") as archive:
        archive.write(json.dumps(manifest).encode() + b"\n")


if __name__ == "__main__":
    main()
