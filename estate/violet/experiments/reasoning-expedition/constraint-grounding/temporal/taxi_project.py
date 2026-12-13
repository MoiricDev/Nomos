"""Project the deterministic Taxi-v3 transition table from the pinned public simulator."""
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
import sys


SOURCE_SHA256 = "158cfeb253c008139b86e83eaaf90a40ab30552bf29e8f02cd795aefe28838cf"


def project(packages, output):
    packages = packages.resolve(strict=True)
    source = packages / "gymnasium/envs/toy_text/taxi.py"
    if sha256(source.read_bytes()).hexdigest() != SOURCE_SHA256:
        raise ValueError("Taxi module does not match the selected release")
    sys.path.insert(0, str(packages))
    import gymnasium as gym
    from gymnasium.envs.toy_text import taxi

    if gym.__version__ != "1.2.3" or Path(taxi.__file__).resolve() != source.resolve():
        raise ValueError("unexpected Gymnasium import")
    env = gym.make("Taxi-v3", is_rainy=False, fickle_passenger=False)
    try:
        raw = env.unwrapped
        states = env.observation_space.n
        actions = env.action_space.n
        starts = [state for state, probability in enumerate(raw.initial_state_distrib) if probability > 0]
        if states != 500 or actions != 6 or len(starts) != 300 or len(raw.P) != states:
            raise ValueError("unexpected Taxi state or action roster")
        lines = [f"S\t{state}\n" for state in starts]
        for state in range(states):
            for action in range(actions):
                [(probability, following, _, terminated)] = raw.P[state][action]
                if probability != 1 or not 0 <= following < states or type(terminated) is not bool:
                    raise ValueError("invalid deterministic Taxi edge")
                lines.append(f"E\t{state}\t{action}\t{following}\t{int(terminated)}\n")
        payload = "".join(lines).encode("ascii")
        with output.open("xb") as file:
            file.write(payload)
        print(sha256(payload).hexdigest())
    finally:
        env.close()


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("packages", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    project(args.packages, args.output)
