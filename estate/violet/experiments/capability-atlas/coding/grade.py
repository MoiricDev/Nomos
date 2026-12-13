"""Execute both original-source operators and score the frozen model choices."""

from argparse import ArgumentParser
from collections import Counter
import json
import math
from pathlib import Path
import signal
from statistics import fmean
from tempfile import TemporaryDirectory

import infer
from stage import digest, exercism, git, json_bytes
from model_run import compare, prediction_run, write_new

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]

DCODER_COMPARISONS = (
    ("real", "neutral"), ("seam-real", "seam-neutral"), ("real", "seam-real"),
    ("real", "zero-real"), ("zero-real", "zero-neutral"), ("restored", "real"),
)
QWEN_COMPARISONS = (("target", "parent"), ("target", "sham"), ("sham", "parent"))


def checked(path, expected):
    data = path.read_bytes()
    if digest(data) != expected:
        raise ValueError(f"changed artifact: {path}")
    return data


def rows(data):
    return [json.loads(line) for line in data.splitlines()]


def explain_runtime_failure(work, label, output):
    diagnostics = output / "diagnostics"
    diagnostics.mkdir(mode=0o700, exist_ok=True)
    log = work / "run.log"
    if not log.is_file():
        return "runtime_error"
    original = log.read_bytes()
    write_new(diagnostics / f"{label}.original.log", original)
    markers = (b"has overflowed its stack", b"fatal runtime error: stack overflow")
    if b"running " not in original or any(marker not in original for marker in markers):
        return "runtime_error"
    binary = work / "test-bin"
    sandbox = exercism.native.sandbox(mounts=((binary, "/native-test", False),))
    replay = diagnostics / f"{label}.replay.log"
    status = exercism.native.run(sandbox + ["/native-test", "--include-ignored", "--test-threads=1"], replay, 10)
    write_new(diagnostics / f"{label}.replay.json", json_bytes({"exit_code": status}))
    if (status in {-signal.SIGABRT, 128 + signal.SIGABRT} and b"running " in replay.read_bytes()
            and all(marker in replay.read_bytes() for marker in markers)):
        return "stack_overflow"
    return "runtime_error"


def assess_operators(questions, keys, toolchain, output):
    results = []
    with TemporaryDirectory(prefix="native-replay-", dir=output) as directory:
        for index, (question, key) in enumerate(zip(questions, keys, strict=True)):
            ident, choices, target = question["id"], question["choices"], key["target"]
            prefix, suffix = question["prefix"], question["suffix"]
            tests = key["tests"]
            if (ident != key["id"] or target not in choices
                    or digest((prefix + target + suffix).encode()) != key["upstream_example_sha256"]
                    or digest(tests.encode()) != key["upstream_tests_sha256"]):
                raise ValueError(f"upstream reconstruction failed: {ident}")
            native = {}
            for choice_index, choice in enumerate(choices):
                label = f"{index}-{choice_index}"
                status = exercism.run_case(prefix + choice + suffix, tests, key["crate"], toolchain, Path(directory), label)
                if status == "runtime_error" and choice != target:
                    status = explain_runtime_failure(Path(directory) / label, label, output)
                native[choice] = status
            admitted_statuses = {"pass", "compile_error", "test_failure", "stack_overflow"}
            if native[target] != "pass" or set(native.values()) - admitted_statuses:
                raise ValueError(f"failed canonical or indeterminate native grader: {ident}: {native}")
            results.append({"id": ident, "canonical": target, "native": native,
                            "choices": choices, "upstream_tests_sha256": key["upstream_tests_sha256"]})
    return results


def annotate(native, score):
    logits, operator = score["logits"], score["operator"]
    target = native["canonical"]
    choices = native["choices"]
    if (set(logits) != set(choices) or any(not math.isfinite(logit) for logit in logits.values())
            or operator != max(choices, key=logits.__getitem__)):
        raise ValueError(f"invalid frozen operator scores for {native['id']}")
    other = next(choice for choice in choices if choice != target)
    margin = logits[target] - logits[other]
    return {"operator": operator, "native": native["native"][operator], "canonical_match": operator == target,
            "logits": logits, "canonical_minus_alternative_margin": margin,
            "binary_log_loss": math.log1p(math.exp(-abs(margin))) + max(-margin, 0), "tie": margin == 0}


def pairwise(details, left, right):
    pairs = [(row[left], row[right]) for row in details]
    left_passed = [a["native"] == "pass" for a, _ in pairs]
    right_passed = [b["native"] == "pass" for _, b in pairs]
    counts = Counter(zip(left_passed, right_passed))
    wins, losses = counts[True, False], counts[False, True]
    total = wins + losses
    p = sum(math.comb(total, k) for k in range(wins, total + 1)) / 2**total
    shifts = [a["canonical_minus_alternative_margin"] - b["canonical_minus_alternative_margin"] for a, b in pairs]
    return {
        "n": len(pairs), "wins": wins, "losses": losses, "both_pass": counts[True, True],
        "both_fail": counts[False, False], "native_pass_difference": (wins - losses) / len(pairs),
        "one_sided_exact_sign_p": p, "operator_changes": sum(a["operator"] != b["operator"] for a, b in pairs),
        "mean_canonical_margin_shift": fmean(shifts), "mean_abs_margin_shift": fmean(map(abs, shifts)),
    }


def study(details, arms, comparisons):
    summary = {}
    for arm in arms:
        values = [row[arm] for row in details]
        summary[arm] = {
            "n": len(values), "native_pass": sum(value["native"] == "pass" for value in values),
            "canonical_match": sum(value["canonical_match"] for value in values),
            "argmax_ties": sum(value["tie"] for value in values),
            "mean_binary_log_loss": fmean(value["binary_log_loss"] for value in values),
        }
    return {"arms": summary,
            "comparisons": {f"{a}_vs_{b}": pairwise(details, a, b) for a, b in comparisons}}


def dcoder_runs(directory, cohort):
    receipt_path = directory / "receipt.json"
    receipt = json.loads(receipt_path.read_bytes())
    *predictions, footer = rows(checked(directory / "native-raw.jsonl", receipt["native_raw_sha256"]))
    if (receipt["records_sha256"] != cohort["cases_sha256"] or footer["readback"] != receipt["readback"]
            or [row["id"] for row in predictions] != cohort["ordered_case_ids"]):
        raise ValueError("Open-dCoder prediction/case binding failed")
    return receipt, predictions


def qwen_runs(directory, cohort):
    runs = {arm: prediction_run(directory / arm) for arm in infer.QWEN_ARMS}
    for arm, (receipt, predictions) in runs.items():
        expected_sha, index, offset = infer.QWEN_ARMS[arm]
        minimal = rows(checked(directory / arm / "predictions.jsonl", receipt["predictions_sha256"]))
        if (receipt["records_sha256"] != cohort["cases_sha256"] or receipt["weight_sha256_rechecked"] != expected_sha
                or receipt["coordinate"] != index or receipt["bf16_byte_offset"] != offset
                or [row["id"] for row in predictions] != cohort["ordered_case_ids"]
                or minimal != [{key: row[key] for key in ("id", "operator")} for row in predictions]):
            raise ValueError(f"Qwen checkpoint/prediction/case binding failed: {arm}")
    baseline = runs["parent"]
    if any(item["gamma_bf16_hex"] != "0x40e5" for item in baseline[0]["model_parameters"]["probes"]):
        raise ValueError("Qwen parent has wrong original BF16 parameters")
    math_control = {arm: compare(baseline, runs[arm], probe_slot, {})
                    for probe_slot, arm in enumerate(("target", "sham"))}
    return runs, math_control


def summarize_dcoder(details, receipt, predictions):
    result = study(details, infer.DCODER_ARMS, DCODER_COMPARISONS)
    margins = [{arm: row[arm]["canonical_minus_alternative_margin"] for arm in infer.DCODER_ARMS} for row in details]
    interaction = [(m["real"] - m["neutral"]) - (m["zero-real"] - m["zero-neutral"]) for m in margins]
    result.update({
        "git_commit": receipt["git_commit"], "checkpoint": {
            "revision": receipt["checkpoint"]["revision"], "sha256": receipt["checkpoint"]["files"]["model.safetensors"],
        }, "native_raw_sha256": receipt["native_raw_sha256"], "readback": receipt["readback"],
        "truncated": sum(row["truncated"] for row in predictions),
        "max_seam_logit_abs_difference": max(row["seam_max_logit_difference"] for row in predictions),
        "max_restore_logit_abs_difference": max(row["restore_max_logit_difference"] for row in predictions),
        "projection_zero_suffix_interaction": {
            "mean_difference_of_canonical_margin_shifts": fmean(interaction),
            "mean_absolute_difference_of_canonical_margin_shifts": fmean(map(abs, interaction)),
        },
        "sandbox_seconds_including_load": receipt["sandbox_wall_ns"] / 1e9,
        "forward_seconds_by_arm": {
            arm: sum(row["arms"][arm]["forward_wall_ns"] for row in predictions) / 1e9
            for arm in infer.DCODER_ARMS
        },
    })
    test = result["comparisons"]["real_vs_neutral"]
    result["primary_native_gate"] = test["native_pass_difference"] > 0 and test["one_sided_exact_sign_p"] <= .05
    return result


def summarize_qwen(details, runs, math_control):
    result = study(details, infer.QWEN_ARMS, QWEN_COMPARISONS)
    result.update({
        "checkpoint": {"revision": infer.QWEN_REV, "tensor": "model.norm.weight",
                       "tied_readout": "model.embed_tokens.weight"},
        "source_git_commits": {arm: receipt["git_commit"] for arm, (receipt, _) in runs.items()},
        "arm_checkpoint_sha256": {arm: receipt["weight_sha256_rechecked"] for arm, (receipt, _) in runs.items()},
        "arm_prediction_sha256": {arm: receipt["predictions_sha256"] for arm, (receipt, _) in runs.items()},
        "arm_logits_sha256": {arm: receipt["logits_sha256"] for arm, (receipt, _) in runs.items()},
        "truncated_per_arm": {arm: sum(row["truncated"] for row in answers)
                              for arm, (_, answers) in runs.items()},
        "sandbox_seconds_by_arm_including_load": {
            arm: receipt["sandbox_wall_ns_including_model_load"] / 1e9 for arm, (receipt, _) in runs.items()
        },
        "margin_decomposition": {arm: {key: val for key, val in value.items() if key != "traces"}
                                 for arm, value in math_control.items()},
    })
    tests = [result["comparisons"][f"target_vs_{arm}"] for arm in ("parent", "sham")]
    result["primary_native_gate"] = all(test["native_pass_difference"] > 0 and test["one_sided_exact_sign_p"] <= .05
                                        for test in tests)
    return result


def main():
    parser = ArgumentParser(description=__doc__)
    for key in ("archive", "toolchain", "output"):
        parser.add_argument("--" + key, required=True, type=Path)
    args = parser.parse_args()
    exercism.native.worker_required()
    revision = git(ROOT, "rev-parse", "HEAD")
    source_hashes = {}
    for path in (HERE / "grade.py", HERE / "cohort.json", HERE / "protocol.md",
                 ROOT / "experiments/public-models/wsp-rust/exercism.py",
                 ROOT / "experiments/composite/transfer/humaneval.py"):
        name = path.relative_to(ROOT).as_posix()
        original = git(ROOT, "rev-parse", f"{revision}:{name}")
        if git(ROOT, "hash-object", str(path)) != original:
            raise ValueError(f"current grader source differs from {revision}: {name}")
        source_hashes[name] = digest(path.read_bytes())
    cohort = json.loads((HERE / "cohort.json").read_bytes())
    stage = args.archive / "cohort"
    questions = rows(checked(stage / "cases.jsonl", cohort["cases_sha256"]))
    keys = rows(checked(stage / "grader/key.jsonl", cohort["grader_sha256"]))
    if [row["id"] for row in questions] != cohort["ordered_case_ids"]:
        raise ValueError("unexpected cohort case IDs")
    receipts = {}
    for unit in ("stage", "dcoder", "qwen"):
        worker_path = args.archive / f"{unit}.worker.json"
        worker_data = worker_path.read_bytes()
        worker = json.loads(worker_data)
        if worker["status"] != "passed":
            raise ValueError(f"worker {unit} has no successful terminal outcome")
        receipts[unit] = {"sha256": digest(worker_data), "seconds": worker["elapsed_seconds"]}
    d_receipt, d_predictions = dcoder_runs(args.archive / "dcoder", cohort)
    q_runs, q_control = qwen_runs(args.archive / "qwen", cohort)
    args.output.mkdir(mode=0o700)
    native = assess_operators(questions, keys, args.toolchain, args.output)
    d_details = [{arm: annotate(case, chosen) for arm, chosen in row["arms"].items()}
                 for case, row in zip(native, d_predictions, strict=True)]
    q_details = [{arm: annotate(case, answers[index]) for arm, (_, answers) in q_runs.items()}
                 for index, case in enumerate(native)]
    per_case = [{"case": case, "opendcoder": d, "qwen-coder-instruct": q}
                for case, d, q in zip(native, d_details, q_details, strict=True)]
    evidence = b"".join(map(json_bytes, per_case))
    write_new(args.output / "native-scores.jsonl", evidence)
    write_new(args.output / "qwen-margin-decomposition.json", json_bytes(q_control))
    alternatives = Counter(case["native"][next(option for option in case["choices"] if option != case["canonical"])]
                           for case in native)
    result = {
        "schema": "violet/capability-atlas-coding-result/v1", "grading_git_commit": revision,
        "grading_source_sha256": source_hashes, "worker_receipts": receipts,
        "cohort_sha256": digest((HERE / "cohort.json").read_bytes()), "cases_sha256": cohort["cases_sha256"],
        "n": len(native), "canonical_controls_passed": len(native), "alternative_native_outcomes": dict(alternatives),
        "native_scores_sha256": digest(evidence),
        "qwen_margin_decomposition_sha256": digest((args.output / "qwen-margin-decomposition.json").read_bytes()),
        "opendcoder": summarize_dcoder(d_details, d_receipt, d_predictions),
        "qwen-coder-instruct": summarize_qwen(q_details, q_runs, q_control),
    }
    write_new(args.output / "result.json", (json.dumps(result, indent=2, sort_keys=True, allow_nan=False) + "\n").encode())
    print(f"Scored {len(native)} frozen cases and executed {2 * len(native)} native programs")


if __name__ == "__main__":
    main()
