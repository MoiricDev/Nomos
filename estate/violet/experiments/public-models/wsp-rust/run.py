"""Run the fit and spend frozen checkpoint identities on offline replay and prediction."""

from argparse import ArgumentParser
from hashlib import sha256
import json
import math
from pathlib import Path
import struct
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "rust-tune"))
from model_run import (BASELINE_WEIGHTS, PAIRS, decode_rows, encode, file_hash,
                       model_mounts, read_records, run_sandbox, write_new)

TRACE_SOURCE = HERE / "trace.py"
RUST_SOURCE = HERE / "weight_space.rs"
TRAIN_SHA = "e7ae5af4ef5c386551213d655a0a4ded830bbc64dd7361c9d1956e652f36559b"
ARMS = ("baseline", "target", "sham")
WIDTH = 896


def execute_model(args, mode, data, records):
    mounts, environment, identity, weights = model_mounts(args.venv, args.checkpoint, args.weights_sha256)
    mounts.append((TRACE_SOURCE, "/candidate/trace.py"))
    output, elapsed = run_sandbox(
        ["/runtime/python/bin/python3.12", "-s", "/candidate/trace.py", mode, "/checkpoint"],
        mounts, data, environment,
    )
    if file_hash(weights) != args.weights_sha256:
        raise ValueError("checkpoint changed during inference")
    identity.update(
        records_sha256=sha256(data).hexdigest(), cases=len(records),
        forward_wall_ns_including_model_load=elapsed, weight_sha256_rechecked=args.weights_sha256,
        trace_source_sha256=file_hash(TRACE_SOURCE), harness_sha256=file_hash(Path(__file__)),
        runtime=dict(precision="FP32", device="CPU", threads=6, interop_threads=1,
                     attention="sdpa", batch=8, prompt_token_cap=256),
    )
    return output, identity


def capture(args):
    data, records = read_records(args.records, labeled=True)
    if len(records) != 73 or sha256(data).hexdigest() != TRAIN_SHA or args.weights_sha256 != BASELINE_WEIGHTS:
        raise ValueError("fit requires the pinned parent and 73 labeled calibration rows")
    output, identity = execute_model(args, "fit", data, records)
    args.output.mkdir(mode=0o700)
    identity.update(trace_sha256=sha256(output).hexdigest(), trace_bytes=len(output))
    write_new(args.output / "trace.bin", output)
    write_new(args.output / "receipt.json", encode(identity))


def fit(args):
    data, records = read_records(args.records, labeled=True)
    capture_receipt = json.loads((args.capture / "receipt.json").read_bytes())
    trace = (args.capture / "trace.bin").read_bytes()
    if len(records) != 73 or sha256(data).hexdigest() != TRAIN_SHA or capture_receipt["records_sha256"] != TRAIN_SHA:
        raise ValueError("fit input is not bound to the calibration records")
    if capture_receipt["trace_sha256"] != sha256(trace).hexdigest():
        raise ValueError("captured trace does not match its receipt")
    if capture_receipt["trace_source_sha256"] != file_hash(TRACE_SOURCE):
        raise ValueError("capture source does not match its receipt")
    if file_hash(args.protocol) != args.protocol_sha256:
        raise ValueError("PI protocol digest differs")
    result, elapsed = run_sandbox(
        ["/fit/program", "fit"], [(args.engine.resolve(strict=True), "/fit/program")], trace,
    )
    evidence = json.loads(result)
    rows = evidence["rows"]
    if len(rows) != len(records) or any(
        row["pair"] != PAIRS.index(tuple(record["choices"])) or row["target"] != record["choices"].index(record["target"])
        for row, record in zip(rows, records)
    ):
        raise ValueError("model rows do not agree with fitted input order")
    for arm in ARMS[1:]:
        for key in ("largest_loss_gain_row", "largest_loss_harm_row"):
            evidence[arm][key.removesuffix("_row") + "_id"] = records[evidence[arm][key]]["id"]
    evidence["rows"] = [{"id": record["id"], **row} for row, record in zip(rows, records)]
    unlabeled = b"".join(encode({key: value for key, value in row.items() if key != "target"}) for row in records)
    args.output.mkdir(mode=0o700)
    identity = dict(
        git_commit=subprocess.check_output(["git", "-C", str(HERE), "rev-parse", "HEAD"], text=True).strip(),
        capture_receipt_sha256=file_hash(args.capture / "receipt.json"), trace_sha256=sha256(trace).hexdigest(),
        parent_weights_sha256=BASELINE_WEIGHTS, calibration_labeled_sha256=TRAIN_SHA,
        calibration_unlabeled_sha256=sha256(unlabeled).hexdigest(), protocol_sha256=args.protocol_sha256,
        rustc=subprocess.check_output(["rustc", "+1.100.0", "--version"], text=True).strip(),
        engine_source_sha256=file_hash(RUST_SOURCE), engine_sha256=file_hash(args.engine),
        sandbox_wall_ns=elapsed, fit_sha256=sha256(encode(evidence)).hexdigest(),
    )
    for arm in ARMS[1:]:
        old, new = evidence["parent_column_bits"], evidence[arm]["column_bits"]
        words = struct.pack(f"<8sI{2 * WIDTH}H", b"VWSPEDIT", evidence["selected"]["channel"], *old, *new)
        write_new(args.output / f"{arm}.bin", words)
        identity[f"{arm}_column_manifest_sha256"] = sha256(words).hexdigest()
    write_new(args.output / "calibration.jsonl", unlabeled)
    write_new(args.output / "fit.json", encode(evidence))
    write_new(args.output / "receipt.json", encode(identity))


def predict(args):
    data, records = read_records(args.records, labeled=False)
    if args.records_sha256 != sha256(data).hexdigest():
        raise ValueError("unlabeled prompt hash differs from the frozen input")
    output, identity = execute_model(args, "predict", data, records)
    header, *results = decode_rows(output)
    if len(records) != len(results) or set(header["token_ids"]) != {op for pair in PAIRS for op in pair}:
        raise ValueError("unexpected prediction count or token IDs")
    projection = []
    for row, result in zip(records, results):
        first_token = result["unrestricted_first_token"]
        if (row["id"] != result["id"] or set(row["choices"]) != set(result["logits"])
                or result["operator"] != max(row["choices"], key=result["logits"].__getitem__)
                or not all(math.isfinite(score) for score in result["logits"].values())
                or not 0 < result["tokens"] <= 256 or type(first_token) is not int
                or result["unrestricted_is_allowed"] != (first_token in [header["token_ids"][op] for op in row["choices"]])):
            raise ValueError("malformed model prediction")
        projection.append({"id": result["id"], "operator": result["operator"]})
    predictions = b"".join(map(encode, projection))
    logits = b"".join(map(encode, results))
    identity.update(predictions_sha256=sha256(predictions).hexdigest(),
                    logits_sha256=sha256(logits).hexdigest(), model_parameters=header)
    args.output.mkdir(mode=0o700)
    write_new(args.output / "predictions.jsonl", predictions)
    write_new(args.output / "logits.jsonl", logits)
    write_new(args.output / "receipt.json", encode(identity))


def replay(args):
    receipt = json.loads((args.fit / "receipt.json").read_bytes())
    evidence_path = args.fit / "fit.json"
    if file_hash(evidence_path) != receipt["fit_sha256"]:
        raise ValueError("fit evidence changed")
    evidence = json.loads(evidence_path.read_bytes())
    output = dict(fit_sha256=receipt["fit_sha256"], arms={})
    for arm in ARMS:
        directory = getattr(args, arm)
        run = json.loads((directory / "receipt.json").read_bytes())
        patch = None if arm == "baseline" else json.loads(getattr(args, f"{arm}_patch").read_bytes())
        digest = BASELINE_WEIGHTS if patch is None else patch["sha256"]
        if patch and patch["column_manifest_sha256"] != receipt[f"{arm}_column_manifest_sha256"]:
            raise ValueError("loaded edit is outside the frozen column manifest")
        if (run["records_sha256"] != receipt["calibration_unlabeled_sha256"]
                or run["checkpoint_sha256"]["model.safetensors"] != digest):
            raise ValueError("replay identities differ from the fit")
        logs = (directory / "logits.jsonl").read_bytes()
        predictions = decode_rows(logs)
        if sha256(logs).hexdigest() != run["logits_sha256"] or len(predictions) != len(evidence["rows"]):
            raise ValueError("replay logs changed")
        errors = []
        losses = []
        for row, actual in zip(evidence["rows"], predictions):
            if row["id"] != actual["id"]:
                raise ValueError("replay order differs from fit")
            left, right = PAIRS[row["pair"]]
            margin = actual["logits"][left] - actual["logits"][right]
            expected = row[f"{arm}_margin"]
            error = abs(margin - expected)
            tolerance = 0.001 + 0.0001 * abs(expected)
            correct_margin = margin if row["target"] == 0 else -margin
            losses.append(max(0, -correct_margin) + math.log1p(math.exp(-abs(correct_margin))))
            errors.append(dict(id=row["id"], expected=expected, observed=margin, abs_error=error,
                               tolerance=tolerance, passed=error <= tolerance))
        output["arms"][arm] = dict(
            checkpoint_sha256=digest, prediction_receipt_sha256=file_hash(directory / "receipt.json"),
            worst=max(errors, key=lambda e: e["abs_error"]), rows=errors,
            failures=sum(not e["passed"] for e in errors), mean_binary_log_loss=math.fsum(losses) / len(losses),
        )
    output["mechanistic_validation_passed"] = all(a["failures"] == 0 for a in output["arms"].values())
    output["matched_sham_passed"] = evidence["matched_sham_passed"]
    write_new(args.output, encode(output))


def main():
    parser = ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="mode", required=True)
    capture_cmd = commands.add_parser("capture")
    predict_cmd = commands.add_parser("predict")
    for command in (capture_cmd, predict_cmd):
        for name in ("checkpoint", "venv", "records", "output"):
            command.add_argument("--" + name, type=Path, required=True)
        command.add_argument("--weights-sha256", default=BASELINE_WEIGHTS)
    predict_cmd.add_argument("--records-sha256", required=True)
    fit_cmd = commands.add_parser("fit")
    for name in ("records", "capture", "engine", "protocol", "output"):
        fit_cmd.add_argument("--" + name, type=Path, required=True)
    fit_cmd.add_argument("--protocol-sha256", required=True)
    replay_cmd = commands.add_parser("replay")
    for name in ("fit", *ARMS, "target-patch", "sham-patch", "output"):
        replay_cmd.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    {"capture": capture, "fit": fit, "predict": predict, "replay": replay}[args.mode](args)


if __name__ == "__main__":
    main()
