"""Qualify cold, deterministic forks of the pinned PushT-v1 simulator."""
import argparse
import importlib
import json
import os
from pathlib import Path
import sys
from types import ModuleType

import numpy as np


def load_push(source):
    os.environ["PYGAME_HIDE_SUPPORT_PROMPT"] = "1"
    os.environ["SDL_VIDEODRIVER"] = "dummy"
    os.environ["SDL_AUDIODRIVER"] = "dummy"
    # Execute the pinned physics, render, spaces, and utility modules directly.
    # The namespace facades skip package-wide imports unrelated to this environment.
    for name, path in (("stable_worldmodel", source), ("stable_worldmodel.envs", source / "envs"),
                       ("stable_worldmodel.envs.pusht", source / "envs/pusht")):
        module = ModuleType(name)
        module.__path__ = [str(path)]
        sys.modules[name] = module
    importlib.import_module("stable_worldmodel.utils")
    return importlib.import_module("stable_worldmodel.envs.pusht.env").PushT


def candidate_actions():
    angles = np.arange(8, dtype=np.float64) * (np.pi / 4)
    directions = 0.18 * np.stack((np.cos(angles), np.sin(angles)), axis=1)
    return np.array([np.concatenate((np.tile(a, (5, 1)), np.tile(b, (5, 1))))
                     for a, b in zip(directions, np.roll(directions, -1, axis=0), strict=True)], dtype=np.float32)


def replay(factory, seed, actions):
    env = factory()
    try:
        obs, _ = env.reset(seed=seed)
        delta = obs["state"][2:4] - obs["state"][:2]
        beginning = env.render(), obs["state"].copy()
        prefix_action = np.array(0.12 * delta / max(np.linalg.norm(delta), 1.0), dtype=np.float32)
        images = [beginning]
        for index, action in enumerate([*np.tile(prefix_action, (10, 1)), *actions], start=1):
            obs, _reward, _terminated, truncated, _info = env.step(action)
            if truncated or not np.isfinite(obs["state"]).all():
                raise RuntimeError("simulator state invalid")
            if index % 5 == 0:
                images.append((env.render(), obs["state"].copy()))
        return images, prefix_action
    finally:
        env.close()


def qualify(factory):
    bank = candidate_actions()
    outputs = []
    for seed in (403998, 403999):
        first, _ = replay(factory, seed, bank[0])
        repeated, _ = replay(factory, seed, bank[0])
        alternate, _ = replay(factory, seed, bank[4])
        if not all(np.array_equal(a, b) for x, y in zip(first, repeated, strict=True) for a, b in zip(x, y, strict=True)):
            raise RuntimeError("cold simulator reset and factual action replay diverged")
        if not all(np.array_equal(a, b) for x, y in zip(first[:3], alternate[:3], strict=True) for a, b in zip(x, y, strict=True)):
            raise RuntimeError("counterfactual histories differ before the action intervention")
        displacement = float(np.linalg.norm(first[-1][1][:2] - alternate[-1][1][:2]))
        if displacement <= 5.0 or np.array_equal(first[-1][0], alternate[-1][0]):
            raise RuntimeError("alternate actions did not change the rendered state")
        outputs.append({"seed": seed, "exact_replay": True, "shared_prefix": True,
                        "final_agent_distance_pixels": displacement, "frame_shape": list(first[-1][0].shape)})
    return outputs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    factory = load_push(args.source)
    result = qualify(factory)
    with args.output.open("x") as output:
        json.dump(result, output, allow_nan=False, indent=2)
        output.write("\n")


if __name__ == "__main__":
    main()
