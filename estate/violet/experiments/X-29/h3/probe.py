"""Run the frozen, public memory protocol without seeing any answer key."""

from argparse import ArgumentParser
from hashlib import sha256
import importlib.util
import json
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ARMS = ("flat-off", "flat-on", "structured-off", "structured-on", "timestamp", "guarded-timestamp")

spec = importlib.util.spec_from_file_location("violet_sandbox", ROOT / "experiments/local-benchmarks/run.py")
offline = importlib.util.module_from_spec(spec)
spec.loader.exec_module(offline)


def packed(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


def run(binary, arm, requests):
    inputs = b"".join(packed(request) + b"\n" for request in requests)
    code, output, error = offline.sandbox(
        ["/candidate/program", arm], [(binary, "/candidate/program")], stdin=inputs,
    )
    if code:
        raise RuntimeError(f"candidate returned {code}: {error}")
    replies = [json.loads(line) for line in output.splitlines()]
    if len(requests) != len(replies):
        raise ValueError("candidate request and response counts differ")
    return replies


def execute(binary, arm, case):
    events = case["events"]
    query = {"op": "query", "query": case["query"]}
    if "action" in case:
        query["action"] = case["action"]
    observations = [{"op": "observe", "event": e} for e in events]
    old_query = {**query, "query": dict(case["query"])}
    old_times = [
        event["effective"]
        for event in events
        if all(event[field] == case["query"][field] for field in ("entity", "relation"))
    ]
    if old_times:
        old_query["query"]["at"] = min(old_times)
    snapshot = {"op": "snapshot"}
    uninterrupted = run(binary, arm, [
        query,
        *[step for observation in observations for step in (observation, query)],
        old_query,
        {**query, "evidence": events},
        snapshot,
    ])
    initial = uninterrupted[0]
    progress = uninterrupted[1:-3]
    past, clamped, saved = uninterrupted[-3:]
    state = saved["state"]
    state_sha256 = sha256(packed(state)).hexdigest()
    # Only accepted observations enter the duplicate-delivery probe. The
    # initial trajectory separately records all rejection reasons.
    replay = [request for request, reply in zip(observations, progress[::2], strict=True)
              if reply.get("status") == "applied"]
    restarted = run(binary, arm, [
        {"op": "restore", "state": state}, query, *replay, query, old_query, snapshot,
    ])
    new_state_sha256 = sha256(packed(restarted[-1]["state"])).hexdigest()
    return {
        "id": case["id"],
        "arm": arm,
        "initial": initial,
        "observations": progress[::2],
        "progress": progress[1::2],
        "historical": past,
        "clamped": clamped,
        "saved_state_sha256": state_sha256,
        "state_bytes": len(packed(state)),
        "restore": restarted[0],
        "restored_query": restarted[1],
        "replays": restarted[2:-3],
        "replay_query": restarted[-3],
        "replay_historical": restarted[-2],
        "replay_state_sha256": new_state_sha256,
    }


def main():
    p = ArgumentParser(description=__doc__)
    p.add_argument("revision")
    p.add_argument("binary", type=Path)
    p.add_argument("public", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--arms", nargs="+", choices=ARMS, default=ARMS)
    args = p.parse_args()
    if len(set(args.arms)) != len(args.arms):
        raise ValueError("each arm may be requested once")
    for source in (Path(__file__), HERE / "src/main.rs", HERE / "Cargo.toml", HERE / "Cargo.lock", HERE / "rust-toolchain.toml", ROOT / "experiments/local-benchmarks/run.py"):
        pinned = subprocess.check_output(
            ["git", "-C", str(ROOT), "show", f"{args.revision}:{source.relative_to(ROOT)}"]
        )
        if pinned != source.read_bytes():
            raise ValueError(f"execution input differs from the frozen source: {source}")
    inputs = args.public.read_bytes()
    cases = [json.loads(line) for line in inputs.splitlines()]
    if not cases or len({case["id"] for case in cases}) != len(cases):
        raise ValueError("public roots must be nonempty and unique")
    args.output.mkdir(mode=0o700)
    predictions = args.output / "predictions.jsonl"
    offline.write_new(predictions, b"".join(
        packed(execute(args.binary.resolve(), arm, case)) + b"\n"
        for case in cases
        for arm in args.arms
    ))
    offline.write_new(args.output / "receipt.json", packed({
        "candidate_revision": args.revision,
        "binary_sha256": sha256(args.binary.read_bytes()).hexdigest(),
        "public_sha256": sha256(inputs).hexdigest(),
        "prediction_sha256": sha256(predictions.read_bytes()).hexdigest(),
        "ordered_arms": args.arms,
        "public_roots": len(cases),
    }) + b"\n")


if __name__ == "__main__":
    main()
