"""Pass isolated repair proposals to a same-input planner and grade the sealed choices."""

import argparse
from collections import defaultdict
from itertools import product
import json
import math
import os
from pathlib import Path
import random
from statistics import mean, quantiles
import subprocess
from time import monotonic_ns

from campaign import FAMILIES, SEEDS, check_edit, digest, encoded

HELDOUT = "d54ff8b69223808f77432be1ee656e2722be73a7dbeec7e5d343a8bbe1540843"
EDITORS = ("grammar", "masked")
PLANNERS = ("tabular", "latent")
ARMS = (*EDITORS, "tabular_all", "latent_all", "tabular_shortlist", "latent_shortlist")
DEADLINE = 1_000_000


def checked(path, expected):
    raw = path.read_bytes()
    if digest(raw) != expected:
        raise ValueError(f"frozen artifact changed: {path.name}")
    return raw


def save(path, data):
    with path.open("xb") as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    path.chmod(0o400)
    return digest(data)


def json_save(path, value):
    return save(path, encoded(value) + b"\n")


def get_manifest(campaign):
    manifest = json.loads(checked(campaign / "manifest.json", HELDOUT))
    checked(FAMILIES / "reference.py", manifest["oracle_sha256"])
    return manifest


def config(campaign, manifest, study, arm, seed):
    name = f"{study}-{arm}-{seed}.json"
    return campaign / "configs" / name, manifest["configs"][name]


def invoke(binary, source):
    call = subprocess.run([
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
        "--ro-bind", "/usr", "/usr", "--symlink", "/usr/lib64", "/lib64",
        "--ro-bind", str(binary), "/entry", "--ro-bind", str(source), "/config.json",
        "--remount-ro", "/", "--chdir", "/", "--", "/entry", "/config.json",
    ], stdin=subprocess.DEVNULL, capture_output=True, timeout=50)
    if call.returncode or call.stderr:
        raise RuntimeError(f"candidate failed for {source.name}: {call.stderr[:1000]!r}")
    return call.stdout


def legal_programs(template):
    assert len(template) in (2, 8) and template.count(None) == 2
    return [list(program) for program in product(
        *(range(3) if value is None else (value,) for value in template))]


def edit_queries(cases, proposals):
    for edit, grammar, mask in zip(cases, proposals["grammar"], proposals["masked"], strict=True):
        assert edit["id"] == grammar["id"] == mask["id"]
        item = edit["input"]
        programs = legal_programs(item["template"])
        shortlist = sorted({programs.index(guess["program"]) for guess in (grammar, mask)})
        yield {"id": edit["id"], "world": item["world"], "history": [item["start"]],
               "history_actions": [], "goal": item["goal"], "programs": programs,
               "shortlist": shortlist}


def run(campaign, binary, output):
    manifest = get_manifest(campaign)
    binary = binary.resolve(strict=True)
    binary_hash = digest(binary.read_bytes())
    output.mkdir(mode=0o700)
    files = {}
    for offset, seed in enumerate(SEEDS):
        projections, edit_predictions = {}, {}
        editor_order = EDITORS if offset % 2 == 0 else EDITORS[::-1]
        planner_order = PLANNERS if offset % 2 == 0 else PLANNERS[::-1]
        for arm in editor_order:
            path, pin = config(campaign, manifest, "editing", arm, seed)
            projections[arm] = json.loads(checked(path, pin))
            result = invoke(binary, path)
            name = f"result-editing-{arm}-{seed}.json"
            files[name] = save(output / name, result)
            edit_predictions[arm] = json.loads(result)["result"]["predictions"]
        queries = projections["grammar"]["workload"]["queries"]
        assert queries == projections["masked"]["workload"]["queries"]
        full = list(edit_queries(queries, edit_predictions))
        for arm in planner_order:
            path, pin = config(campaign, manifest, "planning", arm, seed)
            planning = json.loads(checked(path, pin))
            workload = planning["workload"]
            workload["study"] = "repair_planning"
            workload["queries"] = full
            name = f"input-ranking-{arm}-{seed}.json"
            files[name] = json_save(output / name, planning)
            name = f"result-ranking-{arm}-{seed}.json"
            files[name] = save(output / name, invoke(binary, output / f"input-ranking-{arm}-{seed}.json"))
    assert digest(binary.read_bytes()) == binary_hash
    json_save(output / "freeze.json", {"original_manifest_sha256": HELDOUT,
                                      "binary_sha256": binary_hash, "files": files})


def load_run_file(output, files, group, arm, seed):
    name = f"{group}-{arm}-{seed}.json"
    return json.loads(checked(output / name, files[name]))


def read_predictions(run, cfg):
    assert run["schema"] == cfg["schema"] and run["seed"] == cfg["seed"]
    assert run["data_sha256"] == cfg["data_sha256"] and run["device"] == "candle-cpu"
    result = run["result"]
    assert (result["study"], result["arm"]) == (cfg["workload"]["study"], cfg["workload"]["arm"])
    assert [row["id"] for row in result["predictions"]] == [row["id"] for row in cfg["workload"]["queries"]]
    return result["predictions"]


def check_rank(row, indices, query):
    assert row["id"] == query["id"] and len(row["scores"]) == len(indices)
    assert all(math.isfinite(x) and 0 <= x <= 1.000001 for x in row["scores"])
    assert row["choice"] == max(zip(indices, row["scores"], strict=True), key=lambda pair: pair[1])[0]
    elapsed = row["elapsed_ns"]
    assert type(elapsed) is int and elapsed >= 0


def weighted(groups):
    return mean(mean(scores) for scores in groups.values())


def grade(campaign, output, target):
    manifest = get_manifest(campaign)
    freeze = json.loads((output / "freeze.json").read_bytes())
    files = freeze["files"]
    assert freeze["original_manifest_sha256"] == HELDOUT and len(files) == 30
    truth = json.loads(checked(campaign / "sealed-answer-key.json", manifest["sealed_sha256"]))["editing"]
    seeds, timings = {}, {}
    max_matrix_effect = 0.
    for seed in SEEDS:
        configs = {}
        edits, rankings = {}, {}
        for arm in EDITORS:
            path, pin = config(campaign, manifest, "editing", arm, seed)
            configs[arm] = json.loads(checked(path, pin))
            edits[arm] = read_predictions(load_run_file(output, files, "result-editing", arm, seed), configs[arm])
        original = configs["grammar"]["workload"]["queries"]
        assert configs["masked"]["workload"]["queries"] == original
        inputs = list(edit_queries(original, edits))
        for arm in PLANNERS:
            settings = load_run_file(output, files, "input-ranking", arm, seed)
            path, pin = config(campaign, manifest, "planning", arm, seed)
            authentic = json.loads(checked(path, pin))
            authentic["workload"]["queries"] = inputs
            authentic["workload"]["study"] = "repair_planning"
            assert settings == authentic
            rankings[arm] = read_predictions(load_run_file(output, files, "result-ranking", arm, seed), settings)
        values = {arm: defaultdict(list) for arm in (*ARMS, "oracle_two", "oracle_all")}
        times = {arm: [] for arm in ARMS}
        within = {arm: defaultdict(list) for arm in ARMS}
        losses, rescues, duplicates = 0, 0, 0
        decisions = []
        for index, (edit, item, answer) in enumerate(zip(original, inputs, truth, strict=True)):
            ident = item["id"]
            assert ident == edit["id"] == answer["id"]
            stratum = f"{answer['partition']}/{answer['horizon']}"
            pool = item["programs"]
            candidates = item["shortlist"]
            duplicates += len(candidates) == 1
            gains = []
            for program in pool:
                valid, result = check_edit(edit, answer, {"program": program})
                assert valid
                gains.append(result)
            values["oracle_two"][stratum].append(max(gains[i] for i in candidates))
            values["oracle_all"][stratum].append(max(gains))
            picks = {arm: pool.index(edits[arm][index]["program"]) for arm in EDITORS}
            proposed_ns = {arm: edits[arm][index]["elapsed_ns"] for arm in EDITORS}
            assert all(type(v) is int and v >= 0 for v in proposed_ns.values())
            proposal_pair_cost = sum(proposed_ns.values())
            for arm in PLANNERS:
                row = rankings[arm][index]
                check_rank(row["full"], range(9), item)
                check_rank(row["shortlist"], candidates, item)
                max_matrix_effect = max(max_matrix_effect, max(
                    abs(value - row["full"]["scores"][i])
                    for i, value in zip(candidates, row["shortlist"]["scores"], strict=True)))
                full, shortlist = f"{arm}_all", f"{arm}_shortlist"
                picks[full] = row["full"]["choice"]
                picks[shortlist] = row["shortlist"]["choice"]
                proposed_ns[full] = row["full"]["elapsed_ns"]
                proposed_ns[shortlist] = proposal_pair_cost + row["shortlist"]["elapsed_ns"]
            base, hybrid = gains[picks["grammar"]], gains[picks["latent_shortlist"]]
            losses += hybrid < base
            rescues += hybrid > base
            order = ARMS[index % len(ARMS):] + ARMS[:index % len(ARMS)]
            clocks = {}
            for arm in order:
                program = {"program": pool[picks[arm]]}
                started = monotonic_ns()
                valid, score = check_edit(edit, answer, program)
                verifier_ns = monotonic_ns() - started
                assert valid and score == gains[picks[arm]]
                clocks[arm] = verifier_ns
                total = proposed_ns[arm] + verifier_ns
                times[arm].append(total)
                values[arm][stratum].append(score)
                within[arm][stratum].append(score if total <= DEADLINE else 0.)
            decisions.append({"id": ident, "validation_ns": clocks})
        timings[str(seed)] = decisions
        seeds[str(seed)] = {
            "accuracy": {arm: weighted(groups) for arm, groups in values.items()},
            "deadline_accuracy": {arm: weighted(groups) for arm, groups in within.items()},
            "p95_ns": {arm: quantiles(clock, n=20, method="inclusive")[-1] for arm, clock in times.items()},
            "duplicate_proposals": duplicates, "latent_rescues_over_grammar": rescues,
            "latent_losses_to_grammar": losses,
            "strata_accuracy": {arm: {name: mean(scores) for name, scores in groups.items()}
                                for arm, groups in values.items()},
        }
    assert max_matrix_effect < 1e-6
    first = next(iter(seeds.values()))
    summary = {metric: {arm: mean(seed[metric][arm] for seed in seeds.values()) for arm in first[metric]}
               for metric in ("accuracy", "deadline_accuracy", "p95_ns")}
    effects = {}
    rng = random.Random(89)
    draws = [rng.choices(tuple(seeds), k=len(seeds)) for _ in range(10_000)]
    for arm in ARMS:
        if arm == "latent_shortlist":
            continue
        delta = {n: seed["deadline_accuracy"]["latent_shortlist"] - seed["deadline_accuracy"][arm]
                 for n, seed in seeds.items()}
        distribution = sorted(mean(delta[n] for n in draw) for draw in draws)
        effects[arm] = {"delta": mean(delta.values()), "low": distribution[249], "high": distribution[9749]}
    json_save(target, {
        "schema": "violet-x07-repair-handoff-v1", "frozen": freeze, "cases": len(truth),
        "historical_deadline_ns": DEADLINE, "summary": summary, "per_seed": seeds,
        "timings": timings, "shortlist_score_max_absolute_delta": max_matrix_effect,
        "paired_deadline_deltas": effects,
        "diagnostic_gate": all(effect["low"] > 0 for effect in effects.values()),
        "grader_sha256": digest(Path(__file__).read_bytes()),
    })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("run", "grade"))
    for name in ("campaign", "binary_or_raw", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    (run if args.mode == "run" else grade)(args.campaign, args.binary_or_raw, args.output)


if __name__ == "__main__":
    main()
