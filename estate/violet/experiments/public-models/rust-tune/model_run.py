"""Run the Qwen operator audit and prediction in the existing offline sandbox."""

from argparse import ArgumentParser
from hashlib import file_digest, sha256
import json
import math
from pathlib import Path
import re
from statistics import fmean
import subprocess
import sys
from tempfile import TemporaryFile
from time import monotonic_ns

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "experiments/local-benchmarks"))
from run import compile_rust, rustc_version, safe_read, sandbox_argv, toolchain_root, write_new

REVISION = "ea3f2471cf1b1f0db85067f1ef93848e38e88c25"
BASELINE_WEIGHTS = "f9523886352217ded3aeeef552b381af79d568c6d49a4b9e423288cea56b0a44"
CHECKPOINT_FILES = {
    "config.json": "b1e58593cd31852f7da5c2fc31ddf6135b9c066c0fd9177a4bbe95717083adff",
    "generation_config.json": "fdaccbcb02f3e1e7914ccb0f69ebe899071ffd27cf825166d823163e156870f2",
    "tokenizer.json": "c0382117ea329cdf097041132f6d735924b697924d6f6fc3945713e96ce87539",
    "tokenizer_config.json": "959e7f1d9a1b7641a6d6ce05ca97b75c7894fcb66cbe5a040406458fb1128ee4",
}
PAIRS = (("+", "-"), ("==", "!="))
SYSTEM_LIBS = (
    "libstdc++.so.6", "libpthread.so.0", "libdl.so.2", "librt.so.1", "libz.so.1",
    "libbz2.so.1", "liblzma.so.5", "libcrypt.so.2", "libutil.so.1", "libgomp.so.1",
    "libexpat.so.1",
)
INPUT_LIMIT = 8 * 1024 * 1024
OUTPUT_LIMIT = 16 * 1024 * 1024


def file_hash(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def encode(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, allow_nan=False) + "\n").encode()


def decode_rows(data):
    rows = [json.loads(line) for line in data.split(b"\n") if line]
    if not rows:
        raise ValueError("empty JSONL")
    return rows


def read_records(path, labeled):
    data = safe_read(path, INPUT_LIMIT)
    rows = decode_rows(data)
    keys = {"id", "prefix", "suffix", "choices"}
    if labeled:
        keys.add("target")
    seen = set()
    for row in rows:
        if (type(row) is not dict or set(row) != keys
                or any(type(row[key]) is not str for key in ("id", "prefix", "suffix"))
                or not row["id"] or row["id"] in seen
                or type(row["choices"]) is not list or tuple(row["choices"]) not in PAIRS
                or (labeled and row["target"] not in row["choices"])):
            raise ValueError("unexpected fixture schema or duplicate ID")
        seen.add(row["id"])
    return data, rows


def model_mounts(venv, checkpoint, weights_sha256):
    python = (venv / "bin/python").resolve(strict=True)
    python_home = python.parent.parent
    packages = (venv / "lib/python3.12/site-packages").resolve(strict=True)
    files = CHECKPOINT_FILES | {"model.safetensors": weights_sha256}
    inputs = {name: (checkpoint / name).resolve(strict=True) for name in files}
    for name, path in inputs.items():
        if not path.is_file() or file_hash(path) != files[name]:
            raise ValueError(f"checkpoint file disagrees with its bound digest: {name}")
    mounts = [
        (python, "/runtime/python/bin/python3.12"),
        (python_home / "lib", "/runtime/python/lib"),
        (packages, "/runtime/packages"),
        (HERE / "qwen_bridge.py", "/candidate/qwen_bridge.py"),
    ]
    mounts.extend((path, f"/checkpoint/{name}") for name, path in inputs.items())
    for name in SYSTEM_LIBS:
        library = Path("/usr/lib64") / name
        if library.is_file():
            mounts.append((library.resolve(strict=True), f"/lib64/{name}"))
    environment = {
        "PYTHONHOME": "/runtime/python", "PYTHONPATH": "/runtime/packages",
        "PYTHONDONTWRITEBYTECODE": "1", "PYTHONNOUSERSITE": "1", "HOME": "/out",
        "HF_HOME": "/out", "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1",
        "HF_HUB_DISABLE_TELEMETRY": "1", "OMP_NUM_THREADS": "6", "MKL_NUM_THREADS": "6",
    }
    identity = {
        "checkpoint_revision": REVISION, "checkpoint_sha256": files,
        "python_binary_sha256": file_hash(python),
        "python_package_lock_sha256": file_hash(ROOT / "experiments/composite/proposals/python-resolved.txt"),
        "bridge_sha256": file_hash(HERE / "qwen_bridge.py"),
        "runner_sha256": file_hash(Path(__file__)),
        "offline_sandbox_sha256": file_hash(ROOT / "experiments/local-benchmarks/run.py"),
        "git_commit": subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip(),
    }
    return mounts, environment, identity, inputs["model.safetensors"]


def run_sandbox(command, mounts, data, environment=None):
    argv = sandbox_argv(command, mounts, environment=environment, dev_null=True)
    if environment is not None:
        # Torch opens kernel entropy on import, even for deterministic forward passes.
        argv[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
    start = monotonic_ns()
    with TemporaryFile() as stdout, TemporaryFile() as stderr:
        process = subprocess.run(argv, input=data, stdout=stdout, stderr=stderr, env={}, timeout=300)
        elapsed = monotonic_ns() - start
        stderr.seek(0)
        diagnostic = stderr.read(16_384).decode("utf-8", errors="replace")
        if process.returncode != 0:
            raise ValueError(f"sandbox command failed ({process.returncode}): {diagnostic}")
        stdout.seek(0)
        output = stdout.read(OUTPUT_LIMIT + 1)
        if len(output) > OUTPUT_LIMIT:
            raise ValueError("sandbox output exceeds byte bound")
    return output, elapsed


def compute(args):
    labeled = args.mode == "audit"
    data, records = read_records(args.records, labeled)
    args.output.mkdir(mode=0o700)
    expected_weights = BASELINE_WEIGHTS if labeled else args.weights_sha256
    if not re.fullmatch(r"[0-9a-f]{64}", expected_weights):
        raise ValueError("expected lowercase weights SHA-256")
    mounts, env, identity, weights_path = model_mounts(args.venv, args.checkpoint, expected_weights)
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/qwen_bridge.py", args.mode, "/checkpoint"]
    if not labeled:
        command.extend(("--probe", *map(str, args.probe)))
    output, elapsed = run_sandbox(command, mounts, data, env)
    if file_hash(weights_path) != expected_weights:
        raise ValueError("checkpoint weights differ after sandbox execution")
    identity.update({
        "records_sha256": sha256(data).hexdigest(), "cases": len(records),
        "forward_wall_ns_including_model_load": elapsed, "weight_sha256_rechecked": expected_weights,
        "runtime": {"precision": "FP32", "device": "CPU", "threads": 6, "interop_threads": 1,
                    "attention": "sdpa", "batch": 8, "prompt_token_cap": 256},
    })
    if labeled:
        audit(args.output, records, output, identity)
    else:
        freeze_predictions(args.output, records, output, identity, args.probe)


def audit(destination, records, trace, identity):
    source = HERE / "norm_audit.rs"
    compiler = toolchain_root()
    identity["rustc"] = rustc_version(compiler)
    program = compile_rust(compiler, destination, "norm-audit", source)
    result, elapsed = run_sandbox(["/audit/program"], [(program.resolve(), "/audit/program")], trace)
    evidence = json.loads(result)
    for coordinate in [*evidence["shortlist"], evidence["sham"]]:
        for example in coordinate["examples"].values():
            example["id"] = records[example["train_row"]]["id"]
    # Preserve input ordering. These are train-only inputs with labels removed for causal replay.
    rows = {example["train_row"] for example in evidence["shortlist"][0]["examples"].values()}
    probes = [{key: value for key, value in records[row].items() if key != "target"} for row in sorted(rows)]
    identity.update({
        "norm_audit_source_sha256": file_hash(source), "norm_audit_binary_sha256": file_hash(program),
        "norm_audit_wall_ns": elapsed, "train_trace_sha256": sha256(trace).hexdigest(),
        "audit_sha256": sha256(encode(evidence)).hexdigest(),
        "train_probe_sha256": sha256(b"".join(map(encode, probes))).hexdigest(),
    })
    write_new(destination / "train-trace.bin", trace)
    write_new(destination / "audit.json", encode(evidence))
    write_new(destination / "train-probes.jsonl", b"".join(map(encode, probes)))
    write_new(destination / "audit-receipt.json", encode(identity))


def freeze_predictions(destination, records, output, identity, coordinates):
    header, *results = decode_rows(output)
    if [probe["index"] for probe in header["probes"]] != coordinates:
        raise ValueError("wrong checkpoint coordinates returned by prediction")
    if len(records) != len(results):
        raise ValueError("prediction count differs from input")
    projection = []
    for row, result in zip(records, results):
        if (row["id"] != result["id"] or set(row["choices"]) != set(result["logits"])
                or result["operator"] != max(row["choices"], key=result["logits"].__getitem__)
                or len(result["normalized"]) != 2 or not 0 < result["tokens"] <= 256):
            raise ValueError("malformed model prediction")
        projection.append({"id": result["id"], "operator": result["operator"]})
    logits = b"".join(map(encode, results))
    predictions = b"".join(map(encode, projection))
    identity.update({"predictions_sha256": sha256(predictions).hexdigest(),
                     "logits_sha256": sha256(logits).hexdigest(), "model_parameters": header})
    write_new(destination / "predictions.jsonl", predictions)
    write_new(destination / "logits.jsonl", logits)
    write_new(destination / "receipt.json", encode(identity))


def prediction_run(directory):
    receipt = json.loads(safe_read(directory / "receipt.json", OUTPUT_LIMIT))
    logits = safe_read(directory / "logits.jsonl", OUTPUT_LIMIT)
    if receipt["logits_sha256"] != sha256(logits).hexdigest():
        raise ValueError(f"changed model output: {directory}")
    return receipt, decode_rows(logits)


def compare(base, variant, probe_slot, witnesses):
    base_receipt, base_rows = base
    receipt, rows = variant
    if (len(rows) != len(base_rows) or receipt["records_sha256"] != base_receipt["records_sha256"]
            or receipt["model_parameters"]["token_ids"] != base_receipt["model_parameters"]["token_ids"]):
        raise ValueError("variant did not run the same inputs and operator mapping")
    base_parameters = base_receipt["model_parameters"]["probes"]
    variant_parameters = receipt["model_parameters"]["probes"]
    old = base_parameters[probe_slot]
    new = variant_parameters[probe_slot]
    if (old["index"] != new["index"] or old["output_weights"] != new["output_weights"] or old["gamma"] == 0
            or new["gamma_bf16_hex"] != "0x0000" or new["gamma"] != 0
            or base_parameters[1 - probe_slot] != variant_parameters[1 - probe_slot]):
        raise ValueError("runtime did not observe the expected surgical edit")
    ledger = []
    for before, after in zip(base_rows, rows):
        if (before["id"] != after["id"] or before["tokens"] != after["tokens"]
                or before["truncated"] != after["truncated"] or before["normalized"] != after["normalized"]
                or set(before["logits"]) != set(after["logits"])):
            raise ValueError("pre-norm computation diverged after a final norm edit")
        choices = next(pair for pair in PAIRS if set(pair) == set(before["logits"]))
        first, second = choices
        expected = -old["gamma"] * before["normalized"][probe_slot] * (
            old["output_weights"][first] - old["output_weights"][second]
        )
        actual = ((after["logits"][first] - after["logits"][second])
                  - (before["logits"][first] - before["logits"][second]))
        error = abs(actual - expected)
        if not math.isfinite(error) or error > 1e-4 + 1e-5 * abs(expected):
            raise ValueError(f"native logit margin did not match intervention prediction: {before['id']}")
        point = {"id": before["id"], "choices": choices, "predicted_first_vs_second_margin_change": expected,
                 "actual_first_vs_second_margin_change": actual, "absolute_error": error,
                 "argmax_changed": before["operator"] != after["operator"]}
        if before["id"] in witnesses:
            example = witnesses[before["id"]]
            sign = 1 if first == example["target"] else -1
            point["audit_predicted_target_margin_change"] = example["predicted_target_margin_change"]
            point["native_actual_target_margin_change"] = sign * actual
            audit_error = abs(sign * actual - example["predicted_target_margin_change"])
            point["audit_to_native_absolute_error"] = audit_error
            if audit_error > 1e-4 + 1e-5 * abs(example["predicted_target_margin_change"]):
                raise ValueError(f"train witness disagrees with prespecified intervention: {before['id']}")
        ledger.append(point)
    if set(witnesses) - {entry["id"] for entry in ledger}:
        raise ValueError("prespecified training probe missing")
    return {"coordinate": old["index"], "cases": len(ledger),
            "before_gamma": old["gamma"], "after_gamma": new["gamma"],
            "max_absolute_error": max(row["absolute_error"] for row in ledger),
            "mean_absolute_error": fmean(row["absolute_error"] for row in ledger),
            "prediction_changes": sum(row["argmax_changed"] for row in ledger), "traces": ledger}


def verify(args):
    base = prediction_run(args.baseline)
    audit_identity = None
    witnesses = {}
    if args.audit:
        audit_data = safe_read(args.audit, OUTPUT_LIMIT)
        audit_identity = sha256(audit_data).hexdigest()
        witnesses = {entry["id"]: entry for entry in json.loads(audit_data)["shortlist"][0]["examples"].values()}
    result = {"audit_sha256": audit_identity, "records_sha256": base[0]["records_sha256"],
              "tuned": compare(base, prediction_run(args.tuned), 0, witnesses),
              "sham": compare(base, prediction_run(args.sham), 1, {})}
    write_new(args.output, encode(result))


def main():
    parser = ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="mode", required=True)
    for mode in ("audit", "predict"):
        command = commands.add_parser(mode)
        for name in ("checkpoint", "venv", "records", "output"):
            command.add_argument("--" + name, type=Path, required=True)
        if mode == "predict":
            command.add_argument("--weights-sha256", default=BASELINE_WEIGHTS)
            command.add_argument("--probe", nargs=2, type=int, required=True)
    confirmation = commands.add_parser("verify")
    for name in ("baseline", "tuned", "sham", "output"):
        confirmation.add_argument("--" + name, type=Path, required=True)
    confirmation.add_argument("--audit", type=Path)
    args = parser.parse_args()
    if args.mode == "verify":
        verify(args)
    else:
        compute(args)


if __name__ == "__main__":
    main()
