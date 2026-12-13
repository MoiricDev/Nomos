"""Run the rooted H3 memory cells and a reversible real ScienceWorld door task."""

from argparse import ArgumentParser
from hashlib import file_digest, sha256
import json
from pathlib import Path
import subprocess
from time import monotonic

from longmem_run import STATE_LIMIT, run_session
from probe import HERE, ROOT, offline, packed

ARMS = ("flat-off", "flat-on", "structured-off", "structured-on", "guarded-timestamp")
CASES = (("boil", 14), ("find-plant", 150))
FRESH_DEVELOPMENT = (("boil", 15), ("find-plant", 151))


def disk_hash(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def play(world, args, task, variation, arm, condition):
    start = monotonic()
    world.load(task, variation, "", generateGoldPath=False)
    observation, initial_info = world.reset()
    initial = observation
    goal = world.get_task_description()
    previous = None
    score = initial_info["score"]
    reward = 0.0
    done = False
    moves = []
    stop = None
    calls = 0
    step = 1

    def active(peer, end_step):
        nonlocal observation, previous, score, reward, done, stop, calls, step
        while step <= end_step and not done:
            if monotonic() - start >= 1200:
                stop = "wall_limit"
                return
            view = dict(step=step, task=goal, observation=observation,
                        previous_action=previous, reward=reward)
            if arm.startswith("flat") or arm == "guarded-timestamp":
                view = list(view.values())
            calls += 1
            reply = peer.exchange({"op": "observe", "view": view})
            action = reply.get("action")
            if "action" not in reply:
                stop = "invalid_candidate_response"
                return
            if action is None:
                stop = "abstain"
                return
            if not isinstance(action, str) or not action.strip():
                stop = "invalid_candidate_action"
                return
            observation, reward, done, info = world.step(action)
            score = info["score"]
            moves.append(dict(step=step, action=action, observation=observation,
                              reward=reward, score=score, done=done,
                              request_bytes=peer.request_bytes,
                              response_bytes=peer.response_bytes))
            previous = action
            step += 1

    def before(peer):
        active(peer, 1)
        state = peer.exchange({"op": "snapshot"}, administration=True, snapshot=True)["state"]
        if len(packed(state)) > STATE_LIMIT:
            raise ValueError("ScienceWorld state exceeded the persistent cap")
        return state

    extra = (condition,) if condition == "door-round-trip" else ()
    saved = run_session(args.binary, arm, before, additional_args=extra)

    def after(peer):
        restored = peer.exchange({"op": "restore", "state": saved}, administration=True)
        if restored != {"status": "restored"}:
            raise ValueError("ScienceWorld controller rejected its own state")
        reopened = peer.exchange({"op": "snapshot"}, administration=True, snapshot=True)["state"]
        if packed(reopened) != packed(saved):
            raise ValueError("ScienceWorld restart changed the serialized state")
        active(peer, 3 if condition == "door-round-trip" else 50)

    restarted = stop is None and not done
    if restarted:
        run_session(args.binary, arm, after, additional_args=extra)
    native_goal_flag = bool(world.server.getCompleted())
    return {
        "task": task, "variation": variation, "arm": arm, "condition": condition,
        "initial_observation": initial, "moves": moves, "native_final_score": score,
        "native_stop": done, "native_completed": native_goal_flag and score == 100,
        "native_goal_flag": native_goal_flag, "candidate_stop": stop, "candidate_calls": calls,
        "restored_after_first_action": restarted, "state_sha256": sha256(packed(saved)).hexdigest(),
        "state_bytes": len(packed(saved)),
    }


def main():
    from scienceworld import ScienceWorldEnv

    p = ArgumentParser(description=__doc__)
    p.add_argument("revision")
    p.add_argument("binary", type=lambda path: Path(path).resolve())
    p.add_argument("jar", type=lambda path: Path(path).resolve())
    p.add_argument("inventory", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--fresh-development", action="store_true")
    args = p.parse_args()
    cases = FRESH_DEVELOPMENT if args.fresh_development else CASES
    for path in (Path(__file__), HERE / "longmem_run.py", HERE / "probe.py", HERE / "src/lib.rs",
                 HERE / "src/bin/science-grounded.rs", HERE / "Cargo.toml", HERE / "Cargo.lock"):
        if subprocess.check_output(["git", "show", f"{args.revision}:{path.relative_to(ROOT)}"],
                                   cwd=ROOT) != path.read_bytes():
            raise ValueError(f"source differs from the frozen revision: {path}")
    inventory = {row["task"]: row for row in json.loads(args.inventory.read_bytes())["tasks"]}
    if any(variation not in inventory[task]["dev"] or variation in inventory[task]["test"]
           for task, variation in cases):
        raise ValueError("a selected public development variation intersects test")
    args.output.mkdir(mode=0o700)
    world = ScienceWorldEnv(serverPath=str(args.jar), envStepLimit=51)
    observations = {}
    output = args.output / "trajectories.jsonl"
    count = 0
    try:
        with output.open("xb") as stream:
            for index, (task, variation) in enumerate(cases):
                for condition in ("native-goal", "door-round-trip"):
                    key = (task, variation, condition)
                    for arm in reversed(ARMS) if index % 2 else ARMS:
                        row = play(world, args, task, variation, arm, condition)
                        initial = observations.setdefault(key, row["initial_observation"])
                        if row["initial_observation"] != initial:
                            raise ValueError("a paired initial public observation differs")
                        stream.write(packed(row) + b"\n")
                        stream.flush()
                        count += 1
    finally:
        world.close()
    output.chmod(0o400)
    offline.write_new(args.output / "receipt.json", packed({
        "candidate_revision": args.revision,
        "candidate_sha256": disk_hash(args.binary),
        "inventory_sha256": disk_hash(args.inventory),
        "jar_sha256": disk_hash(args.jar),
        "trajectory_sha256": disk_hash(output),
        "trajectories": count,
        "public_development_cases": cases,
    }) + b"\n")


if __name__ == "__main__":
    main()
