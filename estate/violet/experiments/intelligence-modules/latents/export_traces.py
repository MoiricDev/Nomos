"""Export the tensor-only portion of the first-case native diagnostic receipts."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

NATIVE_TRACES = {
    "coconut-prontoqa": {
        "run": "prontoqa-native-02",
        "task": "prontoqa_boolean",
        "checkpoint_revision": "4ec759a9f9b8a8e7e1a8d1e3e2d43eef969ac83f",
        "boundary": (
            "The trace observes the first case during scoring. The sixth feedback vector is "
            "part of the combined end-marker pass. The released embedding.weight alias was "
            "verified equal to base_causallm.transformer.wte.weight before loading."
        ),
    },
    "codi-gpt2": {
        "run": "gsm8k-native-trace-01",
        "task": "gsm8k_numeric",
        "checkpoint_revision": "fd641b3d3edc59e4f534b55588e906588c9e36bb",
        "boundary": (
            "The diagnostic executes the first case alone. Weight names include the upstream "
            "PEFT wrapper prefix; the first QKV feature includes base Conv1D and LoRA updates."
        ),
    },
    "lewm-pusht": {
        "run": "pusht-native-01",
        "task": "pusht_next_embedding",
        "checkpoint_revision": "22b330c28c27ead4bfd1888615af1340e3fe9052",
        "boundary": (
            "The trace observes the first case during scoring. The future frame is encoded "
            "in a separate namespace invocation. The predictor names match the state dictionary."
        ),
    },
}


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def export(module, config, runs):
    run = runs / config["run"]
    receipt = run.with_suffix(".worker.json")
    stderr = run.with_suffix(".stderr")
    worker = json.loads(receipt.read_text())
    if worker["status"] != "passed":
        raise ValueError(f"diagnostic worker did not pass: {module}")
    lines = [json.loads(line) for line in stderr.read_text().splitlines() if line.startswith("{")]
    stages = [row for row in lines if "trace" in row]
    if not stages or not all(row["finite"] and row["shape"] for row in stages):
        raise ValueError(f"incomplete or non-finite trace: {module}")
    timings = [row for row in lines if "inference_seconds" in row]
    record = {
        **config,
        "module": module,
        "scope": "read-only hooks in native CPU inference on first projected case",
        "source_revision": worker["source_revision"],
        "case_id": timings[0]["id"],
        "case_count": len(timings),
        "timing": {"first_case_seconds": timings[0]["inference_seconds"],
                   "worker_seconds": worker["elapsed_seconds"]},
        "diagnostics_sha256": digest(stderr),
        "worker_receipt_sha256": digest(receipt),
        "stages": stages,
        "parity": {"scope": "recorded within scored native arm", "separate_replay": False},
    }
    if module == "codi-gpt2":
        diagnostic = run.with_suffix(".predictions.jsonl").read_text().splitlines()
        native = (runs / "gsm8k-native-01.predictions.jsonl").read_text().splitlines()
        match = len(diagnostic) == 1 and json.loads(diagnostic[0]) == json.loads(native[0])
        if not match:
            raise ValueError("CODI first-case diagnostic prediction does not match the native arm")
        record["parity"] = {"scope": "first-case typed response", "separate_replay": True, "match": match}
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("modules", choices=tuple(NATIVE_TRACES), nargs="+")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    for module in args.modules:
        record = export(module, NATIVE_TRACES[module], args.runs)
        with (args.output / f"{module}.json").open("x") as output:
            json.dump(record, output, indent=2, allow_nan=False)
            output.write("\n")


if __name__ == "__main__":
    main()
