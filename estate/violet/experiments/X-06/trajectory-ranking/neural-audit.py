"""Run and grade the paired neural arms against the frozen fitted census."""

import argparse
from collections import Counter
import gzip
from importlib.util import module_from_spec, spec_from_file_location
import json
from pathlib import Path
import subprocess
from time import monotonic

HERE = Path(__file__).resolve().parent
IMPORT = spec_from_file_location("fitted_audit", HERE / "fitted-audit.py")
BASE = module_from_spec(IMPORT)
IMPORT.loader.exec_module(BASE)
METHODS = ("energy", "autoregressive")


def forecasts(raw, queries):
    document = json.loads(raw)
    BASE.require(isinstance(document["metadata"], dict) and len(document["rows"]) == len(queries),
                 "incomplete paired forecasts")
    for predicted, query in zip(document["rows"], queries, strict=True):
        BASE.require(set(predicted) == {"id", *METHODS} and predicted["id"] == query["id"],
                     "paired forecast schema or order differs")
        allowed = {option["id"] for option in query["options"]}
        BASE.require(all(predicted[method] is None or predicted[method] in allowed for method in METHODS),
                     "neural arm selected an unavailable option")
    return document


def original(folder, training, probes, queries):
    frozen = BASE.read_commitment(folder, training, probes, queries)
    baseline_path = folder / "result.json"
    baseline = json.loads(baseline_path.read_bytes())
    BASE.require(BASE.file_digest(baseline_path) == BASE.file_digest(HERE / "fitted-result.json")
                 and baseline["input_commitment_sha256"] == BASE.file_digest(folder / "inputs.json")
                 and baseline["candidate_sha256"] == BASE.file_digest(folder / "candidate.json")
                 and baseline["admit_learned_development"] is True, "fitted development gate is unbound")
    return frozen, baseline


def candidate(folder, baseline_folder, binary, training, probes, queries):
    frozen, _ = original(baseline_folder, training, probes, queries)
    folder.mkdir(mode=0o700)
    command = ["/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns", "--new-session",
               "--die-with-parent", "--clearenv", "--cap-drop", "ALL", "--ro-bind", "/usr", "/usr",
               "--symlink", "/usr/lib64", "/lib64", "--ro-bind", str(binary.resolve()), "/entry",
               "--remount-ro", "/", "--chdir", "/", "--", "/entry"]
    delivered = {}
    for law, payload in BASE.payloads(training, probes, queries):
        input_sha = BASE.digest(payload)
        BASE.require(frozen["inputs"][law]["sha256"] == input_sha, "reconstructed fitted input differs")
        if input_sha in delivered:
            continue
        start = monotonic()
        run = subprocess.run(command, input=payload, capture_output=True, timeout=3300)
        seconds = monotonic() - start
        if run.returncode:
            BASE.seal(folder / "failure.log", run.stderr)
            raise RuntimeError(f"offline paired scorer failed with {run.returncode}")
        document = forecasts(run.stdout, queries)
        compressed = gzip.compress(run.stdout, compresslevel=6, mtime=0)
        BASE.seal(folder / f"{input_sha}-forecasts.json.gz", compressed)
        delivered[input_sha] = {"raw_sha256": BASE.digest(run.stdout), "gzip_sha256": BASE.digest(compressed),
                                "seconds": seconds, "metadata": document["metadata"]}
    receipt = {"schema": "violet-x06-neural-candidate-v1",
               "input_commitment_sha256": BASE.file_digest(baseline_folder / "inputs.json"),
               "baseline_result_sha256": BASE.file_digest(baseline_folder / "result.json"),
               "binary_sha256": BASE.file_digest(binary), "executions": delivered,
               "audit_sha256": BASE.file_digest(Path(__file__))}
    BASE.seal(folder / "candidate.json", BASE.canonical(receipt) + b"\n")
    return receipt


def replay(folder, baseline_folder, training, probes, queries):
    frozen, baseline = original(baseline_folder, training, probes, queries)
    source = folder / "candidate.json"
    receipt = json.loads(source.read_bytes())
    BASE.require(receipt["baseline_result_sha256"] == BASE.file_digest(baseline_folder / "result.json")
                 and receipt["input_commitment_sha256"] == BASE.file_digest(baseline_folder / "inputs.json")
                 and receipt["audit_sha256"] == BASE.file_digest(Path(__file__)), "paired run binding changed")
    decoded = {}
    for input_sha, result in receipt["executions"].items():
        compressed = (folder / f"{input_sha}-forecasts.json.gz").read_bytes()
        raw = gzip.decompress(compressed)
        BASE.require(BASE.digest(compressed) == result["gzip_sha256"]
                     and BASE.digest(raw) == result["raw_sha256"], "paired forecast changed")
        decoded[input_sha] = forecasts(raw, queries)["rows"]
    BASE.require(set(decoded) == {value["sha256"] for value in frozen["inputs"].values()},
                 "paired input coverage differs")
    local_edges = {(action, old, new) for row in training for action, old, new
                   in zip(row["actions"], row["observations"], row["observations"][1:])}
    selections = {law: decoded[row["sha256"]] for law, row in frozen["inputs"].items()}
    tallies = {law: {panel: Counter(trials=0, energy=0, autoregressive=0) for panel in BASE.STRATA}
               for law in BASE.LAWS}
    for index, query in enumerate(queries):
        visible = query["prefix"]["observations"]
        actions = query["prefix"]["actions"]
        ends = {}
        for law in BASE.LAWS:
            matches = [ending for sign in BASE.DIRECTIONS
                       for observed, ending in [BASE.replay(law, (visible[0], sign, False), actions)]
                       if observed == visible]
            if matches:
                ends[law] = matches
        future = query["options"][0]["actions"] if query["options"] else ()
        supports = BASE.option_support(ends, query, future)
        plausible = {option["id"] for option in query["options"]
                     if all(edge in local_edges for edge in zip(option["actions"],
                            option["observations"], option["observations"][1:]))}
        for law, compatible in ends.items():
            prediction = selections[law][index]
            counts = supports[law]
            scored = {"trials": len(compatible), **{method: counts[prediction[method]] for method in METHODS}}
            tallies[law]["all"].update(scored)
            if any(counts.values()) and any(not counts[option] for option in plausible):
                tallies[law]["matched_impossible"].update(scored)
    BASE.require(all(tallies[law][panel]["trials"] == baseline["per_law"][law][panel]["trials"]
                     for law in BASE.LAWS for panel in BASE.STRATA), "paired realized denominators changed")
    ordinary = Counter()
    for law in BASE.TRAIN_LAWS:
        ordinary.update(tallies[law]["matched_impossible"])
    panels = {"ordinary_matched_impossible": ordinary,
              "combined_all": tallies["combined"]["all"]}
    comparison = {}
    for name, neural in panels.items():
        measured = baseline["comparison"][name]["counts"]
        competitors = {method: measured[method] for method in BASE.FITTED}
        competitors["autoregressive"] = neural["autoregressive"]
        delta = neural["energy"] - max(competitors.values())
        comparison[name] = {"neural": neural, "controls": competitors,
                            "energy_delta_over_best_control": delta,
                            "screen_met": 100 * delta >= 3 * neural["trials"]}
    result = {"schema": "violet-x06-neural-development-result-v1",
              "candidate_sha256": BASE.file_digest(source), "comparison": comparison, "per_law": tallies,
              "admit_unseen_law_confirmation": all(panel["screen_met"] for panel in comparison.values())}
    BASE.seal(folder / "result.json", BASE.canonical(result) + b"\n")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("run", "score"))
    parser.add_argument("baseline", type=Path)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--binary", type=Path)
    args = parser.parse_args()
    training, probes, queries = BASE.build_inputs()
    if args.phase == "run":
        BASE.require(args.binary is not None, "paired neural executable needed")
        result = candidate(args.folder, args.baseline, args.binary, training, probes, queries)
    else:
        result = replay(args.folder, args.baseline, training, probes, queries)
    print(BASE.canonical(result).decode())


if __name__ == "__main__":
    main()
