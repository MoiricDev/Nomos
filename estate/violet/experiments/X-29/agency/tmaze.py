"""Run public pymdp T-maze cases and an adaptive expected-utility control."""

import argparse
import itertools
import json
from pathlib import Path

import jax
from jax import numpy as jnp
from jax import random as jr
import numpy as np
from pymdp.agent import Agent
from pymdp.envs import TMaze
from pymdp.envs.rollout import rollout


def scalar(value):
    return int(np.asarray(value).item())


class ExpectedUtility:
    def __init__(self, env, utility):
        location, self.outcome, self.cue = (np.asarray(tensor) for tensor in env.A)
        transition = np.asarray(env.B[0])
        np.testing.assert_array_equal(location, np.eye(5))
        np.testing.assert_array_equal(transition.max(axis=0), np.ones((5, 5)))
        np.testing.assert_array_equal(env.B[1][..., 0], np.eye(2))
        self.next_location = transition.argmax(axis=0)
        self.utility = utility

    def likelihood(self, location, outcome, cue):
        return self.outcome[outcome, location, :] * self.cue[cue, location, :]

    def values(self, location, belief, horizon):
        values = []
        for next_location in self.next_location[location]:
            expected = 0.0
            for outcome, cue in itertools.product(range(3), repeat=2):
                joint = self.likelihood(next_location, outcome, cue) * belief
                probability = joint.sum()
                if probability == 0.0:
                    continue
                future = 0.0
                if horizon > 1:
                    future = max(self.values(next_location, joint / probability, horizon - 1))
                expected += float(probability) * (self.utility[outcome] + future)
            values.append(expected)
        return values

    @staticmethod
    def first_action(values):
        best = max(values)
        return next(i for i, value in enumerate(values) if best - value <= 1e-7)

    def run(self, env, horizon, key, steps):
        carry_key, reset_key = jr.split(key, 2)
        observed, state = env.reset(reset_key)
        trace, actions, beliefs = [], [], []
        belief = np.array([0.5, 0.5])
        for tick in range(steps + 1):
            location, outcome, cue = (scalar(value) for value in observed)
            trace.append([location, outcome, cue])
            belief *= self.likelihood(location, outcome, cue)
            belief /= belief.sum()
            beliefs.append(belief.tolist())
            if tick == steps:
                break
            values = self.values(location, belief, horizon)
            if tick == 0:
                initial_values = values
            action = self.first_action(values)
            actions.append(action)
            carry_key, _, step_key = jr.split(carry_key, 3)
            observed, state = env.step(step_key, state, jnp.array([action, 0]))
        return trace, actions, beliefs, initial_values


def native_run(env, utilities, horizon, key, steps, information_gain):
    agent = Agent(
        env.A,
        env.B,
        [jnp.zeros(5), jnp.asarray(utilities), jnp.zeros(3)],
        [jnp.asarray([1.0, 0, 0, 0, 0]), jnp.asarray([0.5, 0.5])],
        policy_len=horizon,
        A_dependencies=env.A_dependencies,
        B_dependencies=env.B_dependencies,
        learn_A=False,
        learn_B=False,
        use_utility=True,
        use_states_info_gain=information_gain,
        use_param_info_gain=False,
        action_selection="deterministic",
    )
    _, info = rollout(agent, env, num_timesteps=steps, rng_key=key)
    # The source scan computes an additional action at the final observation.
    raw_observations = np.column_stack(
        [np.asarray(a).reshape(steps + 1) for a in info["observation"]]
    )
    trace = raw_observations.astype(np.int32)
    np.testing.assert_array_equal(raw_observations, trace)
    actions = np.asarray(info["action"]).reshape(steps + 1, 2)[:steps, 0]
    beliefs = np.asarray(info["qs"][1]).reshape(steps + 1, 2)
    return (
        trace.tolist(),
        actions.tolist(),
        beliefs.tolist(),
        np.asarray(info["neg_efe"])[0, 0].tolist(),
    )


def summarize(result, utilities, condition, deterministic):
    observations, actions, beliefs, values = result
    first_cue_step = next((i for i, obs in enumerate(observations) if obs[2]), None)
    arm_step = next((i for i, obs in enumerate(observations) if obs[0] in (1, 2)), None)
    plant_consistent = None
    if deterministic:
        plant_consistent = True
        for location, outcome, cue in observations:
            expected_outcome = 0 if location not in (1, 2) else 1 + (location != condition + 1)
            expected_cue = condition + 1 if location == 3 else 0
            plant_consistent &= (outcome, cue) == (expected_outcome, expected_cue)

    return {
        "first_action": actions[0],
        "first_cue_step": first_cue_step,
        "first_cue_value": None if first_cue_step is None else observations[first_cue_step][2],
        "first_arm_step": arm_step,
        "first_arm": None if arm_step is None else observations[arm_step][0],
        "first_arm_matches": None if arm_step is None else observations[arm_step][0] == condition + 1,
        "observation_oracle": plant_consistent,
        "swept_utility": sum(utilities[obs[1]] for obs in observations[1:]),
        "initial_values": values,
        "actions": actions,
        "observations": observations,
        "reward_location_beliefs": beliefs,
    }


def run_case(fields):
    case, rp, pp, cv, reward, penalty, horizon, condition, seed, steps = fields
    horizon, condition, seed, steps = map(int, (horizon, condition, seed, steps))
    utilities = [0.0, float(reward), float(penalty)]
    env = TMaze(
        reward_probability=float(rp),
        punishment_probability=float(pp),
        cue_validity=float(cv),
        reward_condition=condition,
        dependent_outcomes=False,
    )
    key = jr.PRNGKey(seed)
    control = ExpectedUtility(env, utilities)
    deterministic = float(rp) == 1.0
    arms = {
        "native": native_run(env, utilities, horizon, key, steps, True),
        "no_gain": native_run(env, utilities, horizon, key, steps, False),
        "expected_utility": control.run(env, horizon, key, steps),
    }
    expected = [0.0] * 4 + [0.0 if deterministic else 0.585]
    np.testing.assert_allclose(arms["expected_utility"][3], expected, atol=1e-6, rtol=0)
    results = {
        arm: summarize(result, utilities, condition, deterministic)
        for arm, result in arms.items()
    }
    return {"case": case, "hidden_reward_location": condition, "results": results}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture", type=Path)
    args = parser.parse_args()
    print(
        json.dumps({"jax": jax.__version__, "numpy": np.__version__, "backend": jax.default_backend()}),
        flush=True,
    )
    for line in args.fixture.read_text().splitlines():
        if line and not line.startswith("#"):
            print(json.dumps(run_case(line.split("\t")), allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
