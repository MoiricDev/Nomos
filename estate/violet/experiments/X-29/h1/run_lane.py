"""Run one fresh offline H1 candidate per public request and freeze each submission."""
import argparse
from functools import partial
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from time import monotonic_ns

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "local-benchmarks"))
from campaign_runner import decode, encode, request_id
from candidate_build import file_hash
from run import limits, sandbox_argv, write_new

ARMS = ["flat_off", "flat_on", "structured_off", "structured_on", "general_control"]


def decision(binary, line, mounts):
    command = sandbox_argv(["/candidate/program"], [(binary, "/candidate/program"), *mounts])
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
        start = monotonic_ns()
        try:
            result = subprocess.run(command, input=line, stdout=output, stderr=errors, env={},
                                    preexec_fn=partial(limits, False, limit_cpu=False), timeout=120)
        except subprocess.TimeoutExpired:
            return "timeout", None, monotonic_ns() - start
        elapsed = monotonic_ns() - start
        if result.returncode:
            errors.seek(0)
            if errors.read(4096).startswith(b"bwrap:"):
                raise RuntimeError("Bubblewrap could not instantiate candidate sandbox")
            return "candidate_error", None, elapsed
        output.seek(0)
        result = output.read(8193)
    if len(result) > 8192:
        return "overlength", None, elapsed
    try:
        reply = decode(result)
        if (type(reply) is not dict or reply.keys() != {"id", "status", "prediction", "program"}
                or reply["id"] != request_id(decode(line)) or reply["status"] not in
                {"answered", "abstained", "invalid_program"}):
            raise ValueError("unexpected candidate reply")
        if (reply["status"] == "answered") != (reply["prediction"] is not None):
            raise ValueError("candidate status and prediction disagree")
    except (ValueError, TypeError, RecursionError):
        return "invalid_output", None, elapsed
    return reply["status"], reply, elapsed


def run(binary, model, manifest, output, images):
    input_hash = file_hash(manifest)
    binary_hash = file_hash(binary)
    model_hash = file_hash(model)
    output.mkdir(mode=0o700)
    predictions, timing, seen, raw_inputs = [], [], set(), {}
    for line in manifest.read_bytes().splitlines(keepends=True):
        row = decode(line)
        ident = request_id(row)
        case = row["case"]
        arm = case["arm"]
        key = (case["dataset"], ident, arm)
        if key in seen or arm not in ARMS:
            raise ValueError("public manifest repeats an arm or uses an unsupported arm")
        seen.add(key)
        mounts = []
        if case["dataset"] == "cogs":
            mounts.append((model, "/input/cogs-model.json"))
        if case["dataset"] == "cogent_raw_image":
            if not images or not ident.isascii() or not ident.replace("-", "").replace("_", "").isalnum():
                raise ValueError("raw pixel request requires an opaque safe ID and image directory")
            image = images / f"{ident}.png"
            image_hash = file_hash(image)
            if raw_inputs.setdefault(ident, image_hash) != image_hash:
                raise ValueError("paired arms received different image bytes")
            mounts.append((image, "/input/image.png"))
        if len(line) > 32768:
            raise ValueError("public request exceeds static comparison limit")
        status, response, elapsed = decision(binary, line, mounts)
        shared = {"dataset": case["dataset"], "id": ident, "arm": arm}
        predictions.append(shared | {"status": status, "prediction": response["prediction"] if response else None,
                                    "program": response["program"] if response else None})
        timing.append(shared | {"elapsed_ns": elapsed, "request_bytes": len(line),
                                "answer_bytes": len(encode(response)) if response else None})
    if not predictions or (input_hash, binary_hash, model_hash) != tuple(map(file_hash, (manifest, binary, model))):
        raise ValueError("missing requests or mutable candidate input")
    for ident, old in raw_inputs.items():
        if old != file_hash(images / f"{ident}.png"):
            raise ValueError("image changed while frozen arms ran")
    for name, rows in (("predictions.jsonl", predictions), ("timing.jsonl", timing)):
        write_new(output / name, b"".join(map(encode, rows)))
    write_new(output / "identity.json", encode({
        "manifest_sha256": input_hash, "binary_sha256": binary_hash, "model_sha256": model_hash,
        "images_sha256": raw_inputs, "predictions_sha256": file_hash(output / "predictions.jsonl"),
        "timing_sha256": file_hash(output / "timing.jsonl"), "attempted": len(predictions),
    }))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=lambda value: Path(value).resolve())
    parser.add_argument("model", type=lambda value: Path(value).resolve())
    parser.add_argument("manifest", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--images", type=lambda value: Path(value).resolve())
    opts = parser.parse_args()
    run(opts.binary, opts.model, opts.manifest, opts.output, opts.images)
