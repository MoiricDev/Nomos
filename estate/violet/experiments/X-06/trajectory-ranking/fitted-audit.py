"""Freeze and independently score the public X-06 fitted-control census."""

import argparse
from collections import Counter
import gzip
from hashlib import sha256
from itertools import product
import json
from pathlib import Path
import subprocess
from time import monotonic

HERE = Path(__file__).resolve().parent
ACTIONS = ("raise", "reverse", "take")
LAWS = {"immediate": (False, False), "boundary": (True, False),
        "delayed": (False, True), "combined": (True, True)}
TRAIN_LAWS = tuple(law for law in LAWS if law != "combined")
FITTED = ("edge", "n_gram", "hidden_markov")
REFERENCES = ("prefix_and_probes", "active_law_oracle")
STRATA = ("all", "matched_impossible")
DIRECTIONS = (-1, 1)
WORDS = {length: tuple(product(ACTIONS, repeat=length)) for length in range(1, 5)}
SCHEMA = "violet-x06-fitted-control-input-v2"
TRIALS_PER_LAW = 4 * len(DIRECTIONS) * (len(WORDS[3]) + len(WORDS[4])) * len(WORDS[3])


def require(condition, complaint):
    if not condition:
        raise ValueError(complaint)


def wire(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def digest(data):
    return sha256(data).hexdigest()


def file_digest(path):
    return digest(path.read_bytes())


def tagged(domain, value):
    return digest(domain.encode() + b"\x00" + wire(value))


def seal(path, data):
    with path.open("xb") as stream:
        stream.write(data)
    path.chmod(0o400)


def step(law, state, action):
    level, direction, pending = state
    boundary_flip, delayed = LAWS[law]
    if action == "reverse":
        return (level, direction, not pending) if delayed else (level, -direction, False)
    wanted = level + (direction if action == "raise" else -direction)
    visible = max(0, min(3, wanted))
    if visible != wanted and boundary_flip:
        direction = -direction
    if pending:
        direction = -direction
    return visible, direction, False


def replay(law, state, word):
    visible = [state[0]]
    for action in word:
        state = step(law, state, action)
        visible.append(state[0])
    return tuple(visible), state


def trace(word, visible):
    return {"actions": word, "observations": visible}


def reset_traces(laws, lengths):
    for law, start, sign, length in product(laws, range(4), DIRECTIONS, lengths):
        for word in WORDS[length]:
            yield trace(word, replay(law, (start, sign, False), word)[0])


def anonymous(law):
    rows = list(reset_traces((law,), (1, 2)))
    require(len(rows) == 96, "incomplete anonymous reset panel")
    return sorted(rows, key=lambda row: (
        tagged("X06-anonymous-probe-order-v1", [[row["actions"], row["observations"]]]),
        wire([row["actions"], row["observations"]]),
    ))


def future_paths(start, word, goal):
    paths = [(start,)]
    for action in word:
        paths = [(*path, next_level)
                 for path in paths for next_level in range(4)
                 if abs(next_level - path[-1]) <= int(action != "reverse")]
    return [path for path in paths if path[-1] == goal]


def build_inputs():
    training = sorted(reset_traces(TRAIN_LAWS, (1, 2, 3, 4)),
                      key=lambda row: (tagged("X06-fitted-train-v1", row), wire(row)))
    probes = {law: anonymous(law) for law in LAWS}
    queries = []
    for start, length in product(range(4), (3, 4)):
        for history in WORDS[length]:
            traces = {replay(law, (start, sign, False), history)[0]
                      for law, sign in product(LAWS, DIRECTIONS)}
            goal = int(tagged("X06-goal-v1", [start, history])[:8], 16) % 4
            for visible in sorted(traces):
                prefix = [start, history, visible]
                for future in WORDS[3]:
                    options = [
                        {"id": tagged("X06-option-v1", [prefix, goal, future, path]),
                         **trace(future, path)}
                        for path in future_paths(visible[-1], future, goal)
                    ]
                    options.sort(key=lambda item: (item["id"], wire(item)))
                    queries.append({"id": tagged("X06-fitted-query-v1", [prefix, goal, future]),
                                    "prefix": trace(history, visible), "options": options})
    require(len({query["id"] for query in queries}) == len(queries), "duplicate public query")
    return training, probes, queries


def payloads(training, probes, queries):
    for law, panel in probes.items():
        yield law, wire({"training": training, "probes": panel, "queries": queries})


def commitment(folder, training, probes, queries):
    paths = ("fitted-control-protocol.md", "probe-development-spec.md", Path(__file__).name)
    inputs = {law: {"sha256": digest(data), "bytes": len(data)}
              for law, data in payloads(training, probes, queries)}
    value = {"schema": SCHEMA, "sources": {path: file_digest(HERE / path) for path in paths},
             "training_rows": len(training), "probes_per_law": 96, "queries": len(queries),
             "realized_trials_per_law": TRIALS_PER_LAW,
             "options": sum(len(query["options"]) for query in queries),
             "empty_queries": sum(not query["options"] for query in queries), "inputs": inputs}
    seal(folder / "inputs.json", canonical(value) + b"\n")
    return value


def read_commitment(folder, training, probes, queries):
    frozen = json.loads((folder / "inputs.json").read_bytes())
    require(frozen["schema"] == SCHEMA, "invalid input commitment")
    require(all(file_digest(HERE / name) == expected
                for name, expected in frozen["sources"].items()), "frozen source changed")
    require(frozen["training_rows"] == len(training) and frozen["queries"] == len(queries),
            "frozen input counts differ")
    return frozen


def choices(raw, queries):
    parsed = json.loads(raw)
    rows = parsed["rows"]
    require(isinstance(parsed["metadata"], dict) and len(rows) == len(queries),
            "incomplete forecasts or missing metadata")
    for query, row in zip(queries, rows, strict=True):
        require(row.keys() == {"id", *FITTED} and row["id"] == query["id"],
                "forecast order or schema differs")
        allowed = {option["id"] for option in query["options"]}
        require(all(row[method] is None or row[method] in allowed for method in FITTED),
                "forecast selected an unavailable option")
    return parsed


def run_candidate(folder, binary, training, probes, queries):
    frozen = read_commitment(folder, training, probes, queries)
    command = ["/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
               "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
               "--ro-bind", "/usr", "/usr", "--symlink", "/usr/lib64", "/lib64",
               "--ro-bind", str(binary.resolve()), "/entry", "--remount-ro", "/", "--chdir", "/",
               "--", "/entry"]
    attempts = {}
    delivered = {}
    for law, data in payloads(training, probes, queries):
        input_sha = digest(data)
        require(input_sha == frozen["inputs"][law]["sha256"], "reconstructed input differs")
        if input_sha in delivered:
            attempts[law] = delivered[input_sha]
            continue
        start = monotonic()
        run = subprocess.run(command, input=data, capture_output=True, timeout=240)
        elapsed = monotonic() - start
        if run.returncode:
            seal(folder / f"{law}-failure.log", run.stderr)
            raise RuntimeError(f"offline candidate failed at {law}: {run.returncode}")
        response = choices(run.stdout, queries)
        compressed = gzip.compress(run.stdout, compresslevel=6, mtime=0)
        filename = f"{input_sha}-forecasts.json.gz"
        seal(folder / filename, compressed)
        execution = {"seconds": elapsed, "input_sha256": input_sha, "forecast_file": filename,
                         "stdout_sha256": digest(run.stdout),
                         "compressed_sha256": digest(compressed),
                         "stdout_bytes": len(run.stdout), "metadata": response["metadata"]}
        delivered[input_sha] = execution
        attempts[law] = execution
    receipt = {"schema": "violet-x06-fitted-control-candidate-v2",
               "inputs_sha256": file_digest(folder / "inputs.json"),
               "binary_sha256": file_digest(binary), "attempts": attempts,
               "distinct_executions": len(delivered),
               "candidate_seconds": sum(run["seconds"] for run in delivered.values())}
    seal(folder / "candidate.json", canonical(receipt) + b"\n")
    return receipt


def option_support(compatible, query, future):
    options = {tuple(option["observations"]): option["id"] for option in query["options"]}
    supports = {}
    for law, ends in compatible.items():
        realized = Counter(replay(law, state, future)[0] for state in ends)
        supports[law] = Counter({identifier: realized[path] for path, identifier in options.items()})
    return supports


def best(query, counts):
    return max((option["id"] for option in query["options"]), key=counts.__getitem__, default=None)


def score_candidates(folder, training, probes, queries):
    frozen = read_commitment(folder, training, probes, queries)
    receipt = json.loads((folder / "candidate.json").read_bytes())
    require(receipt["inputs_sha256"] == file_digest(folder / "inputs.json"), "candidate input changed")
    selections = {}
    decoded = {}
    for law, data in payloads(training, probes, queries):
        attempt = receipt["attempts"][law]
        input_sha = digest(data)
        require(input_sha == frozen["inputs"][law]["sha256"] == attempt["input_sha256"],
                "sealed input differs from replay")
        if input_sha in decoded:
            recorded, selections[law] = decoded[input_sha]
            require(recorded == attempt, "a repeated input points to a different forecast")
            continue
        filename = f"{input_sha}-forecasts.json.gz"
        require(attempt["forecast_file"] == filename, "forecast path differs from input digest")
        compressed = (folder / filename).read_bytes()
        raw = gzip.decompress(compressed)
        require(digest(compressed) == attempt["compressed_sha256"]
                and digest(raw) == attempt["stdout_sha256"], "forecast receipt differs")
        selections[law] = choices(raw, queries)["rows"]
        decoded[input_sha] = (attempt, selections[law])
    lex_edges = {(action, one, two) for row in training
                 for action, one, two in zip(row["actions"], row["observations"], row["observations"][1:])}
    probe_match = {law: {other for other in LAWS if probes[law] == probes[other]} for law in LAWS}
    require(probe_match == {"immediate": {"immediate", "delayed"}, "delayed": {"immediate", "delayed"},
                            "boundary": {"boundary", "combined"}, "combined": {"boundary", "combined"}},
            "anonymous probe equivalence differs from diagnostic")
    tallies = {law: {name: Counter(trials=0, **{method: 0 for method in (*FITTED, *REFERENCES)})
                     for name in STRATA} for law in LAWS}
    for index, query in enumerate(queries):
        history = query["prefix"]["actions"]
        visible = query["prefix"]["observations"]
        endpoints = {}
        for law in LAWS:
            ends = [end for sign in DIRECTIONS
                    for reported, end in [replay(law, (visible[0], sign, False), history)]
                    if reported == visible]
            if ends:
                endpoints[law] = ends
        future = query["options"][0]["actions"] if query["options"] else ()
        supports = option_support(endpoints, query, future)
        locally_legal = {option["id"] for option in query["options"]
                         if all(edge in lex_edges for edge in zip(
                             option["actions"], option["observations"], option["observations"][1:]))}
        for law, ends in endpoints.items():
            counts = supports[law]
            shared = Counter()
            for similar in probe_match[law]:
                shared.update(supports.get(similar, {}))
            row = selections[law][index]
            selected = {method: row[method] for method in FITTED}
            selected.update(prefix_and_probes=best(query, shared), active_law_oracle=best(query, counts))
            metrics = {"trials": len(ends), **{key: counts[item] for key, item in selected.items()}}
            tallies[law]["all"].update(metrics)
            if any(counts.values()) and any(not counts[item] for item in locally_legal):
                tallies[law]["matched_impossible"].update(metrics)
    require(all(law["all"]["trials"] == TRIALS_PER_LAW for law in tallies.values()),
            "realized denominator differs")
    ordinary = Counter()
    for law in TRAIN_LAWS:
        ordinary.update(tallies[law]["matched_impossible"])
    panels = {"ordinary_matched_impossible": ordinary, "combined_all": tallies["combined"]["all"]}
    comparison = {}
    for name, values in panels.items():
        control, score = max(((method, values[method]) for method in FITTED), key=lambda item: item[1])
        trials = values["trials"]
        require(trials > 0, "empty primary panel")
        delta = values["prefix_and_probes"] - score
        comparison[name] = {"counts": values, "best_fitted_method": control,
                            "probe_reference_delta": delta,
                            "oracle_delta": values["active_law_oracle"] - score,
                            "screen_met": 100 * delta >= 3 * trials}
    result = {"schema": "violet-x06-fitted-control-result-v1",
              "candidate_sha256": file_digest(folder / "candidate.json"),
              "input_commitment_sha256": file_digest(folder / "inputs.json"),
              "scorer_sha256": file_digest(Path(__file__)), "per_law": tallies, "comparison": comparison,
              "admit_learned_development": all(case["screen_met"] for case in comparison.values())}
    seal(folder / "result.json", canonical(result) + b"\n")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("freeze", "run", "score"))
    parser.add_argument("folder", type=Path)
    parser.add_argument("--binary", type=Path)
    args = parser.parse_args()
    training, probes, queries = build_inputs()
    if args.phase == "freeze":
        args.folder.mkdir(mode=0o700)
        result = commitment(args.folder, training, probes, queries)
    elif args.phase == "run":
        require(args.binary is not None, "offline candidate executable needed")
        result = run_candidate(args.folder, args.binary, training, probes, queries)
    else:
        result = score_candidates(args.folder, training, probes, queries)
    print(canonical(result).decode())


if __name__ == "__main__":
    main()
