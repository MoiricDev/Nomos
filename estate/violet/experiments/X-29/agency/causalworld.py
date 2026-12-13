"""Exercise a published CausalWorld goal intervention and matched sham."""

import json
import platform

import gym
import numpy as np
import pybullet
from causal_world.envs.causalworld import CausalWorld
from causal_world.task_generators.task import generate_task


def positions(env):
    state = env.get_current_state_variables()
    return {
        name: np.asarray(state[name]["cartesian_position"]).copy()
        for name in ("goal_block", "tool_block")
    }


def run(seed, treatment, coordinate):
    env = CausalWorld(
        task=generate_task(task_generator_id="picking"),
        enable_visualization=False,
        observation_mode="structured",
        seed=seed,
    )
    try:
        env.reset()
        before = positions(env)
        target = before["goal_block"].copy()
        if treatment:
            target[:] = [0.1, 0.1, 0.1] if coordinate == "cartesian" else [0, 0, 0.1]
        if coordinate == "cylindrical":
            x, y, z = target
            requested = [np.hypot(x, y), np.arctan2(y, x), z]
        else:
            requested = target.tolist()
        applied, observation = env.do_intervention(
            {"goal_block": {f"{coordinate}_position": requested}}
        )
        return before, positions(env), target, bool(applied), bool(np.isfinite(observation).all())
    finally:
        env.close()


def main():
    print(
        json.dumps(
            {
                "python": platform.python_version(),
                "gym": gym.__version__,
                "numpy": np.__version__,
                "bullet_api": pybullet.getAPIVersion(),
            }
        ),
        flush=True,
    )
    for coordinate in ("cartesian", "cylindrical"):
        for seed in (0, 1):
            paired_probe(seed, coordinate)


def paired_probe(seed, coordinate):
    pair = {}
    for treatment in (False, True):
        before, after, target, applied, observation_is_finite = run(seed, treatment, coordinate)
        goal_displacement = np.linalg.norm(after["goal_block"] - before["goal_block"])
        goal_matches = np.allclose(after["goal_block"], target, atol=1e-6, rtol=0)
        tool_matches = np.allclose(
            before["tool_block"], after["tool_block"], atol=1e-6, rtol=0
        )
        passed = applied and observation_is_finite and goal_matches and tool_matches
        passed = passed and (goal_displacement > 1e-6) == treatment
        pair["intervention" if treatment else "sham"] = {
            "before": {name: value.tolist() for name, value in before.items()},
            "after": {name: value.tolist() for name, value in after.items()},
            "target": target.tolist(),
            "applied": applied,
            "observation_is_finite": observation_is_finite,
            "goal_displacement": float(goal_displacement),
            "pass": bool(passed),
        }
    same_start = pair["sham"]["before"] == pair["intervention"]["before"]
    print(json.dumps({"seed": seed, "coordinate": coordinate, "same_start": same_start, "pair": pair}), flush=True)


if __name__ == "__main__":
    main()
