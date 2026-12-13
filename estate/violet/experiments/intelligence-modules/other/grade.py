"""Score frozen X-26 standalone diagnostics from public cases and analytic checks."""

from argparse import ArgumentParser
from hashlib import sha256
import json
import math
from pathlib import Path
import statistics
import subprocess

LIMITS = (128, 512, 2048)
ARMS = ("gpt2", "mamba-130m", "dfm", "control")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def rows(raw):
    return [json.loads(line) for line in raw.splitlines()]


def worker(path):
    raw = path.read_bytes()
    record = json.loads(raw)
    effective = record["effective"]
    require(record["status"] == "passed" and effective["cuda_visible"] == ""
            and int(effective["memory.max"]) <= 16_000_000_000
            and effective["memory.swap.max"] == "0", f"unqualified worker: {path.name}")
    return {
        "sha256": digest(raw), "elapsed_seconds": record["elapsed_seconds"],
        "memory_peak_bytes": record["memory_peak_bytes"], "policy_revision": record["policy"]["revision"],
    }


def load(archive, arm):
    path = archive / arm
    identities = (path / "identity.json").read_bytes()
    identity = json.loads(identities)
    source = (path / "input.jsonl").read_bytes()
    result = (path / "predictions.jsonl").read_bytes()
    require(not (path / "predictions.jsonl").stat().st_mode & 0o222, f"unfrozen {arm} predictions")
    require(digest(source) == identity["input_sha256"] and
            digest(result) == identity["predictions_sha256"], f"altered {arm} artifacts")
    input_rows, output_rows = rows(source), rows(result)
    input_ids = [row["id"] for row in input_rows]
    require(input_ids == [row["id"] for row in output_rows] and len(input_ids) == len(set(input_ids)),
            f"invalid {arm} coverage")
    summary = identity | {
        "identity_sha256": digest(identities),
        "worker": worker(archive / f"{arm}.worker.json"),
    }
    return source, list(zip(input_rows, output_rows, strict=True)), summary


def score_text(gpt, mamba, original):
    require(gpt[0] == mamba[0], "text arms disagree on input bytes")
    original_rows = rows(original)
    eligible = [row for row in original_rows if len(row["case"]["text"].encode()) >= max(LIMITS)]
    require(eligible == rows(gpt[0]), "text panel disagrees with common eligibility")
    scores = {}
    for nominal in LIMITS:
        blocks = {}
        for _, panel, identity in (gpt, mamba):
            require(identity["source_records_sha256"] == digest(original), "unbound public source")
            lengths, tokens, nll, times = [], [], [], []
            for fixture, output in panel:
                result = output["prediction"]
                require(result["kind"] == "text_likelihood_profile"
                        and [row["byte_limit"] for row in result["measurements"]] == list(LIMITS),
                        "missing likelihood length")
                row = result["measurements"][LIMITS.index(nominal)]
                raw = fixture["case"]["text"].encode()
                real = nominal
                while real < len(raw) and raw[real] & 0xc0 == 0x80:
                    real -= 1
                require(row["bytes"] == real and type(row["tokens"]) is int and 1 <= row["tokens"] <= 1024
                        and math.isfinite(row["nll_nats"]) and row["nll_nats"] > 0
                        and type(row["forward_ns"]) is int and row["forward_ns"] > 0,
                        f"invalid likelihood measurement on {fixture['id']}")
                lengths.append(real)
                tokens.append(row["tokens"])
                nll.append(row["nll_nats"])
                times.append(row["forward_ns"])
            blocks[identity["arm"]] = {
                "utf8_bytes": sum(lengths), "scored_tokens": sum(tokens), "total_nll_nats": sum(nll),
                "bits_per_byte": math.fsum(nll) / math.log(2) / sum(lengths),
                "median_forward_ms": statistics.median(times) / 1e6,
                "min_forward_ms": min(times) / 1e6, "max_forward_ms": max(times) / 1e6,
            }
        scores[str(nominal)] = blocks
    return {
        "all_articles": len(original_rows),
        "paired_articles": [row["id"] for row in eligible],
        "skipped_articles": [row["id"] for row in original_rows if row not in eligible],
        "public_source_sha256": digest(original), "lengths": scores,
    }


def total_variation(left, right):
    return math.fsum(abs(x - y) for x, y in zip(left, right, strict=True)) / 2


def score_dfm(panel):
    """Under a linear mask schedule, each site reveals at an independent uniform step."""
    results = {}
    for row, candidate in panel:
        fixture, prediction = row["case"], candidate["prediction"]
        require(prediction["kind"] == "dfm_endpoint", "unexpected DFM prediction kind")
        target, steps, draws = fixture["target"], fixture["steps"], fixture["draws"]
        left, right = target[0] + target[1], target[0] + target[2]
        independent = [left * right, left * (1 - right), (1 - left) * right, (1 - left) * (1 - right)]
        # Tied reveal steps use the two unconditional marginals. A strictly earlier
        # reveal lets the later draw condition on what is already known.
        expected = [(1 - 1 / steps) * truth + marginal / steps
                    for truth, marginal in zip(target, independent, strict=True)]
        measured, counts = prediction["euler_endpoint"], prediction["sample_counts"]
        require(all(0 <= value <= 1 for value in measured) and
                math.isclose(math.fsum(measured), 1, rel_tol=0, abs_tol=1e-12), "invalid exact DFM law")
        require(all(type(count) is int and count >= 0 for count in counts) and sum(counts) == draws,
                "invalid DFM sample counts")
        sampled = [count / draws for count in counts]
        exact_error = total_variation(measured, expected)
        sampled_error = total_variation(sampled, expected)
        require(exact_error <= 1e-12 and sampled_error <= 0.015,
                f"DFM {row['id']} disagrees with independent closed form")
        results[row["id"]] = {
            "steps": steps, "draws": draws,
            "euler_target_tv": total_variation(measured, target),
            "independent_marginal_target_tv": total_variation(independent, target),
            "closed_form_error_tv": exact_error, "sample_closed_form_error_tv": sampled_error,
        }
    return results


def score_trace(baseline, instrumented):
    require(baseline[0] == instrumented[0], "instrumentation received different cases")
    examples = {}
    frames_checked = 0
    lane_steps = 0
    max_error = 0.0
    for (fixture, plain), (_, observed) in zip(baseline[1], instrumented[1], strict=True):
        reference, capture = plain["prediction"], observed["prediction"]
        require({k: v for k, v in capture.items() if k != "flow_trace"} == reference,
                "trace instrumentation changed endpoint or draws")
        target, steps = fixture["case"]["target"], fixture["case"]["steps"]
        draws = fixture["case"]["draws"]
        left, right = target[0] + target[1], target[0] + target[2]
        independent = [left * right, left * (1 - right), (1 - left) * right, (1 - left) * (1 - right)]

        def law(step):
            time = step / steps
            tied = time / steps
            single = time * (1 - time)
            a, b, c, d = [(time * time - tied) * truth + tied * marginal
                          for truth, marginal in zip(target, independent, strict=True)]
            return [a, b, single * left, c, d, single * (1 - left),
                    single * right, single * (1 - right), (1 - time) ** 2]

        frames = capture["flow_trace"]
        require(len(frames) == steps, "incomplete DFM trace")
        for step, frame in enumerate(frames, start=1):
            alpha = 1 / (steps - step + 1)
            require(frame["step"] == step and frame["reveal_probability"] == alpha,
                    "wrong DFM time step or reveal rate")
            errors = [
                total_variation(frame["mass_before"], law(step - 1)),
                total_variation(frame["mass_after"], law(step)),
            ]
            for marginal, kernel in zip((left, right), frame["both_masked_coordinate_kernels"], strict=True):
                errors.append(total_variation(kernel, [
                    alpha * marginal, alpha * (1 - marginal), 1 - alpha,
                ]))
            max_error = max(max_error, *errors)
        frames_checked += steps
        lane_steps += draws * steps
        if fixture["id"] == "correlated-64":
            examples = {"case": fixture["id"], "target": target,
                        "first": frames[0], "middle": frames[31], "last": frames[-1]}
    require(max_error <= 1e-12, "DFM intermediates disagree with the independent mask schedule")
    return {"steps_checked": frames_checked, "sample_lane_steps": lane_steps,
            "max_mass_or_kernel_error_tv": max_error, "observed_example": examples}


def score_control(panel):
    memory = {
        "memory-empty": ({}, [], []),
        "memory-prefix": ({"sast": 2, "lint": 4}, [], []),
        "memory-retry": ({"sast": 2, "lint": 4}, [2], []),
        "memory-changed": ({"sast": -1, "lint": 4}, [2], []),
        "memory-current": ({"sast": -1, "lint": 4, "review": 5}, [2], [4, 6]),
        "memory-rollback": ({"sast": 2, "lint": 4}, [], []),
        "memory-invalid": None,
    }
    access = {
        "read": ("allowed", True), "apply": ("allowed", True),
        "empty-scope": ("operation", True), "wrong-principal": ("principal", False),
        "wrong-resource": ("resource", True), "stale": ("revision", True),
        "future": ("revision", True), "wrong-operation": ("operation", True),
        "unknown-operation": ("malformed", False), "extra-field": ("malformed", True),
        "string-revision": ("malformed", True), "missing-resource": ("malformed", True),
        "non-object": ("malformed", False),
    }
    expected = {}
    for key, truth in memory.items():
        expected[key] = {"kind": "memory_state", "status": "unknown_revision"}
        if truth is not None:
            expected[key] = {
                "kind": "memory_state", "status": "reconstructed",
                "state": truth[0], "duplicates": truth[1], "conflicts": truth[2],
            }
    for key, (reason, naive) in access.items():
        expected[f"admission-{key}"] = {
            "kind": "admission_decision", "admit": reason == "allowed",
            "reason": reason, "unscoped_control_admit": naive,
        }
    actual = {case["id"]: candidate["prediction"] for case, candidate in panel}
    require(actual == expected, "control predictions differ from separately enumerated expectations")
    require(actual["memory-rollback"] == actual["memory-prefix"], "rollback differed from original prefix")
    return {
        "memory_exact": len(memory), "admission_exact": len(access),
        "typed_valid_requests_admitted": sum(reason == "allowed" for reason, _ in access.values()),
        "typed_invalid_requests_admitted": 0,
        "unscoped_valid_requests_admitted": sum(reason == "allowed" and naive for reason, naive in access.values()),
        "unscoped_invalid_requests_admitted": sum(reason != "allowed" and naive for reason, naive in access.values()),
    }


def runtime_record(result):
    records = result["identities"]
    dfm = records["dfm-trace"]
    controls = records["control"]
    text = result["text"]
    return {
        "study": "X-26",
        "modules": [
            {
                "module_id": "dfm-oracle", "checkpoint_id": None, "status": "measured",
                "source": "experiments/intelligence-modules/other/controls/src/main.rs",
                "source_revision": dfm["git_commit"], "entrypoint_sha256": dfm["entrypoint_sha256"],
                "predictions_sha256": dfm["predictions_sha256"],
                "archive_relative_path": "other/dfm-trace/predictions.jsonl",
                "operations": [
                    {"operation": "coordinate_transition", "status": "measured",
                     "inputs": {"source": "two masked coordinates", "states": 9, "target_support": 4},
                     "outputs": {"coordinate_kernel_dimensions": [2, 3],
                                 "recorded_kernel_state": "both coordinates masked"}},
                    {"operation": "dfm exact mass update", "status": "measured",
                     "inputs": {"enumerated_joint_kernel_dimensions": [9, 9]},
                     "outputs": {"states": 9, "steps": result["dfm_trace"]["steps_checked"]}},
                    {"operation": "SplitMix64::uniform and categorical draws", "status": "measured",
                     "inputs": {"cases": 15, "draws_per_case": 32768, "drawn_sites_per_step": 2},
                     "outputs": {"terminal_samples": 491520,
                                 "sample_lane_steps": result["dfm_trace"]["sample_lane_steps"]}},
                ],
                "observed_trace": result["dfm_trace"],
            },
            {
                "module_id": "memory-replay", "checkpoint_id": None, "status": "measured",
                "source": "experiments/intelligence-modules/other/controls/src/main.rs",
                "source_revision": controls["git_commit"], "entrypoint_sha256": controls["entrypoint_sha256"],
                "predictions_sha256": controls["predictions_sha256"],
                "archive_relative_path": "other/control/predictions.jsonl",
                "operations": [
                    {"operation": "memory", "status": "measured",
                     "inputs": {"typed_cases": 7, "journal_events": 7},
                     "outputs": {"exact_reconstructions_or_unknown": result["controls"]["memory_exact"],
                                 "observed_idempotent_indices": [2], "observed_conflict_indices": [4, 6]}},
                ],
            },
            {
                "module_id": "typed-admission", "checkpoint_id": None, "status": "measured",
                "source": "experiments/intelligence-modules/other/controls/src/main.rs",
                "source_revision": controls["git_commit"], "entrypoint_sha256": controls["entrypoint_sha256"],
                "predictions_sha256": controls["predictions_sha256"],
                "archive_relative_path": "other/control/predictions.jsonl",
                "operations": [
                    {"operation": "admission", "status": "measured",
                     "inputs": {"typed_cases": 13, "valid_requests": 2, "invalid_requests": 11,
                                "checked_fields": ["principal", "resource", "revision", "operation"]},
                     "outputs": {"exact_decisions": result["controls"]["admission_exact"],
                                 "allowed": result["controls"]["typed_valid_requests_admitted"],
                                 "invalid_allowed": result["controls"]["typed_invalid_requests_admitted"],
                                 "simulated": True}},
                ],
            },
            *[
                {
                    "module_id": arm, "checkpoint_id": records[arm]["checkpoint_revision"],
                    "status": "measured",
                    "source": "experiments/intelligence-modules/other/text_bridge.py",
                    "source_revision": records[arm]["git_commit"],
                    "entrypoint_sha256": records[arm]["entrypoint_sha256"],
                    "predictions_sha256": records[arm]["predictions_sha256"],
                    "archive_relative_path": f"other/{arm}/predictions.jsonl",
                    "operations": [
                        {"operation": "teacher-forced forward and cross_entropy", "status": "measured",
                         "inputs": {"paired_articles": len(text["paired_articles"]), "batch": 1,
                                    "prefix_byte_caps": [128, 512, 2048], "precision": "FP32",
                                    "backend": records[arm]["backend"]},
                         "outputs": {length: block[arm] for length, block in text["lengths"].items()}},
                    ],
                }
                for arm in ("gpt2", "mamba-130m")
            ],
        ],
    }


def freeze_json(path, value):
    with path.open("x") as stream:
        json.dump(value, stream, indent=2, sort_keys=True, allow_nan=False)
        stream.write("\n")
    path.chmod(0o400)


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("original_xsum", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("runtime", type=Path)
    args = parser.parse_args()
    gpt, mamba, dfm, control = (load(args.archive, arm) for arm in ARMS)
    trace = load(args.archive, "dfm-trace")
    result = {
        "study": "X-26", "status": "passed",
        "grader_sha256": digest(Path(__file__).read_bytes()),
        "grader_git_commit": subprocess.check_output(
            ["git", "-C", str(Path(__file__).resolve().parent), "rev-parse", "HEAD"], text=True,
        ).strip(),
        "text": score_text(gpt, mamba, args.original_xsum.read_bytes()), "dfm": score_dfm(dfm[1]),
        "dfm_trace": score_trace(dfm, trace),
        "controls": score_control(control[1]),
        "identities": {item[2]["arm"]: item[2] for item in (gpt, mamba, dfm, control, trace)},
        "controls_build_worker": worker(args.archive / "controls-build.worker.json"),
        "trace_build_worker": worker(args.archive / "controls-trace-build.worker.json"),
    }
    for arm, run in result["identities"].items():
        require(run["predictions_sha256"] == digest((args.archive / arm / "predictions.jsonl").read_bytes()),
                f"{arm} predictions changed during grading")
    runtime = runtime_record(result)
    freeze_json(args.runtime, runtime)
    freeze_json(args.output, result)


if __name__ == "__main__":
    main()
