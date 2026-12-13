"""Expose only public ScienceWorld observations and submitted actions over JSONL."""

from argparse import ArgumentParser
from hashlib import file_digest
import json
import os
from pathlib import Path
import select
import signal
import sys
from time import monotonic

from scienceworld import ScienceWorldEnv, __version__

REQUEST_CAP = 32 * 1024
RESPONSE_CAP = 8 * 1024
ACTION_LIMIT = 50
CALL_SECONDS = 120
EPISODE_SECONDS = 1200
JAR_SHA256 = "e77b0fee7d68abe3ca5b12e57d86e2bfe7603f20c5200da0b0f085939faeb465"


def encoded(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode() + b"\n"


def pinned_jar(path):
    with path.open("rb") as stream:
        found = file_digest(stream, "sha256").hexdigest()
    if found != JAR_SHA256 or __version__ != "1.3.0":
        raise ValueError("ScienceWorld JAR or wrapper version does not match the pinned release")
    return str(path.resolve())


def inventory(env):
    tasks = []
    for task in env.get_task_names():
        env.load(task, 0, "", generateGoldPath=False)
        tasks.append({
            "task": task,
            "max_variations": env.get_max_variations(task),
            "train": env.get_variations_train(),
            "dev": env.get_variations_dev(),
            "test": env.get_variations_test(),
        })
    if len(tasks) != 30 or len({item["task"] for item in tasks}) != 30:
        raise ValueError("pinned source did not enumerate 30 distinct task templates")
    return {"jar_sha256": JAR_SHA256, "wrapper_version": __version__, "tasks": tasks}


class ActionInput:
    """Bound a reply before parsing and retain only bytes up to the next newline."""

    def __init__(self):
        self.pending = bytearray()

    def read(self, deadline):
        while True:
            newline = self.pending.find(b"\n")
            if newline >= 0:
                raw = bytes(self.pending[:newline])
                del self.pending[:newline + 1]
                break
            if len(self.pending) >= RESPONSE_CAP:
                return None, "response_limit"
            remaining = deadline - monotonic()
            if remaining <= 0 or not select.select([sys.stdin.fileno()], [], [], remaining)[0]:
                return None, "response_timeout"
            chunk = os.read(sys.stdin.fileno(), RESPONSE_CAP - len(self.pending))
            if not chunk:
                return None, "response_eof"
            self.pending.extend(chunk)
        try:
            action = json.loads(raw, object_pairs_hook=unique_fields)
        except (UnicodeError, ValueError, RecursionError):
            return None, "malformed_response"
        if (not isinstance(action, dict) or set(action) != {"action"}
                or not isinstance(action["action"], str) or not action["action"].strip()):
            return None, "malformed_response"
        try:
            action["action"].encode()
        except UnicodeError:
            return None, "malformed_response"
        return action["action"], None


def unique_fields(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate response field")
    return result


def run_episode(env, args, archive, start):
    deadline = start + EPISODE_SECONDS
    env.load(args.task, args.variation, "", generateGoldPath=False)
    if env.get_simplifications_used():
        raise ValueError("unexpected ScienceWorld simplifications")
    observation, info = env.reset()
    description = env.get_task_description()
    previous_action = None
    reward = info["reward"]
    score = info["score"]
    initial = observation
    submitted = 0
    actions_executed = 0
    parse_failures = 0
    status = "action_limit"
    complete = False
    responses = ActionInput()
    for step in range(1, ACTION_LIMIT + 1):
        request = {
            "step": step, "task": description, "observation": observation,
            "previous_action": previous_action, "reward": reward,
        }
        if not 0 <= score <= 100:
            status = "score_contract_violation"
            break
        if monotonic() >= deadline:
            status = "episode_timeout"
            break
        visible = encoded(request if args.shape == "structured" else list(request.values()))
        if len(visible) > REQUEST_CAP:
            status = "request_limit"
            break
        archive.write(encoded({"public_request": request}))
        started = monotonic()
        sys.stdout.buffer.write(visible)
        sys.stdout.buffer.flush()
        action, failure = responses.read(min(deadline, started + CALL_SECONDS))
        submitted += 1
        archive.write(encoded({"submission": submitted, "action": action, "failure": failure}))
        archive.flush()
        if failure == "malformed_response":
            parse_failures += 1
            continue
        if failure:
            status = failure
            break
        observation, reward, stopped, info = env.step(action)
        actions_executed += 1
        previous_action = action
        score = info["score"]
        complete = bool(env.server.getCompleted()) and score == 100
        archive.write(encoded({
            "official_observation": observation, "native_reward": reward,
            "native_score": score, "engine_stopped": stopped, "complete": complete,
        }))
        archive.flush()
        if not 0 <= score <= 100:
            status = "score_contract_violation"
            break
        if stopped:
            status = "simulator_complete" if complete else "simulator_stop"
            break
    return {
        "jar_sha256": JAR_SHA256, "wrapper_version": __version__, "task": args.task,
        "variation": args.variation, "simplifications": "", "shape": args.shape,
        "submitted_calls": submitted, "executed_actions": actions_executed,
        "parse_failures": parse_failures, "native_score": score,
        "native_score_range_valid": 0 <= score <= 100, "complete": complete,
        "status": status, "elapsed_seconds": monotonic() - start,
        "initial_observation": initial,
    }


def timed_out(signum, frame):
    raise TimeoutError("ScienceWorld episode exceeded its 1200-second wall allowance")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--jar", required=True, type=Path)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("inventory")
    serve = commands.add_parser("serve")
    serve.add_argument("task")
    serve.add_argument("variation", type=int)
    serve.add_argument("shape", choices=("flat", "structured"))
    serve.add_argument("output", type=Path)
    args = parser.parse_args()
    jar = pinned_jar(args.jar)

    start = monotonic()
    if args.command == "serve":
        args.output.mkdir(mode=0o700)
        signal.signal(signal.SIGALRM, timed_out)
        signal.setitimer(signal.ITIMER_REAL, EPISODE_SECONDS)
    env = ScienceWorldEnv(serverPath=jar, envStepLimit=ACTION_LIMIT + 1)
    try:
        if args.command == "inventory":
            sys.stdout.buffer.write(encoded(inventory(env)))
            return
        with (args.output / "trajectory.jsonl").open("xb") as archive:
            result = run_episode(env, args, archive, start)
        with (args.output / "result.json").open("xb") as archive:
            archive.write(encoded(result))
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        env.close()
        proc = env._gateway.java_process
        proc.wait(timeout=10)


if __name__ == "__main__":
    main()
