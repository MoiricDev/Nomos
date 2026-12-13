#!/usr/bin/env python3
"""Release the capacity-matched finite-world corpus under the frozen protocol."""
from collections import Counter, defaultdict
from hashlib import sha256
from itertools import product
from pathlib import Path
import argparse
import json

from audit import MECHANISMS, PUBLIC_KEYS, claim_partition, replay, step, verify_boundary_replays
from fixtures.reference import reference_step

CAPACITIES = (3, 5, 7)
STANDARD = ("aa", "ab", "ba", "bb", "cc")
COMPOSITIONS = ("ac", "bc", "ca", "cb")
LONGER = ("abccabaa", "caabcbab", "bcaacabb")
MATCHED = ("train", "validation", "iid")
PARTITIONS = (*MATCHED, "compositional", "novel_object", "long_horizon", "shifted_environment")


def serialize(value):
    return json.dumps(value, separators=(",", ":"), sort_keys=True, ensure_ascii=True)


def digest(value):
    return sha256(value.encode("utf-8")).hexdigest()


def rank(group):
    return digest(f"violet-transition-release-v1:{group}"), group


def group_programs(mechanism, capacity, templates, *, shifted=False):
    spec = MECHANISMS[mechanism]
    family = (mechanism, capacity, shifted)
    initial_states = tuple(product(range(capacity + 1), spec["hidden"]))
    by_program = {}
    for template in templates:
        actions = tuple(spec["actions"]["abc".index(letter)] for letter in template)
        groups = defaultdict(list)
        for initial in initial_states:
            states = replay(step, family, initial, actions)
            expected = replay(reference_step, family, initial, actions)
            if states != expected:
                raise ValueError(f"independent replay mismatch for {family}/{template}/{initial}")
            visible = [state[0] for state in states]
            if shifted:
                regular = replay(reference_step, (mechanism, capacity, False), initial, actions)
                if visible == [state[0] for state in regular]:
                    continue
            group = digest(serialize([mechanism, capacity, actions, visible[0]]))
            groups[group].append((family, actions, states, visible))
        by_program[template] = groups
    return by_program


def select_world(mechanism, capacity):
    regular = group_programs(mechanism, capacity, STANDARD + COMPOSITIONS + LONGER)
    shifted = group_programs(mechanism, capacity, STANDARD, shifted=True)
    changed = {}
    for groups in shifted.values():
        if groups:
            key = min(groups, key=rank)
            changed[key] = groups[key]
    changed_keys = sorted(changed, key=rank)[:3]
    if not changed_keys:
        raise ValueError(f"no changed-rule witness for {mechanism}/{capacity}")
    assigned = {split: {} for split in PARTITIONS}
    assigned["shifted_environment"] = {key: changed[key] for key in changed_keys}
    matched_counts, unused = {}, 0
    for template in STANDARD:
        groups = regular[template]
        available = sorted(groups.keys() - assigned["shifted_environment"].keys(), key=rank)
        if len(available) > len(MATCHED):
            novel = available.pop(0)
            assigned["novel_object"][novel] = groups[novel]
        per_split = len(available) // len(MATCHED)
        if per_split < 1:
            raise ValueError(f"not enough distinct groups for {mechanism}/{capacity}/{template}")
        for index, split in enumerate(MATCHED):
            selected = available[index * per_split:(index + 1) * per_split]
            assigned[split].update((key, groups[key]) for key in selected)
        matched_counts[template] = per_split
        unused += len(available) - per_split * len(MATCHED)

    for split, templates in (("compositional", COMPOSITIONS), ("long_horizon", LONGER)):
        assigned[split] = {key: rows for template in templates for key, rows in regular[template].items()}
    return assigned, matched_counts, unused


def write_world(evaluator, candidates, split, group, rows):
    mechanism, capacity, _ = rows[0][0]
    aliases = MECHANISMS[mechanism]["aliases"]
    objects = (f"{mechanism}-unseen", f"{mechanism}-unseen-relabeled")
    if split != "novel_object":
        objects = (f"{mechanism}-primary", f"{mechanism}-relabeled")
    for family, actions, states, visible in rows:
        spellings = (actions, tuple(aliases[action] for action in actions))
        for object_id, sample in product(objects, spellings):
            public = dict(mechanism=mechanism, limit=capacity, object=object_id,
                          actions=sample, observations=visible)
            if public.keys() != PUBLIC_KEYS:
                raise ValueError("candidate projection changed")
            candidates.add(serialize(public))
            evaluator.write(serialize(dict(split=split, family=family, replay=states,
                                           canonical_actions=actions, group=group, payload=public)) + "\n")


def verify_transitions():
    count = 0
    verify_boundary_replays()
    for mechanism, capacity, shifted in product(sorted(MECHANISMS), CAPACITIES, (False, True)):
        spec = MECHANISMS[mechanism]
        states = set(product(range(capacity + 1), spec["hidden"]))
        family = (mechanism, capacity, shifted)
        for state, action in product(sorted(states), spec["actions"]):
            expected = reference_step(*family, state, action)
            if expected not in states or step(*family, state, action) != expected:
                raise ValueError(f"one-step oracle mismatch for {family}/{state}/{action}")
            count += 1
    return count


def release(output):
    transitions = verify_transitions()
    candidates = {split: set() for split in PARTITIONS}
    group_partitions, matched = {}, {}
    counts = {split: Counter() for split in PARTITIONS}
    unused = 0
    output.mkdir()
    with (output / "evaluator.jsonl").open("x", encoding="utf-8") as evaluator:
        for mechanism, capacity in product(sorted(MECHANISMS), CAPACITIES):
            assignments, matched_counts, unassigned = select_world(mechanism, capacity)
            matched[f"{mechanism}/{capacity}"] = matched_counts
            unused += unassigned
            for split, groups in assignments.items():
                for group, rows in groups.items():
                    claim_partition(group_partitions, group, split)
                    write_world(evaluator, candidates[split], split, group, rows)
                    counts[split]["groups"] += 1
                    counts[split]["evaluator_traces"] += len(rows) * 4
                    counts[split]["replayed_steps"] += sum(len(row[1]) for row in rows) * 4
    for split, payloads in candidates.items():
        counts[split]["candidate_payloads"] = len(payloads)
        (output / f"{split}.jsonl").write_text("\n".join(sorted(payloads)) + "\n", encoding="utf-8")
    hashes = {file.name: sha256(file.read_bytes()).hexdigest()
              for file in sorted(output.glob("*.jsonl"))}
    audit = dict(schema=1, capacities=CAPACITIES, exhaustive_one_step=transitions, boundary_replays=6,
                 canonical_cross_split_collisions=0, matched_groups_by_mechanism_capacity_and_program=matched,
                 unassigned_regular_groups=unused, conditions=counts, export_sha256=hashes)
    (output / "audit.json").write_text(json.dumps(audit, indent=2, sort_keys=True) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory for public projections and evaluator truth")
    release(parser.parse_args().output)
