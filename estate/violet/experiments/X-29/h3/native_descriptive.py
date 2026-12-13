"""Run the source-bound native H3 panels with the unchanged local candidates."""

from argparse import ArgumentParser
from collections import Counter
import json
from pathlib import Path
import re
import subprocess

from longmem_run import STATE_LIMIT, execute
from probe import HERE, ROOT, offline, packed
from science_grounded import ARMS, disk_hash, play

SCIENCE_REVISION = "bc597efb6cbfd65f90e284379dcc85c2cda760bf"
SCIENCE_BINARY = "df6cc7e2bba6520c00e8b996daa3816c6903791bed790df2d37ab0d35aa3f600"
SCIENCE_JAR = "e77b0fee7d68abe3ca5b12e57d86e2bfe7603f20c5200da0b0f085939faeb465"
SCIENCE_INVENTORY = "97bc1c1a590189c6101395cfe86773cdf4a5064fcf11e704b91a21a794257f33"
SCIENCE_BLOCK_ROOTS = 10
LONGMEM_REVISION = "ec80e03d11c0e8c9859dc99892b6b7adf5439955"
LONGMEM_BINARY = "286a86c0ade81d773553333fb73f2f07aea57e40e898db7c0c43d8dbfaf9ef56"
LONGMEM_CLEANED_SOURCE = "d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442"
ROOT_ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}")


def verify_file(path, expected):
    if disk_hash(path) != expected:
        raise ValueError(f"source pin mismatch for {path.name}")


def verify_driver(revision):
    for path in (Path(__file__), HERE / "science_grounded.py", HERE / "longmem_run.py",
                 HERE / "probe.py", ROOT / "experiments/local-benchmarks/run.py"):
        pinned = subprocess.check_output(
            ["git", "show", f"{revision}:{path.relative_to(ROOT)}"], cwd=ROOT
        )
        if pinned != path.read_bytes():
            raise ValueError(f"driver differs from the frozen revision: {path.name}")


def load_proof(args):
    verify_file(args.proof, args.proof_sha256)
    proof = json.loads(args.proof.read_bytes())
    if (proof["science_count"] != 60 or proof["longmem_count"] != 60
            or proof["exact_development_session_overlap"] != 0
            or proof["source_sha256"] != LONGMEM_CLEANED_SOURCE
            or proof["input_sha256"]["order"] != args.arm_order_sha256
            or set(proof["arms"]) != set(ARMS)):
        raise ValueError("native panel custody proof does not bind the complete original frame")
    return proof


def load_science_roster(path, inventory):
    roots = [json.loads(line) for line in path.read_bytes().splitlines()]
    if not roots or len(roots) > 60:
        raise ValueError("native ScienceWorld roster must contain one to sixty roots")
    selected_ids = set()
    selected_variations = set()
    family_counts = Counter()
    for item in roots:
        if set(item) != {"id", "task", "variation"}:
            raise ValueError("ScienceWorld roster does not match the answer-free schema")
        root, task, variation = item["id"], item["task"], item["variation"]
        trial = (task, variation)
        if (not ROOT_ID.fullmatch(root) or root in selected_ids or trial in selected_variations
                or task not in inventory or variation not in inventory[task]["test"]
                or variation in inventory[task]["dev"] or variation in inventory[task]["train"]):
            raise ValueError("ScienceWorld roster duplicates or overlaps candidate development")
        selected_ids.add(root)
        selected_variations.add(trial)
        family_counts[task] += 1
    expected = {task: min(2, len(item["test"])) for task, item in inventory.items()}
    if dict(family_counts) != {task: count for task, count in expected.items() if count}:
        raise ValueError("ScienceWorld roster does not retain the full declared test frame")
    return roots


def load_arm_orders(path, digest, roots):
    verify_file(path, digest)
    orders = json.loads(path.read_bytes())
    if len(orders) != 120 or not set(roots).issubset(orders) or any(
            not ROOT_ID.fullmatch(root) or not isinstance(order, list)
            or len(order) != len(ARMS) or set(order) != set(ARMS)
            for root, order in orders.items()):
        raise ValueError("custody arm order does not contain one complete permutation per root")
    return orders


def native_outcome(score, stop, goal_flag, failure):
    if score == -100 and stop:
        return 0.0, False, "native_failure_sentinel"
    if not 0 <= score <= 100:
        return None, None, "quarantined_raw_score"
    if score == 100 and goal_flag:
        return 1.0, True, "native_goal"
    if stop:
        return score / 100, False, "native_stop_without_completion"
    if failure:
        return score / 100, False, failure
    return score / 100, False, "fifty_action_limit"


def run_science(args):
    from scienceworld import ScienceWorldEnv

    verify_file(args.binary, SCIENCE_BINARY)
    verify_file(args.jar, SCIENCE_JAR)
    verify_file(args.inventory, SCIENCE_INVENTORY)
    verify_file(args.roster, args.roster_sha256)
    proof = load_proof(args)
    if proof["input_sha256"]["science"] != args.roster_sha256:
        raise ValueError("ScienceWorld roster digest is not in the custody proof")
    inventory = {row["task"]: row for row in json.loads(args.inventory.read_bytes())["tasks"]}
    roots = load_science_roster(args.roster, inventory)
    order = load_arm_orders(args.arm_order, args.arm_order_sha256, [item["id"] for item in roots])
    start = args.block * SCIENCE_BLOCK_ROOTS
    if not 0 <= start < len(roots):
        raise ValueError("ScienceWorld block index is outside the original roster")
    cases = roots[start:start + SCIENCE_BLOCK_ROOTS]
    args.output.mkdir(mode=0o700)
    output = args.output / "trajectories.jsonl"
    world = ScienceWorldEnv(serverPath=str(args.jar), envStepLimit=51)
    try:
        with output.open("xb") as stream:
            for case in cases:
                initial = None
                for arm in order[case["id"]]:
                    row = play(world, args, case["task"], case["variation"], arm, "native-goal")
                    if initial is None:
                        initial = row["initial_observation"]
                    if initial != row["initial_observation"]:
                        raise ValueError("paired ScienceWorld reset observation changed")
                    progress, completed, reason = native_outcome(
                        row["native_final_score"], row["native_stop"],
                        row["native_goal_flag"], row["candidate_stop"]
                    )
                    row.update(root=case["id"], normalized_progress=progress,
                               completed=completed, terminal_reason=reason)
                    stream.write(packed(row) + b"\n")
                    stream.flush()
    finally:
        world.close()
    output.chmod(0o400)
    write_receipt(args, output, SCIENCE_REVISION, SCIENCE_BINARY, {
        "roster_sha256": args.roster_sha256, "source_disjointness_proof_sha256": args.proof_sha256,
        "inventory_sha256": SCIENCE_INVENTORY, "jar_sha256": SCIENCE_JAR,
        "block": args.block, "block_size": SCIENCE_BLOCK_ROOTS, "roots_in_roster": len(roots),
        "backend": "ScienceWorld 1.3.0",
        "roots": [case["id"] for case in cases], "trajectories": len(cases) * len(ARMS),
    })


def load_page_roster(projection, admission_sha256):
    manifest = projection / "admission.json"
    verify_file(manifest, admission_sha256)
    data = json.loads(manifest.read_bytes())
    roots = data["roots"]
    if len(roots) != 60 or data["query_calls_per_arm"] != 60:
        raise ValueError("LongMemEval requires the complete 60-root frame")
    ordered = [row["root"] for row in roots]
    directories = {path.name for path in projection.iterdir() if path.is_dir()}
    if len(set(ordered)) != 60 or set(ordered) != directories or any(
            not ROOT_ID.fullmatch(root) for root in ordered):
        raise ValueError("LongMemEval root set does not exactly match the admitted page tree")
    if sum(row["pages"] for row in roots) != data["ingestion_calls_per_arm"]:
        raise ValueError("page forecast does not match the admitted root list")
    return roots


def run_longmem(args):
    verify_file(args.binary, LONGMEM_BINARY)
    proof = load_proof(args)
    verify_file(args.routing, args.routing_sha256)
    verify_file(args.bound_release, args.bound_release_sha256)
    release = json.loads(args.bound_release.read_bytes())
    roots = load_page_roster(args.projection, args.admission_sha256)
    routing = json.loads(args.routing.read_bytes())
    if (set(routing) != {item["root"] for item in roots} or len(set(routing.values())) != 60
            or any(not ROOT_ID.fullmatch(root) for root in routing.values())):
        raise ValueError("LongMemEval routing does not cover the complete opaque source frame")
    expected_release = {
        "source_sha256": LONGMEM_CLEANED_SOURCE,
        "answer_free_input_sha256": proof["input_sha256"]["longmem"],
        "source_release_sha256": args.proof_sha256,
        "admission_sha256": args.admission_sha256,
        "arm_order_sha256": args.arm_order_sha256,
        "source_session_components": proof["longmem_session_components"],
        "exact_development_session_overlap": 0,
        "routing_sha256": args.routing_sha256,
    }
    if release != expected_release:
        raise ValueError("LongMemEval page admission disagrees with the custody proof")
    order = load_arm_orders(args.arm_order, args.arm_order_sha256, list(routing.values()))
    args.output.mkdir(mode=0o700)
    output = args.output / "predictions.jsonl"
    with output.open("xb") as stream:
        for item in roots:
            source_root = routing[item["root"]]
            for arm in order[source_root]:
                representation = "structured" if arm.startswith("structured") else "flat"
                row = execute(args.binary, arm, args.projection / item["root"],
                              representation, STATE_LIMIT,
                              expected_pages=item["pages"], account=True)
                row["root"] = source_root
                stream.write(packed(row) + b"\n")
            stream.flush()
    output.chmod(0o400)
    write_receipt(args, output, LONGMEM_REVISION, LONGMEM_BINARY, {
        "admission_sha256": args.admission_sha256,
        "source_disjointness_proof_sha256": args.proof_sha256,
        "durable_state_cap_bytes": STATE_LIMIT, "routing_sha256": args.routing_sha256,
        "bound_page_release_sha256": args.bound_release_sha256,
        "roots": list(routing.values()), "trajectories": len(roots) * len(ARMS),
        "ingests_per_arm": sum(row["pages"] for row in roots),
        "turns_per_arm": sum(row["turns"] for row in roots),
    })


def write_receipt(args, output, revision, executable, additional):
    offline.write_new(args.output / "receipt.json", packed({
        "driver_revision": args.driver_revision, "candidate_revision": revision,
        "binary_sha256": executable, "result_sha256": disk_hash(output),
        "arms": ARMS, "arm_order_sha256": args.arm_order_sha256, **additional,
    }) + b"\n")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("driver_revision")
    parser.add_argument("binary", type=Path)
    parser.add_argument("proof", type=Path)
    parser.add_argument("proof_sha256")
    parser.add_argument("arm_order", type=Path)
    parser.add_argument("arm_order_sha256")
    parser.add_argument("output", type=Path)
    lanes = parser.add_subparsers(dest="lane", required=True)
    science = lanes.add_parser("scienceworld")
    science.add_argument("jar", type=Path)
    science.add_argument("inventory", type=Path)
    science.add_argument("roster", type=Path)
    science.add_argument("roster_sha256")
    science.add_argument("block", type=int)
    longmem = lanes.add_parser("longmem")
    longmem.add_argument("projection", type=Path)
    longmem.add_argument("admission_sha256")
    longmem.add_argument("routing", type=Path)
    longmem.add_argument("routing_sha256")
    longmem.add_argument("bound_release", type=Path)
    longmem.add_argument("bound_release_sha256")
    args = parser.parse_args()
    verify_driver(args.driver_revision)
    (run_science if args.lane == "scienceworld" else run_longmem)(args)


if __name__ == "__main__":
    main()
