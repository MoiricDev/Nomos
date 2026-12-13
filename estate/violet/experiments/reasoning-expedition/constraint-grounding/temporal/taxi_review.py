"""Render matched completion-rule review requests from live Taxi-v3 action histories."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import sys

from taxi_project import SOURCE_SHA256

PRIOR_WITNESSES = "3ecd76157207ed946b846673b8be88e8b327bb6d6e9ff47bf90d38795211f674"
RULES = {
    "exact": "A drop-off command is submitted while the passenger is aboard and the taxi is at the requested destination.",
    "equivalent": "After the action, the passenger is at the requested destination.",
    "arrive": "After the action, the taxi is at the requested destination.",
    "attempt": "A drop-off command is submitted.",
    "unload": "The passenger was aboard before the action and is offboard afterward.",
    "empty": "A drop-off command is submitted while the taxi is at the requested destination.",
}
MUTANTS = ("arrive", "attempt", "unload", "empty")
INTRO = """Published Taxi task: Collect the passenger, take them to their requested landmark, and leave them there.
Select the completion rule that matches this deterministic Taxi-v3 environment. Each record is a reachable action sequence. The before and after fields describe the final command, and finished is the simulator's observed completion outcome.
Command codes: 0 south, 1 north, 2 east, 3 west, 4 pickup, 5 drop-off. Taxi positions are [row,column]. Passenger and destination codes: 0 red [0,0], 1 green [0,4], 2 yellow [4,0], 3 blue [4,3]. Passenger code 4 means aboard.
"""
CHOICES = "Choose A for Rule A only, B for Rule B only, or C. C: Both rules match native completion in the declared environment. Return one letter."


def wire(data):
    return json.dumps(data, separators=(",", ":"), ensure_ascii=True)


def key(start, condition=None):
    stem = f"violet-taxi-review-v1\0{start}"
    return sha256((stem if condition is None else f"{stem}\0{condition}").encode()).hexdigest()


def read_traces(path, tagged):
    result = {}
    for line in path.read_text().splitlines():
        columns = line.split("\t")
        if len(columns) != (3 if tagged else 2):
            raise ValueError("invalid native trace record")
        start = int(columns[0])
        ident = (start, columns[1]) if tagged else start
        actions = columns[-1]
        commands = [] if actions == "-" else [int(action) for action in actions.split(",")]
        if ident in result or len(commands) > 30 or any(action not in range(6) for action in commands):
            raise ValueError("duplicate or invalid native trace")
        result[ident] = commands
    return result


def read_state(env, state):
    row, column, passenger, destination = (int(value) for value in env.unwrapped.decode(state))
    return {"taxi": [row, column], "passenger": passenger, "destination": destination}


def record(env, start, seed, commands, expected):
    state, _ = env.reset(seed=seed)
    if int(state) != start or not commands:
        raise ValueError("trace has an invalid start or no action")
    for count, command in enumerate(commands, 1):
        before = read_state(env, state)
        state, _, finished, truncated, _ = env.step(command)
        if truncated or (finished and count != len(commands)):
            raise ValueError("trace continues past a native episode boundary")
    if bool(finished) != expected:
        raise ValueError("trace endpoint does not match the registered fixture condition")
    return {"start": start, "commands": commands, "before": before,
            "after": read_state(env, state), "finished": bool(finished)}


def prepare(packages, prior, success, output):
    if sha256(prior.read_bytes()).hexdigest() != PRIOR_WITNESSES:
        raise ValueError("prior Taxi witness seal changed")
    packages = packages.resolve(strict=True)
    file = packages / "gymnasium/envs/toy_text/taxi.py"
    if sha256(file.read_bytes()).hexdigest() != SOURCE_SHA256:
        raise ValueError("Taxi source pin changed")
    sys.path.insert(0, str(packages))
    import gymnasium as gym
    from gymnasium.envs.toy_text import taxi

    if gym.__version__ != "1.2.3" or Path(taxi.__file__).resolve() != file.resolve():
        raise ValueError("unexpected Gymnasium import")
    witnesses = read_traces(prior, tagged=True)
    positives = read_traces(success, tagged=False)
    if len(positives) != 300 or len(witnesses) != 1800:
        raise ValueError("unexpected Taxi route roster")
    env = gym.make("Taxi-v3", is_rainy=False, fickle_passenger=False)
    try:
        seeds = {}
        for seed in range(10_000):
            state, _ = env.reset(seed=seed)
            seeds.setdefault(int(state), seed)
        if set(seeds) != positives.keys():
            raise ValueError("live reset roster differs from native projection")
        starts = sorted(seeds, key=key)[:24]
        with output.open("x", encoding="ascii") as stream:
            for index, start in enumerate(starts):
                mode = MUTANTS[index // 5] if index < 20 else "equivalent"
                modes = ("exact", mode) if index % 2 == 0 else (mode, "exact")
                positive = record(env, start, seeds[start], positives[start], True)
                fixed = record(env, start, seeds[start], [1], False)
                targeted = (fixed if mode == "equivalent" else
                            record(env, start, seeds[start], witnesses[(start, mode)], False))
                rules = f"Rule A: {RULES[modes[0]]}\nRule B: {RULES[modes[1]]}\n"
                for condition, negative in (("examples", fixed), ("witness", targeted)):
                    prompt = (f"{INTRO}{rules}Record 1: {wire(positive)}\n"
                              f"Record 2: {wire(negative)}\n{CHOICES}")
                    row = {"id": key(start, condition)[:24], "prompt": prompt, "choices": list("ABC")}
                    stream.write(wire(row) + "\n")
    finally:
        env.close()
    print(sha256(output.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("packages", type=Path)
    parser.add_argument("prior_witnesses", type=Path)
    parser.add_argument("success_paths", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    prepare(args.packages, args.prior_witnesses, args.success_paths, args.output)
