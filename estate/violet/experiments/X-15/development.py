#!/usr/bin/python3
"""Run the registered X-15 development selection in independently receipted blocks."""

import argparse
from hashlib import sha256
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
from time import monotonic_ns

SCHEDULES = ("alternating", "synchronous")
WIDTHS = (16, 32)
RATES = (0.001, 0.003)
STRATA = {"matched": 64, "depth": 32, "topology": 32}
SEED = 11
LIFECYCLE = Path(__file__).resolve().parents[1] / "local-benchmarks"


def import_lifecycle(path):
    sys.path.insert(0, str(path.resolve(strict=True)))
    import candidate_build
    import campaign_runner
    import run
    return candidate_build, campaign_runner, run


def load(path):
    return json.loads(path.read_bytes())


def read_lines(path):
    return [json.loads(line) for line in path.read_bytes().splitlines()]


def encoded(obj):
    return (json.dumps(obj, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n").encode()


def save(path, data):
    with path.open("xb") as stream:
        stream.write(data if isinstance(data, bytes) else encoded(data))
    path.chmod(0o400)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def fit_name(arm, width=None, rate=None):
    if width is None:
        return arm
    return f"w{width}-lr{round(rate * 1000):03d}-{arm}"


def configs():
    for width in WIDTHS:
        for rate in RATES:
            for arm in (*SCHEDULES, "single_forward"):
                yield fit_name(arm, width, rate), {
                    "arm": arm, "width": width, "learning_rate": rate, "seed": SEED,
                }
    yield "logistic", {"arm": "logistic", "seed": SEED}


class Development:
    def __init__(self, args):
        self.args = args
        self.root = args.output.resolve()
        self.fit_binary = args.build / "x15-fit"
        self.predict_binary = args.build / "x15-predict"
        self.cases = args.data / "development-public.jsonl"
        self.plan = args.data / "development-plan.json"
        self.inputs = self.root / "inputs"
        self.build, self.runner, self.offline = import_lifecycle(args.lifecycle)
        self.attempts = self.root / "attempts"
        self.end_ns = monotonic_ns() + int(args.budget_seconds * 1e9)

    def remaining(self):
        seconds = (self.end_ns - monotonic_ns()) / 1e9
        if seconds <= 0:
            raise TimeoutError("registered worker time for this block exhausted")
        return seconds

    def isolated_fit_command(self, arguments, mounts=(), output=None):
        binary = (self.fit_binary.absolute(), "/candidate/program")
        command = [binary[1], *arguments]
        argv = self.offline.sandbox_argv(command, [binary, *mounts], build_output=output)
        return self.build.capture(argv, self.remaining(), compiling=False)

    def prepare(self):
        expected = load(self.args.fixture)
        qualification = self.root / "qualification"
        self.root.mkdir(mode=0o700)
        self.inputs.mkdir()
        self.attempts.mkdir()
        qualification.mkdir()
        checked, elapsed = self.isolated_fit_command(["check"])
        expected_checks = {"one_step_replay": True, "held_blocks": True, "central_difference": True}
        if json.loads(checked) != expected_checks:
            raise ValueError("numerical qualification did not return the complete check receipt")
        save(qualification / "numerics.json", {
            "receipt": expected_checks, "elapsed_ns": elapsed, "binary_sha256": digest(self.fit_binary),
        })

        rows = []
        answers = {}
        for row in expected["graph"]:
            projection = {
                "edges": sorted([edge["from"], edge["to"]] for edge in row["edges"]),
                "source": row["source"], "target": row["target"], "vertices": row["vertices"],
            }
            ident = "opaque-" + sha256(encoded(projection)[:-1]).hexdigest()
            rows.append({"id": ident, "case": projection})
            answers[ident] = row["reachable"]
        if len(rows) != 6 or len(answers) != 6:
            raise ValueError("expected the six independently frozen graph conformance cases")
        fixture_path = qualification / "fixture.jsonl"
        save(fixture_path, b"".join(map(encoded, rows)))
        bfs_model = qualification / "bfs.json"
        save(bfs_model, {"schema": 1, "model": {"kind": "bfs"}})
        prediction_ids = []
        for label in ("first", "replay"):
            folder = qualification / label
            self.runner.evaluate("graph", self.predict_binary, bfs_model, fixture_path, folder)
            identity = load(folder / "identity.json")
            predictions = read_lines(folder / "predictions.jsonl")
            if any(row["status"] != "accepted" for row in predictions) or {
                    row["id"]: row["prediction"] for row in predictions} != answers:
                raise ValueError("BFS reference disagrees with the public conformance fixtures")
            prediction_ids.append(identity["predictions_sha256"])
        if prediction_ids[0] != prediction_ids[1]:
            raise ValueError("BFS conformance predictions changed on deterministic replay")

        build_identity = load(self.args.build / "identity.json")
        binaries = {"fit": digest(self.fit_binary), "prediction": digest(self.predict_binary)}
        if (build_identity["artifacts"].get("x15-fit") != binaries["fit"]
                or build_identity["artifacts"].get("x15-predict") != binaries["prediction"]):
            raise ValueError("candidate binaries fail the isolated build identity")
        roots_file = self.args.data / "train.json"
        roots = load(roots_file)
        if len(roots) != 512:
            raise ValueError("registered development needs 512 training roots")
        configuration_hashes = {}
        order_hashes = {}
        order_groups = {}
        for name, configuration in configs():
            inputs = self.inputs / f"{name}.json"
            save(inputs, {"config": configuration, "roots": roots})
            configuration_hashes[name] = digest(inputs)
            group = configuration["arm"]
            if group in SCHEDULES:
                group = "recurrent"
            with tempfile.TemporaryDirectory(dir=qualification) as tmp:
                tmp = Path(tmp)
                self.isolated_fit_command(["plan", "/train/input.json", "/out/order.json"],
                                          [(inputs.absolute(), "/train/input.json")], tmp)
                data = (tmp / "order.json").read_bytes()
            if group not in order_groups:
                path = self.inputs / f"{group}-order.json"
                save(path, data)
                order_groups[group] = digest(path)
            if sha256(data).hexdigest() != order_groups[group]:
                raise ValueError("comparable fit schedules disagree on training order")
            order_hashes[name] = order_groups[group]
        save(self.root / "prepared.json", {
            "schema": 1, "training_roots_sha256": digest(roots_file), "cases_sha256": digest(self.cases),
            "plan_sha256": digest(self.plan), "fixture_sha256": digest(self.args.fixture),
            "fixture_predictions_sha256": prediction_ids[0], "configuration_sha256": configuration_hashes,
            "order_sha256": order_hashes, "binaries": binaries,
            "build_identity_sha256": digest(self.args.build / "identity.json"),
        })

    def prepared(self):
        record = load(self.root / "prepared.json")
        if record["cases_sha256"] != digest(self.cases) or record["plan_sha256"] != digest(self.plan):
            raise ValueError("frozen development data changed")
        if (record["binaries"] != {"fit": digest(self.fit_binary), "prediction": digest(self.predict_binary)}
                or record["build_identity_sha256"] != digest(self.args.build / "identity.json")):
            raise ValueError("frozen binary changed")
        return record

    def score(self, invocation):
        started = monotonic_ns()
        identity = load(invocation / "identity.json")
        predictions_file = invocation / "predictions.jsonl"
        timing_file = invocation / "timing.jsonl"
        if (digest(predictions_file) != identity["predictions_sha256"]
                or digest(timing_file) != identity["timing_sha256"]):
            raise ValueError("predictions or timing changed after freeze")
        records = read_lines(predictions_file)
        by_id = {row["id"]: row for row in records}
        if len(by_id) != len(records):
            raise ValueError("duplicate frozen result IDs")
        roots = load(self.plan)["roots"]
        planned_ids = [query["id"] for root in roots for query in root["queries"]]
        if set(by_id) != set(planned_ids) or len(planned_ids) != len(by_id):
            raise ValueError("frozen predictions and scorer plan differ")
        by_stratum = {name: [] for name in STRATA}
        by_distance = {}
        statuses = {}
        for root in roots:
            flags = []
            for query in root["queries"]:
                output = by_id[query["id"]]
                status = output["status"]
                statuses[status] = statuses.get(status, 0) + 1
                if status == "accepted" and type(output["prediction"]) is not bool:
                    raise ValueError("unvalidated Boolean in frozen output")
                flags.append(status == "accepted" and output["prediction"] is query["reachable"])
            if len(flags) != 2:
                raise ValueError("expected exactly two cases per scored root")
            by_stratum[root["stratum"]].append(flags)
            by_distance.setdefault(root["positive_distance"], []).append(flags)
        def accuracy(items):
            return sum(map(sum, items)) / (2 * len(items))
        def pair_accuracy(items):
            return sum(map(all, items)) / len(items)
        if any(len(by_stratum[name]) != count for name, count in STRATA.items()):
            raise ValueError("development stratum counts changed")
        timing_rows = read_lines(timing_file)
        if [row["id"] for row in timing_rows] != [row["id"] for row in records]:
            raise ValueError("timing does not align to frozen candidate decisions")
        warm = sorted(row["elapsed_ns"] for row in timing_rows
                      if by_id[row["id"]]["status"] == "accepted" and row["elapsed_ns"] > 0)
        cold = [row["cold_ns"] for row in timing_rows if row["cold_ns"] is not None]
        warm_total = sum(warm)
        by_stratum_accuracy = {name: accuracy(items) for name, items in by_stratum.items()}
        by_stratum_pair = {name: pair_accuracy(items) for name, items in by_stratum.items()}
        return {
            "whole_query_accuracy": (2 * by_stratum_accuracy["matched"] + by_stratum_accuracy["depth"]
                                     + by_stratum_accuracy["topology"]) / 4,
            "pair_both_correct": (2 * by_stratum_pair["matched"] + by_stratum_pair["depth"]
                                  + by_stratum_pair["topology"]) / 4,
            "stratum_accuracy": by_stratum_accuracy, "stratum_pair_both_correct": by_stratum_pair,
            "positive_distance_accuracy": {d: accuracy(items) for d, items in by_distance.items()},
            "positive_distance_pair_both_correct": {d: pair_accuracy(items) for d, items in by_distance.items()},
            "statuses": statuses, "assigned": len(records),
            "cold_start_ns": cold, "warm_p50_ns": median(warm) if warm else None,
            "warm_p95_ns": warm[math.ceil(0.95 * len(warm)) - 1] if warm else None,
            "warm_decisions_per_second": 1e9 * len(warm) / warm_total if warm_total else None,
            "scoring_elapsed_ns": monotonic_ns() - started,
            "identity": identity,
        }

    def evaluate(self, model, folder):
        self.remaining()
        self.runner.evaluate("graph", self.predict_binary, model, self.cases, folder)
        result = self.score(folder)
        network = load(model)["model"]
        if network["kind"] == "neural":
            width = network["network"]["width"]
            steps = network["steps"]
            result["inference_affine_macs_all_assigned"] = sum(
                row["case"]["vertices"] * (3 * width + steps * 4 * width * width) + width // 2
                for row in read_lines(self.cases)
            )
        return result

    def evaluate_failed_fit(self, folder, reason):
        folder.mkdir()
        fit_status = "candidate_error"
        cases = read_lines(self.cases)
        predictions = b"".join(encoded({"id": row["id"], "status": fit_status, "prediction": None}) for row in cases)
        timing = b"".join(encoded({"id": row["id"], "elapsed_ns": 0, "cold_ns": None}) for row in cases)
        save(folder / "predictions.jsonl", predictions)
        save(folder / "timing.jsonl", timing)
        save(folder / "identity.json", {
            "cases_sha256": digest(self.cases), "binary_sha256": digest(self.predict_binary),
            "model_sha256": None, "predictions_sha256": sha256(predictions).hexdigest(),
            "timing_sha256": sha256(timing).hexdigest(), "fit_failure": reason,
        })
        return self.score(folder)

    def fit_one(self, name, destination):
        hashes = self.prepared()
        source = self.inputs / f"{name}.json"
        if digest(source) != hashes["configuration_sha256"][name]:
            raise ValueError("frozen fit configuration changed")
        destination.mkdir()
        try:
            self.build.fit(self.fit_binary, source, destination / "fit", self.remaining(), [])
        except ValueError as error:
            if not str(error).startswith("candidate command failed"):
                raise
            score = self.evaluate_failed_fit(destination / "inference", str(error))
        else:
            score = self.evaluate(destination / "fit/model.json", destination / "inference")
        if (destination / "fit/fit-output").is_file():
            score["fit"] = load(destination / "fit/fit-output")
            score["fit_identity"] = load(destination / "fit/identity.json")
        else:
            score["fit"] = None
        score["fit_order_sha256"] = hashes["order_sha256"][name]
        save(destination / "score.json", score)

    def recurrent(self, width, rate):
        self.prepared()
        block = self.attempts / f"w{width}-lr{round(rate * 1000):03d}"
        block.mkdir()
        for arm in SCHEDULES:
            name = fit_name(arm, width, rate)
            self.fit_one(name, block / arm)
        save(block / "complete.json", {"width": width, "learning_rate": rate, "seed": SEED})

    def recurrent_scores(self):
        complete = {}
        for width in WIDTHS:
            for rate in RATES:
                block = self.attempts / f"w{width}-lr{round(rate * 1000):03d}"
                ready = load(block / "complete.json")
                if ready != {"width": width, "learning_rate": rate, "seed": SEED}:
                    raise ValueError("invalid recurrent block identity")
                complete[width, rate] = {arm: load(block / arm / "score.json") for arm in SCHEDULES}
        return complete

    def read_recurrent_selection(self):
        scores = self.recurrent_scores()
        def select(item):
            (width, rate), arms = item
            worst = min(arms[arm]["whole_query_accuracy"] for arm in SCHEDULES)
            return (-worst, width, rate)
        (width, rate), selected = min(scores.items(), key=select)
        return width, rate, selected

    def controls(self):
        self.prepared()
        width, rate, _ = self.read_recurrent_selection()
        destination = self.attempts / "controls"
        destination.mkdir()
        for name in ("bfs", "majority", "random"):
            folder = destination / name
            folder.mkdir()
            model = {"kind": name}
            if name == "random":
                model["seed"] = SEED
            model_path = folder / "model.json"
            save(model_path, {"schema": 1, "model": model})
            score = self.evaluate(model_path, folder / "inference")
            save(folder / "score.json", score)
            if name == "bfs" and (score["whole_query_accuracy"] != 1 or score["pair_both_correct"] != 1):
                raise ValueError("exact BFS disagrees with a generated development label")
        for single_rate in RATES:
            name = fit_name("single_forward", width, single_rate)
            self.fit_one(name, destination / name)
        self.fit_one("logistic", destination / "logistic")
        logistic = load(destination / "logistic/score.json")
        if logistic["statuses"].get("accepted") == logistic["assigned"] and (
                logistic["whole_query_accuracy"] != 0.5 or logistic["pair_both_correct"] != 0):
            raise ValueError("logistic pair identity failed")
        save(destination / "complete.json", {"recurrent_width": width, "recurrent_rate": rate})

    def diagnostic(self):
        self.prepared()
        width, rate, scores = self.read_recurrent_selection()
        block = self.attempts / f"w{width}-lr{round(rate * 1000):03d}"
        destination = self.attempts / "diagnostics"
        destination.mkdir()
        for arm in SCHEDULES:
            folder = destination / arm
            folder.mkdir()
            model_path = block / arm / "fit/model.json"
            if not model_path.is_file():
                save(folder / "fit_unavailable.json", {"fit": scores[arm]["fit"]})
                continue
            original = load(model_path)
            if original["model"]["schedule"] != arm or original["model"]["steps"] != 12:
                raise ValueError("primary recurrent model does not match diagnostic input")
            for steps in (1, 4, 8):
                target = folder / f"s{steps}"
                target.mkdir()
                artifact = load(model_path)
                artifact["model"]["steps"] = steps
                save(target / "model.json", artifact)
                score = self.evaluate(target / "model.json", target / "inference")
                score["primary_model_sha256"] = digest(model_path)
                if arm == "alternating" and steps == 1 and score["statuses"].get("accepted") == score["assigned"]:
                    decisions = read_lines(target / "inference/predictions.jsonl")
                    if len({row["prediction"] for row in decisions}) != 1:
                        raise ValueError("one-step alternate answer depended on the graph")
                save(target / "score.json", score)
        save(destination / "complete.json", {"width": width, "learning_rate": rate})

    def summarize(self):
        self.prepared()
        width, rate, recurrent = self.read_recurrent_selection()
        controls = self.attempts / "controls"
        if load(controls / "complete.json") != {"recurrent_width": width, "recurrent_rate": rate}:
            raise ValueError("controls do not match selected recurrent set")
        diagnostics = self.attempts / "diagnostics"
        if load(diagnostics / "complete.json") != {"width": width, "learning_rate": rate}:
            raise ValueError("diagnostics do not match selected recurrent set")
        singles = {single_rate: load(controls / fit_name("single_forward", width, single_rate) / "score.json")
                   for single_rate in RATES}
        single_rate = min(singles, key=lambda lr: (-singles[lr]["whole_query_accuracy"], lr))
        learned = {
            "logistic": load(controls / "logistic/score.json"),
            "single_forward": singles[single_rate],
            "synchronous": recurrent["synchronous"],
        }
        best = min(learned, key=lambda name: (-learned[name]["whole_query_accuracy"],
                   learned[name]["warm_p50_ns"] if learned[name]["warm_p50_ns"] is not None else math.inf,
                   list(learned).index(name)))
        challenger = recurrent["alternating"]
        lift = challenger["whole_query_accuracy"] - learned[best]["whole_query_accuracy"]
        mechanism = challenger["whole_query_accuracy"] - learned["synchronous"]["whole_query_accuracy"]
        has_malformed = any(row["statuses"].get("invalid_output", 0) > 0 for row in [challenger, *learned.values()])
        diagnostics_present = all((diagnostics / arm / f"s{steps}/score.json").is_file()
                                  for arm in SCHEDULES for steps in (1, 4, 8))
        save(self.root / "development-result.json", {
            "scope": "seed-11-development",
            "selected_recurrent": {"width": width, "learning_rate": rate},
            "selected_single_forward_learning_rate": single_rate,
            "selected_primary_control": best, "mechanistic_control": "synchronous",
            "lift": lift, "mechanistic_lift": mechanism,
            "threshold_met": lift >= 0.05,
            "needs_independent_release_review": True,
            "diagnostics_present": diagnostics_present,
            "malformed_selected_outputs": has_malformed,
            "challenger": challenger, "learned_controls": learned,
            "baselines": {name: load(controls / name / "score.json") for name in ("bfs", "majority", "random")},
            "recurrent_grid": {f"w{w}-lr{round(r * 1000):03d}": row for (w, r), row in self.recurrent_scores().items()},
            "single_forward_grid": singles,
            "diagnostics": {arm: {steps: load(diagnostics / arm / f"s{steps}/score.json")
                                  for steps in (1, 4, 8) if (diagnostics / arm / f"s{steps}/score.json").is_file()}
                            for arm in SCHEDULES},
        })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--build", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--lifecycle", type=Path, default=LIFECYCLE)
    parser.add_argument("--budget-seconds", type=float, required=True)
    commands = parser.add_subparsers(dest="command", required=True)
    prepare = commands.add_parser("prepare")
    prepare.add_argument("--fixture", type=Path, required=True)
    recurrent = commands.add_parser("recurrent")
    recurrent.add_argument("width", type=int, choices=WIDTHS)
    recurrent.add_argument("rate", type=float, choices=RATES)
    commands.add_parser("controls")
    commands.add_parser("diagnostic")
    commands.add_parser("summarize")
    args = parser.parse_args()
    if not 0 < args.budget_seconds <= 4 * 3600:
        parser.error("command allocation must be positive and within the four-hour development cap")
    study = Development(args)
    if args.command == "recurrent":
        study.recurrent(args.width, args.rate)
    else:
        getattr(study, args.command)()


if __name__ == "__main__":
    main()
