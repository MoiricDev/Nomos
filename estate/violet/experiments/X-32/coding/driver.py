"""Run the coding lifecycle and a direct first-passing control on the same sealed proposals."""

from argparse import ArgumentParser
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from time import monotonic_ns

from propose import MODELS, digest, encode, read_public, released


HERE = Path(__file__).resolve().parent
VERIFIER = "rust-native-offline"
VERDICTS = {"pass", "fail", "unknown"}


class Archive:
    def __init__(self, path, expected_hash, public_hash, cases):
        self.path = path
        self.data = released.safe_read(path / "receipt.json", 256 * 1024)
        self.sha256 = digest(self.data)
        self.receipt = json.loads(self.data)
        self.arms = self.receipt["arms"]
        ids = [case["id"] for case in cases]
        projected = digest(b"".join(map(encode, cases)))
        if (self.sha256 != expected_hash or self.receipt["schema"] != "violet/x32-coding-proposals/v1"
                or self.receipt["public_sha256"] != public_hash or self.receipt["ordered_ids"] != ids
                or set(self.arms) != set(MODELS)
                or any(set(arm["cases"]) != set(ids) or arm["inference_input_sha256"] != projected
                       for arm in self.arms.values())):
            raise ValueError("sealed candidate receipt disagrees with the roster or arm commitment")
        for model in MODELS:
            arm = self.arms[model]
            for file_name, expected in (("native.jsonl", arm["native_sha256"]),
                                        ("public.jsonl", arm["inference_input_sha256"])):
                if digest(released.safe_read(path / model / file_name, 1024 * 1024)) != expected:
                    raise ValueError(f"sealed {model} {file_name} changed")

    def candidate(self, model, case):
        case_id = case["id"]
        metadata = self.arms[model]["cases"][case_id]
        if metadata["status"] == "unavailable":
            return None, metadata
        payload = released.safe_read(self.path / model / "candidates" / f"{case_id}.json", 64 * 1024)
        item = json.loads(payload)
        if (metadata["status"] != "delivered" or digest(payload) != metadata["candidate_sha256"]
                or payload != encode(item) or set(item) != {"id", "kind", "source"}
                or item["id"] != case_id or item["kind"] != case["kind"] or type(item["source"]) is not str
                or digest(item["source"].encode()) != metadata["source_sha256"]):
            raise ValueError(f"sealed proposal for {case_id} from {model} changed")
        return payload, metadata

    def costs(self):
        result = {}
        for model in MODELS:
            arm = self.arms[model]
            proposals = list(arm["cases"].values())
            result[model] = {key: arm[key] for key in ("checkpoint_loads", "model_requests", "sandbox_wall_ns")} | {
                "delivered": sum(row["status"] == "delivered" for row in proposals),
                "prompt_tokens": sum(row["prompt_tokens"] for row in proposals),
                "generated_tokens": sum(row.get("generated_tokens", 0) for row in proposals),
                "decoded_tokens": sum(row.get("decoded_token_count", 0) for row in proposals),
                "generation_wall_ns": sum(row.get("generation_wall_ns", 0) for row in proposals),
                "generation_cpu_ns": sum(row.get("generation_cpu_ns", 0) for row in proposals),
                "load_wall_ns": arm["runtime"]["load_wall_ns"],
                "load_cpu_ns": arm["runtime"]["load_cpu_ns"],
                "hosted_model_calls": 0,
            }
        return result


class Oracle:
    def __init__(self, script, grader_sha256, held, held_sha256):
        self.script = script.resolve(strict=True)
        self.script_sha256 = released.file_hash(self.script)
        if self.script_sha256 != grader_sha256:
            raise ValueError("independent grader differs from the frozen source digest")
        self.held = held
        self.held_sha256 = held_sha256

    def grade(self, case_id, payload, folder):
        folder.mkdir(mode=0o700)
        candidate = folder / "sealed.json"
        evidence = folder / "evidence"
        released.write_new(candidate, payload)
        identity = {"id": case_id, "candidate_sha256": digest(payload),
                    "grader_sha256": self.script_sha256, "held_sha256": self.held_sha256}
        command = [sys.executable, "-B", str(self.script), "--sealed", str(candidate), "--case-id", case_id,
                   "--held", str(self.held), "--held-sha256", self.held_sha256, "--output", str(evidence)]
        start = monotonic_ns()
        try:
            with (folder / "stdout.log").open("xb") as stdout, (folder / "stderr.log").open("xb") as stderr:
                subprocess.run(command, stdout=stdout, stderr=stderr, check=True, timeout=60)
            raw = released.safe_read(evidence / "result.json", 64 * 1024)
            result = json.loads(raw)
            public = json.loads(released.safe_read(folder / "stdout.log", 4096))
            if (any(result.get(key) != expected for key, expected in identity.items())
                    or result["verdict"] not in VERDICTS
                    or public != {key: result[key] for key in ("id", "verdict", "candidate_sha256")}
                    or released.file_hash(self.script) != self.script_sha256):
                raise ValueError("independent verification did not bind candidate, grader and held commitment")
        except (subprocess.SubprocessError, OSError, ValueError, KeyError) as exc:
            result = identity | {"verdict": "unknown", "reason": type(exc).__name__}
        record = result | {"elapsed_ns": monotonic_ns() - start}
        released.write_new(folder / "grade.json", encode(record))
        return record


def direct_resolution(candidates):
    for candidate in candidates:
        if candidate["verdict"] == "pass":
            return {"status": "accepted", "proposal_sha256": candidate["candidate_sha256"]}
    return {"status": "unresolved" if any(row["verdict"] == "unknown" for row in candidates) else "rejected"}


def run_stateless(cases, candidates, oracle, folder):
    # Use the same two proposer slots and independent grade calls for each case.
    folder.mkdir(mode=0o700)
    start = monotonic_ns()
    by_case = {}
    total = 0
    for case in cases:
        case_id = case["id"]
        graders = {}
        for model in MODELS:
            payload, metadata = candidates[model, case_id]
            if payload is None:
                graders[model] = {"verdict": "unknown", "reason": metadata["reason"]}
                continue
            graders[model] = oracle.grade(case_id, payload, folder / f"{case_id}.{model}")
            total += 1
        by_case[case_id] = {"grades": graders, "resolution": direct_resolution(graders.values())}
    grader_wall = sum(row.get("elapsed_ns", 0) for case in by_case.values() for row in case["grades"].values())
    return by_case, {"verifier_calls": total, "verifier_wall_ns": grader_wall, "wall_ns": monotonic_ns() - start}


def run_workflow(store, cases, candidates, archive, oracle, folder):
    folder.mkdir(mode=0o700)
    by_id = {case["id"]: case for case in cases}
    ordered_proposals = store.put(archive.data)
    verifier_pin = store.put(encode({"verifier": VERIFIER, "grader_sha256": oracle.script_sha256,
                                    "held_sha256": oracle.held_sha256}))
    input_hashes = {case_id: store.put(encode(case)) for case_id, case in by_id.items()}
    outcomes = []
    start = monotonic_ns()
    for case_id, input_hash in input_hashes.items():
        store.admit(case_id, "rust", input_hash, MODELS, VERIFIER, dependencies=(ordered_proposals, verifier_pin))

    def dispatch(effect):
        case_id = effect["case_id"]
        digest_in = effect["input_sha256"]
        start_effect = monotonic_ns()
        grade = None
        if effect["role"] == "propose":
            if digest_in != input_hashes[case_id] or store.get(digest_in) != encode(by_id[case_id]):
                raise ValueError("proposer effect changed its public request")
            payload, metadata = candidates[effect["module"], case_id]
            if payload is None:
                result = {"status": "unavailable", "reason": metadata["reason"], "output_sha256": None}
            else:
                result = {"status": "delivered", "output_sha256": store.put(payload)}
        elif effect["role"] == "verify" and effect["module"] == VERIFIER:
            sealed = store.get(digest_in)
            if not any(sealed == candidates[model, case_id][0] for model in MODELS):
                raise ValueError("verifier did not receive a sealed candidate from its assigned case")
            grade = oracle.grade(case_id, sealed, folder / sha256(effect["id"].encode()).hexdigest())
            if grade["verdict"] == "unknown":
                result = {"status": "unavailable", "reason": grade["reason"] or "grade unknown",
                          "verdict": "unknown", "output_sha256": None}
            else:
                result = {"status": "delivered", "verdict": grade["verdict"],
                          "output_sha256": store.put(encode(grade))}
        else:
            raise ValueError("unexpected coding adapter dispatch")
        outcomes.append({"effect": effect, "completion": result, "grade": grade,
                         "elapsed_ns": monotonic_ns() - start_effect})
        return result

    while pending := store.pending():
        store.run(pending[0]["id"], dispatch)
    snapshot = store.snapshot()
    return snapshot, outcomes, {"wall_ns": monotonic_ns() - start,
                                "proposer_deliveries": sum(row["effect"]["role"] == "propose" for row in outcomes),
                                "verifier_wall_ns": sum(row["grade"]["elapsed_ns"] for row in outcomes
                                                        if row["grade"] is not None),
                                "verifier_calls": sum(row["grade"] is not None for row in outcomes)}


def summarize(cases, snapshot, effects, direct):
    report = {}
    for case in cases:
        case_id = case["id"]
        expected = direct[case_id]["resolution"]
        actual = snapshot["cases"][case_id]["resolution"]
        if actual["status"] != expected["status"] or actual.get("proposal_sha256") != expected.get("proposal_sha256"):
            raise ValueError(f"direct and lifecycle selection disagree on {case_id}: {expected!r} vs {actual!r}")
        grades = direct[case_id]["grades"]
        for row in effects:
            grade = row["grade"]
            if (grade is not None and grade["id"] == case_id and grade["verdict"] != "unknown"
                    and not any(grade["candidate_sha256"] == tested.get("candidate_sha256")
                                and grade["verdict"] == tested["verdict"] for tested in grades.values())):
                raise ValueError(f"direct and lifecycle verifier outcomes disagree on {case_id}")
        report[case_id] = {"kind": case["kind"], "lifecycle": actual, "stateless": expected,
                           "standalone": {model: grades[model]["verdict"] for model in MODELS},
                           "compiled": {model: grades[model].get("compiled") for model in MODELS}}
    aggregates = {}
    for name in ("all", "function", "program"):
        group = [row for row in report.values() if name == "all" or row["kind"] == name]
        aggregates[name] = {
            "cases": len(group),
            "lifecycle": dict(Counter(row["lifecycle"]["status"] for row in group)),
            "stateless": dict(Counter(row["stateless"]["status"] for row in group)),
            "standalone": {model: dict(Counter(row["standalone"][model] for row in group)) for model in MODELS},
            "standalone_compiled": {model: sum(row["compiled"][model] is True for row in group) for model in MODELS},
        }
    return report, aggregates


def main():
    parser = ArgumentParser(description=__doc__)
    for name in ("public", "proposal-archive", "core", "grade-script", "held", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    for name in ("public-sha256", "proposal-receipt-sha256", "grader-sha256", "held-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args()
    sys.path.insert(0, str(HERE.parent))
    from host import Store

    cases = read_public(args.public, args.public_sha256)
    archive = Archive(args.proposal_archive, args.proposal_receipt_sha256, args.public_sha256, cases)
    candidates = {(model, case["id"]): archive.candidate(model, case) for case in cases for model in MODELS}
    oracle = Oracle(args.grade_script, args.grader_sha256, args.held.resolve(strict=True), args.held_sha256)
    output = args.output.resolve()
    output.mkdir(mode=0o700)
    store = Store(output / "journal", args.core)

    snapshot, effects, lifecycle_cost = run_workflow(store, cases, candidates, archive, oracle, output / "workflow-grade")
    if snapshot["pending"] or snapshot["running"]:
        raise ValueError("coding lifecycle still has pending or running effects")
    released.write_new(output / "snapshot.json", encode(snapshot))
    released.write_new(output / "effects.jsonl", b"".join(map(encode, effects)))
    direct, direct_cost = run_stateless(cases, candidates, oracle, output / "stateless-grade")
    released.write_new(output / "stateless.json", encode(direct))
    per_case, aggregates = summarize(cases, snapshot, effects, direct)
    result = {"schema": "violet/x32-coding-comparison/v1", "proposer_order": MODELS,
              "public_sha256": args.public_sha256, "proposal_receipt_sha256": archive.sha256,
              "held_sha256": oracle.held_sha256, "grader_sha256": oracle.script_sha256,
              "driver_sha256": released.file_hash(Path(__file__)), "core_sha256": store.binary_sha256,
              "cases": per_case, "aggregates": aggregates,
              "cost": {"shared_native_generation": archive.costs(),
                       "lifecycle": lifecycle_cost, "stateless": direct_cost}}
    released.write_new(output / "result.json", encode(result))
    print(json.dumps(aggregates, sort_keys=True), flush=True)


if __name__ == "__main__":
    main()
