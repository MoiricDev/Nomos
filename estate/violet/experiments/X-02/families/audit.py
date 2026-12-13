#!/usr/bin/env python3
"""Generate and audit the frozen finite-world corpus."""
from collections import Counter
from hashlib import sha256
from itertools import product
import json
from pathlib import Path
import sys

from fixtures.reference import reference_step

HERE = Path(__file__).resolve().parent
WORLD = json.loads((HERE / "fixtures/worlds.json").read_text())
MECHANISMS, SPLITS = WORLD["mechanisms"], WORLD["splits"]
PUBLIC_KEYS = {"mechanism", "limit", "object", "actions", "observations"}
LETTERS = "abc"


def step(mechanism, limit, shifted, state, action):
    visible, hidden = state
    match mechanism, action:
        case "reservoir", "reverse":
            return visible, hidden ^ 1
        case "reservoir", _:
            advance = {"raise": (1, -1), "take": (-1 - shifted, 1 + shifted)}
            proposed = visible + advance[action][hidden]
            return sorted((0, proposed, limit))[1], hidden
        case "escrow", "deposit":
            return visible, (1, 2, 2)[hidden]
        case "escrow", "cancel":
            return visible, 0
        case "escrow", "commit":
            room = limit - visible
            if hidden <= room:
                return visible + hidden, 0
            return state if shifted else (limit, 0)
        case "rotor", "brake":
            return visible, 0
        case "rotor", "coast":
            return (visible + hidden) % (limit + 1), hidden
        case "rotor", "turn":
            speed = (1, 2, 0)[hidden]
            distance = hidden if shifted else speed
            return (visible + distance) % (limit + 1), speed
        case _:
            raise ValueError((mechanism, action))


def replay(transition, family, initial, actions):
    states = [initial]
    for action in actions:
        states.append(transition(*family, states[-1], action))
    return states


def objects_for(mechanism, condition):
    if condition["object"] == "novel":
        return (f"{mechanism}-unseen", f"{mechanism}-unseen-relabeled")
    return (f"{mechanism}-primary", f"{mechanism}-relabeled")


def validate_design():
    train = SPLITS["train"]
    train_templates = set(train["templates"])
    combinations = set(SPLITS["compositional"]["templates"])
    assert SPLITS["iid"]["templates"] == train["templates"]
    assert train_templates.isdisjoint(combinations)
    assert set("".join(combinations)) == set("".join(train_templates))
    for mechanism in MECHANISMS:
        assert set(objects_for(mechanism, train)).isdisjoint(
            objects_for(mechanism, SPLITS["novel_object"]))
    assert all(len(template) == 8 for template in SPLITS["long_horizon"]["templates"])
    assert all(len(template) == 2 for template in train_templates)
    assert sum(config["shifted"] for config in SPLITS.values()) == 1
    assert SPLITS["shifted_environment"]["shifted"]


def verify_boundary_replays():
    fixture = json.loads((HERE / "fixtures/luna-response.json").read_text())
    assert fixture["oracle"] + "\n" == (HERE / "fixtures/reference.py").read_text()
    seen = set()
    for known in fixture["replays"]:
        family = (known["mechanism"], known["limit"], known["shifted"])
        seen.add((family[0], family[2]))
        expected = list(map(tuple, known["states"]))
        for transition in (step, reference_step):
            assert replay(transition, family, tuple(known["initial"]), known["actions"]) == expected
    assert seen == set(product(MECHANISMS, [False, True]))


def claim_partition(registry, key, split):
    assigned = registry.setdefault(key, split)
    if assigned != split:
        raise ValueError(f"cross-split collision between {assigned} and {split}: {key!r}")


def generate():
    validate_design()
    verify_boundary_replays()
    families, payload_groups = {}, {}
    truth, candidates, coverage, catalog = [], {}, {}, set()
    shift_witnesses = Counter()
    partial_observability = set()
    for split, config in SPLITS.items():
        limit, shifted = config["limit"], config["shifted"]
        audit = Counter()
        for mechanism, world in MECHANISMS.items():
            family = (mechanism, limit, shifted)
            claim_partition(families, family, split)
            actions, aliases = world["actions"], world["aliases"]
            states = tuple(product(range(limit + 1), world["hidden"]))
            assert len(set(actions + list(aliases.values()))) == 2 * len(actions)
            for state, action in product(states, actions):
                got = step(*family, state, action)
                assert got in states and got == reference_step(*family, state, action)
                audit["exhaustive_one_step"] += 1
                if shifted and got != reference_step(mechanism, limit, False, state, action):
                    shift_witnesses[mechanism] += 1
            object_ids = objects_for(mechanism, config)
            surfaces = [tuple(actions), tuple(aliases[action] for action in actions)]
            for template in config["templates"]:
                indices = [LETTERS.index(char) for char in template]
                canonical = tuple(actions[index] for index in indices)
                histories = {}
                for initial in states:
                    expected = replay(reference_step, family, initial, canonical)
                    observed = replay(step, family, initial, canonical)
                    assert observed == expected
                    visible = tuple(state[0] for state in observed)
                    if initial[0] in histories and histories[initial[0]] != visible:
                        partial_observability.add(mechanism)
                    histories[initial[0]] = visible
                    for object_id in object_ids:
                        for spellings in surfaces:
                            payload = dict(mechanism=mechanism, limit=limit, object=object_id,
                                           actions=[spellings[index] for index in indices],
                                           observations=visible)
                            assert payload.keys() == PUBLIC_KEYS
                            # Canonical public equivalence collapses both entity and action aliases.
                            claim_partition(payload_groups, (mechanism, limit, canonical, visible), split)
                            rendered = json.dumps(payload, sort_keys=True)
                            if rendered not in catalog:
                                candidates.setdefault(split, set()).add(rendered)
                                catalog.add(rendered)
                            truth.append(dict(split=split, family=family, replay=observed,
                                              canonical_actions=canonical, payload=payload))
                            audit["evaluator_traces"] += 1
                            audit["replayed_steps"] += len(canonical)
        audit["distinct_candidates"] = len(candidates[split])
        coverage[split] = dict(audit)
    assert set(shift_witnesses) == set(MECHANISMS)
    assert partial_observability == set(MECHANISMS)
    out = Path(sys.argv[1])
    out.mkdir()
    for partition, payloads in candidates.items():
        (out / f"{partition}.jsonl").write_text("\n".join(sorted(payloads)) + "\n")
    (out / "evaluator.jsonl").write_text("".join(json.dumps(row, sort_keys=True) + "\n" for row in truth))
    report = dict(conditions=coverage, mechanisms=sorted(MECHANISMS), family_groups=len(families),
                  alias_normalized_payload_groups=len(payload_groups), boundary_replays=6,
                  canonical_cross_split_collisions=0, shift_transition_differences=shift_witnesses,
                  partial_observability_witnessed=sorted(partial_observability))
    report["export_sha256"] = {file.name: sha256(file.read_bytes()).hexdigest()
                               for file in sorted(out.glob("*.jsonl"))}
    (out / "audit.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")


if __name__ == "__main__":
    generate()
