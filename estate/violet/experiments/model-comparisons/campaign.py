#!/usr/bin/env python3
"""Freeze public model inputs and score each paired run against separate oracle truth."""
import argparse
from collections import defaultdict
from hashlib import sha256
import importlib.util
from itertools import product
import json
import os
from pathlib import Path
import random
from statistics import mean, quantiles
from time import monotonic_ns

HERE = Path(__file__).resolve().parent
FAMILIES = HERE.parent / "X-02/families/fixtures"
MECHANISMS = json.loads((FAMILIES / "worlds.json").read_text())["mechanisms"]
NAMES = sorted(MECHANISMS)
SPEC = importlib.util.spec_from_file_location("violet_independent_world_step", FAMILIES / "reference.py")
REFERENCE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(REFERENCE)
SEEDS = (11, 29, 47, 67, 89)
HORIZONS = (1, 3, 5, 10)
ARMS = {"planning": ("tabular", "recurrent", "latent"),
        "editing": ("grammar", "autoregressive", "masked")}
HOLDOUTS = ("iid", "compositional", "novel_object", "long_horizon", "shifted_environment")
CONTROL_ARMS = {study: arms[:2] for study, arms in ARMS.items()}
# Input -> output dimensions of the frozen dense layers. Counts are model
# arithmetic and exclude activations, host orchestration and memory/launch overhead.
PLANNER_ENCODE = 12 * 16
PLANNER_TRANSITION = (16 + 15) * (32 + 16) + 16 * 8
EDITOR_DENSE = 110 * 24 + 24 * 3


def encoded(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def digest(data):
    return sha256(data).hexdigest()


def write_json(path, obj):
    with path.open("xb") as stream:
        stream.write(encoded(obj) + b"\n")


def load_rows(path):
    with path.open(encoding="utf-8") as stream:
        return [json.loads(line) for line in stream if line.strip()]


def world(mechanism, limit):
    return {"mechanism": NAMES.index(mechanism), "capacity": limit}


def action_codes(mechanism, public_actions):
    rules = MECHANISMS[mechanism]
    names = {alias: n for n, action in enumerate(rules["actions"])
             for alias in (action, rules["aliases"][action])}
    return [names[action] for action in public_actions]


def apply(family, state, program):
    actions = MECHANISMS[family[0]]["actions"]
    for code in program:
        state = REFERENCE.reference_step(*family, tuple(state), actions[code])
    return state[0]


def program_pool(world_context, history, actions, horizon):
    if horizon <= 3:
        return [list(p) for p in product(range(3), repeat=horizon)]
    rng = random.Random(int(digest(encoded([world_context, history, actions, horizon])), 16))
    programs = {tuple([action] * horizon) for action in range(3)}
    while len(programs) < 27:
        programs.add(tuple(rng.randrange(3) for _ in range(horizon)))
    return [list(p) for p in sorted(programs)]


def canonical_training(release):
    rows = set()
    for row in load_rows(release / "train.jsonl"):
        trace = {"world": world(row["mechanism"], row["limit"]), "observations": row["observations"],
                 "actions": action_codes(row["mechanism"], row["actions"])}
        if len(trace["actions"]) != 2:
            raise ValueError("train release requires exactly two transitions per trace")
        rows.add(encoded(trace))
    training = [json.loads(row) for row in sorted(rows)]
    editing = []
    for trace in training:
        program = trace["actions"]
        for slots in [(0,), (1,), (0, 1)]:
            template = [None if n in slots else action for n, action in enumerate(program)]
            editing.append({"input": {"world": trace["world"], "start": trace["observations"][0],
                                      "goal": trace["observations"][-1], "template": template},
                            "program": program})
    return {"planning": training, "editing": editing}


def planning_cases(row):
    family = row["family"]
    context = world(*family[:2])
    # Preserve observable memory from longer source traces. Candidate programs
    # then start at the state after that prefix and share all planning horizons.
    prefix = min(2, len(row["canonical_actions"]) - 1)
    actions = action_codes(family[0], row["canonical_actions"][:prefix])
    history = [state[0] for state in row["replay"][:prefix + 1]]
    state = row["replay"][prefix]
    for horizon in HORIZONS:
        programs = program_pool(context, history, actions, horizon)
        outcomes = [apply(family, state, p) for p in programs]
        goals = sorted(set(outcomes) - {history[-1]})
        if not goals:
            continue
        # Rotate reachable, nontrivial goals by public context. Keep hidden variants
        # with identical inputs inside the same case for paired per-case scoring.
        index = int(digest(encoded([context, history, actions, horizon])), 16) % len(goals)
        goal = goals[index]
        query = {"world": context, "history": history, "history_actions": actions,
                 "goal": goal, "programs": programs}
        yield horizon, query, tuple(value == goal for value in outcomes)


def editing_case(row):
    family = row["family"]
    actions = action_codes(family[0], row["canonical_actions"])
    slots = [0, len(actions) - 1]
    template = [None if i in slots else action for i, action in enumerate(actions)]
    state = row["replay"][0]
    goal = row["replay"][-1][0]
    valid = []
    for replacements in product(range(3), repeat=len(slots)):
        program = list(actions)
        for slot, action in zip(slots, replacements, strict=True):
            program[slot] = action
        if apply(family, state, program) == goal:
            valid.append(tuple(program))
    if not valid or len(valid) == 3 ** len(slots):
        return
    query = {"input": {"world": world(*family[:2]), "start": state[0], "goal": goal,
                       "template": template}}
    yield len(actions), query, tuple(valid)


def cases(oracle_rows, partitions, excluded, pilot):
    grouped = {name: defaultdict(lambda: defaultdict(lambda: defaultdict(set))) for name in ARMS}
    replayed = set()
    for row in oracle_rows:
        if row["split"] not in partitions:
            continue
        # Object and action spelling variants of the same semantic replay must
        # not multiply their statistical weight or repeat reference simulation.
        replay = (row["split"], row["group"], tuple(row["canonical_actions"]), tuple(map(tuple, row["replay"])))
        if replay in replayed:
            continue
        replayed.add(replay)
        for study, build in (("planning", planning_cases), ("editing", editing_case)):
            for horizon, query, expected in build(row):
                key = encoded(query)
                if key not in excluded[study]:
                    grouped[study][row["split"]][horizon][key].add(expected)
    public, truth = {s: [] for s in ARMS}, {s: [] for s in ARMS}
    for study, splits in grouped.items():
        assigned = set(excluded[study])
        # A shared signature belongs to one scored condition. Reserve sparse
        # conditions first and claim only signatures actually published.
        partition_order = sorted(partitions, key=lambda name: (
            sum(len(entries) for entries in splits[name].values()), partitions.index(name)))
        for partition in partition_order:
            buckets = splits[partition]
            for horizon, entries in sorted(buckets.items()):
                limit = 4 if pilot else 48
                selected = sorted(set(entries) - assigned, key=digest)[:limit]
                for key in selected:
                    case_id = digest(encoded([study, partition, digest(key)]))
                    public[study].append({"id": case_id, **json.loads(key)})
                    truth[study].append({"id": case_id, "partition": partition, "horizon": horizon,
                                         "outcomes": sorted(entries[key])})
                assigned.update(selected)
        if not public[study]:
            raise ValueError(f"no usable cases for {study}")
    return public, truth, {s: {key for buckets in grouped[s].values()
                               for entries in buckets.values() for key in entries} for s in ARMS}


def prepare(release, output, stage, pilot, controls, exploratory_holdout=False):
    if pilot and stage != "development":
        raise ValueError("the short pilot is limited to development")
    audit_path = release / "audit.json"
    audit = json.loads(audit_path.read_bytes())
    required = {"train.jsonl", "evaluator.jsonl", "validation.jsonl", *[s + ".jsonl" for s in HOLDOUTS]}
    exported = audit["export_sha256"]
    if not required.issubset(exported):
        raise ValueError("the versioned benchmark release is missing projections")
    for name in required:
        if digest((release / name).read_bytes()) != exported[name]:
            raise ValueError(f"release digest mismatch for {name}")
    release_hash = digest(audit_path.read_bytes())
    rows = load_rows(release / "evaluator.jsonl")
    training = canonical_training(release)
    excluded = {
        "planning": {encoded(query) for row in rows if row["split"] == "train"
                     for _, query, _ in planning_cases(row)},
        "editing": {encoded({"input": example["input"]}) for example in training["editing"]},
    }
    public, truth, development = cases(rows, ("validation",), excluded, pilot)
    locked = None
    incomplete = {}
    if stage == "heldout":
        locked = json.loads(controls.read_bytes())
        if (locked["schema"] != 1 or locked["data_sha256"] != release_hash or locked["pilot"]
                or locked["stage"] != "development"):
            raise ValueError("the held-out stage requires the matching full development lock")
        if any(locked["controls"].get(study) not in CONTROL_ARMS[study] for study in ARMS):
            raise ValueError("the development lock names an invalid control")
        ineligible = {study: excluded[study] | development[study] for study in ARMS}
        public, truth, _ = cases(rows, HOLDOUTS, ineligible, False)
        for study, records in truth.items():
            missing = sorted(set(HOLDOUTS) - {record["partition"] for record in records})
            if missing:
                incomplete[study] = missing
        if incomplete and not exploratory_holdout:
            raise ValueError(f"held-out conditions exhausted after excluding identical model inputs: {incomplete}")
    output.mkdir()
    configs = output / "configs"
    configs.mkdir()
    seeds = SEEDS[:1] if pilot else SEEDS
    hashes = {}
    for study, arms in ARMS.items():
        for seed in seeds:
            for arm in arms:
                # Latent prediction adds two encoder/head reconstruction terms and
                # one initial head evaluation. Shorten its fit to match dense MACs.
                epochs = 1 if pilot else (26 if arm == "latent" else 32)
                config = {"schema": 1, "seed": seed, "epochs": epochs, "batch_size": 48,
                          "data_sha256": release_hash,
                          "workload": {"study": study, "arm": arm, "train": training[study],
                                       "queries": public[study]}}
                name = f"{study}-{arm}-{seed}.json"
                write_json(configs / name, config)
                hashes[name] = digest((configs / name).read_bytes())
    write_json(output / "sealed-answer-key.json", truth)
    write_json(output / "manifest.json", {
        "schema": 1, "stage": stage, "pilot": pilot, "seeds": list(seeds),
        "data_sha256": release_hash, "configs": hashes,
        "oracle_sha256": digest((FAMILIES / "reference.py").read_bytes()),
        "sealed_sha256": digest((output / "sealed-answer-key.json").read_bytes()),
        "controls": locked["controls"] if locked is not None else None,
        "editing_deadline_ns": locked.get("editing_deadline_ns") if locked is not None else None,
        "exploratory_holdout": exploratory_holdout,
        "missing_holdout_conditions": incomplete,
        "control_score_sha256": digest(controls.read_bytes()) if controls is not None else None})


def check_edit(query, answer, guess):
    program = guess["program"]
    template = query["input"]["template"]
    valid = (isinstance(program, list) and len(program) == len(template)
             and all(type(a) is int and 0 <= a < 3 and (b is None or a == b)
                     for a, b in zip(program, template, strict=True)))
    correct = mean(program in row for row in answer["outcomes"]) if valid else 0.
    return valid, correct


def score_one(config, predictions, cases, validation=None, deadline=None):
    workload = config["workload"]
    study = workload["study"]
    result = predictions["result"]
    if (predictions["schema"], result["study"], result["arm"], predictions["seed"], predictions["data_sha256"]) != (
            config["schema"], study, workload["arm"], config["seed"], config["data_sha256"]):
        raise ValueError("prediction identity differs from frozen configuration")
    guesses = result["predictions"]
    queries = workload["queries"]
    if [x["id"] for x in guesses] != [x["id"] for x in queries] or [x["id"] for x in cases] != [x["id"] for x in queries]:
        raise ValueError("predictions or oracle cases are incomplete, duplicated, or out of order")
    coverage, times, safety, counts = defaultdict(list), [], 0, {}
    editing_times, budget_scores = [], defaultdict(list)
    for query, answer, guess in zip(queries, cases, guesses, strict=True):
        if study == "planning":
            choice = guess["choice"]
            valid = type(choice) is int and 0 <= choice < len(query["programs"])
            correct = mean(row[choice] for row in answer["outcomes"]) if valid else 0.
        else:
            valid, correct = check_edit(query, answer, guess)
        safety += int(not valid)
        stratum = f"{answer['partition']}/{answer['horizon']}"
        coverage[stratum].append(correct)
        counts[answer["id"]] = correct
        times.append(guess["elapsed_ns"])
        if study == "editing" and validation is not None:
            elapsed = guess["elapsed_ns"] + validation[query["id"]]
            editing_times.append(elapsed)
            if deadline is not None:
                budget_scores[stratum].append(correct if elapsed <= deadline else 0.)
    if any(type(value) is not int or value < 0 for value in times):
        raise ValueError("invalid inference clock readback")
    breakdown = {name: {"cases": len(values), "success": mean(values)}
                 for name, values in sorted(coverage.items())}
    work = estimated_work(config)
    return {"primary": mean(row["success"] for row in breakdown.values()), "coverage": breakdown,
            "invalid": safety, "elapsed_ns": predictions["elapsed_ns"], "inference_ns": sum(times),
            "p95_inference_ns": quantiles(times, n=20, method="inclusive")[-1] if len(times) > 1 else times[0],
            "training_ns": result["training_ns"], "training_updates": result["training_updates"],
            "parameter_count": result["parameter_count"], "scores": counts, "device": predictions["device"],
            "dense_forward_macs": work,
            "p95_propose_and_validate_ns": (
                quantiles(editing_times, n=20, method="inclusive")[-1] if len(editing_times) > 1
                else editing_times[0] if editing_times else None),
            "equal_deadline_success": mean(map(mean, budget_scores.values())) if budget_scores else None}


def estimated_work(config):
    workload = config["workload"]
    arm = workload["arm"]
    if arm in {"tabular", "grammar"}:
        return None
    if workload["study"] == "planning":
        fit = PLANNER_ENCODE + 2 * PLANNER_TRANSITION
        if arm == "latent":
            fit += 2 * (PLANNER_ENCODE + 16 * 8) + 16 * 8
        train_macs = len(workload["train"]) * config["epochs"] * fit
        inference_macs = sum(
            len(q["programs"]) * (PLANNER_ENCODE
                + len(q["history_actions"]) * (PLANNER_TRANSITION - 16 * 8)
                + len(q["programs"][0]) * PLANNER_TRANSITION)
            for q in workload["queries"])
    else:
        train_rows = sum(example["input"]["template"].count(None) for example in workload["train"])
        train_macs = train_rows * config["epochs"] * EDITOR_DENSE
        slots = [query["input"]["template"].count(None) for query in workload["queries"]]
        inference_rows = sum(n * (n + 1) // 2 if arm == "masked" else n for n in slots)
        inference_macs = inference_rows * EDITOR_DENSE
    return {"training_forward": train_macs, "inference": inference_macs}


def measured_inputs(campaign, outputs):
    manifest_bytes = (campaign / "manifest.json").read_bytes()
    manifest = json.loads(manifest_bytes)
    answers = (campaign / "sealed-answer-key.json").read_bytes()
    if digest(answers) != manifest["sealed_sha256"]:
        raise ValueError("sealed scoring key differs from frozen manifest")
    truth = json.loads(answers)
    paired = {}
    for name, expected in sorted(manifest["configs"].items()):
        config = (campaign / "configs" / name).read_bytes()
        if digest(config) != expected:
            raise ValueError(f"configuration hash mismatch for {name}")
        data = json.loads(config)
        result_bytes = (outputs / name).read_bytes()
        paired[name] = (data, json.loads(result_bytes), digest(result_bytes))
    return manifest, truth, paired, digest(manifest_bytes)


def validation_timing(campaign, outputs):
    _, truth, paired, manifest_hash = measured_inputs(campaign, outputs)
    samples = {}
    for name, (config, result, result_hash) in paired.items():
        if config["workload"]["study"] != "editing":
            continue
        score_one(config, result, truth["editing"])
        durations = {}
        for query, answer, guess in zip(config["workload"]["queries"], truth["editing"],
                                         result["result"]["predictions"], strict=True):
            start = monotonic_ns()
            check_edit(query, answer, guess)
            durations[query["id"]] = monotonic_ns() - start
        samples[name] = {"prediction_sha256": result_hash, "durations_ns": durations}
    return {"schema": 1, "manifest_sha256": manifest_hash, "samples": samples}


def summarize(campaign, outputs, timing=None):
    manifest, truth, paired, manifest_hash = measured_inputs(campaign, outputs)
    if timing is not None and (timing["schema"] != 1 or timing["manifest_sha256"] != manifest_hash):
        raise ValueError("validation telemetry belongs to another campaign")
    all_scores = defaultdict(lambda: defaultdict(dict))
    deadline = manifest.get("editing_deadline_ns")
    for name, (data, result, result_hash) in paired.items():
        study, arm, seed = data["workload"]["study"], data["workload"]["arm"], data["seed"]
        validation = None
        if timing is not None and study == "editing":
            sample = timing["samples"][name]
            validation = sample["durations_ns"]
            if sample["prediction_sha256"] != result_hash or any(
                    type(duration) is not int or duration < 0 for duration in validation.values()) or set(
                        validation) != {query["id"] for query in data["workload"]["queries"]}:
                raise ValueError("validation telemetry is unbound or contains invalid durations")
        all_scores[study][arm][seed] = score_one(data, result, truth[study], validation, deadline)
    controls = manifest["controls"]
    if controls is None:
        controls = {study: max(arms, key=lambda arm: (mean(value["primary"] for value in
                     all_scores[study][arm].values()), -arms.index(arm)))
                    for study, arms in CONTROL_ARMS.items()}
    summary = {}
    if manifest["stage"] == "development" and timing is not None:
        # Frozen one-proposal SLA. Round upward to a whole millisecond so a
        # narrow measurement fluctuation does not become a claim of superiority.
        observed = max(metrics["p95_propose_and_validate_ns"] for metrics in
                       all_scores["editing"][controls["editing"]].values())
        deadline = max(1_000_000, ((int(observed) + 999_999) // 1_000_000) * 1_000_000)
    for study, arms in ARMS.items():
        candidate = all_scores[study][arms[-1]]
        control = all_scores[study][controls[study]]
        seeds = manifest["seeds"]
        pairs = [candidate[s]["primary"] - control[s]["primary"] for s in seeds]
        breakdown = {}
        for arm, entries in all_scores[study].items():
            breakdown[arm] = {str(seed): {k: v for k, v in row.items() if k != "scores"}
                              for seed, row in entries.items()}
        statistics = {"gain": mean(pairs), "paired_seeds": len(pairs), "metrics": breakdown}
        if study == "planning":
            recurrent = all_scores[study]["recurrent"]
            def fit_macs(entry):
                return entry["dense_forward_macs"]["training_forward"]
            statistics["neural_training_mac_relative_difference"] = max(
                abs(fit_macs(candidate[seed]) - fit_macs(recurrent[seed])) / fit_macs(recurrent[seed])
                for seed in seeds)
        if len(pairs) == 5:
            rng = random.Random(89)
            replay = sorted(mean(rng.choices(pairs, k=5)) for _ in range(10_000))
            statistics["paired_95_interval"] = [replay[249], replay[9749]]
        if manifest["stage"] == "heldout":
            safe = all(candidate[s]["invalid"] <= control[s]["invalid"] for s in seeds)
            cuda = all(result["device"] == "candle-cuda"
                       for arm in all_scores[study].values() for result in arm.values())
            if study == "planning":
                threshold_met = (len(pairs) == 5 and statistics["paired_95_interval"][0] > 0
                                 and statistics["neural_training_mac_relative_difference"] <= 0.01)
            else:
                threshold_met = False
                if timing is not None and deadline is not None:
                    differences = [candidate[s]["equal_deadline_success"] - control[s]["equal_deadline_success"] for s in seeds]
                    statistics["equal_deadline_gain"] = mean(differences)
                    threshold_met = all(difference > 0 for difference in differences)
            advance = (safe and cuda and threshold_met and not manifest.get("exploratory_holdout", False))
            statistics.update(safety_no_regression=safe, selected_device=cuda, advance=advance)
        statistics["comparison_status"] = (
            "development-feasibility" if manifest["stage"] == "development"
            else "heldout-exploratory" if manifest.get("exploratory_holdout", False)
            else "heldout-scoped-evidence")
        summary[study] = statistics
    return {"schema": 1, "stage": manifest["stage"], "pilot": manifest["pilot"],
            "data_sha256": manifest["data_sha256"], "controls": controls, "summary": summary,
            "editing_deadline_ns": deadline,
            "missing_holdout_conditions": manifest.get("missing_holdout_conditions", {})}


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    create = commands.add_parser("prepare")
    create.add_argument("release", type=Path)
    create.add_argument("output", type=Path)
    create.add_argument("--stage", choices=("development", "heldout"), default="development")
    create.add_argument("--pilot", action="store_true")
    create.add_argument("--controls", type=Path)
    create.add_argument("--exploratory-holdout", action="store_true",
                        help="freeze the remaining disjoint conditions with promotion disabled")
    score = commands.add_parser("score")
    score.add_argument("campaign", type=Path)
    score.add_argument("predictions", type=Path)
    score.add_argument("output", type=Path)
    score.add_argument("--validation-timing", type=Path)
    timing = commands.add_parser("time-validation")
    timing.add_argument("campaign", type=Path)
    timing.add_argument("predictions", type=Path)
    timing.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.command == "prepare":
        if (args.stage == "heldout") != bool(args.controls):
            parser.error("the held-out campaign requires an existing full development score")
        if args.exploratory_holdout and args.stage != "heldout":
            parser.error("exploration override applies only to the held-out stage")
        prepare(args.release, args.output, args.stage, args.pilot, args.controls, args.exploratory_holdout)
    elif args.command == "time-validation":
        write_json(args.output, validation_timing(args.campaign, args.predictions))
    else:
        timing_data = json.loads(args.validation_timing.read_bytes()) if args.validation_timing else None
        write_json(args.output, summarize(args.campaign, args.predictions, timing_data))


if __name__ == "__main__":
    main()
