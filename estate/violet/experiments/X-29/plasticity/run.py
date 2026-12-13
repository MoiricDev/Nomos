"""Execute the pinned model through Violet's offline native runner."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "experiments/public-models/rust-tune"))
from model_run import SYSTEM_LIBS, file_hash, run_sandbox, write_new


def main():
    args = ArgumentParser(description=__doc__)
    args.add_argument("directory", type=Path)
    args.add_argument("runtime", type=Path)
    args.add_argument("revision")
    args.add_argument("--inputs", type=Path, default=HERE / "inputs.json")
    args.add_argument("--stage-name", default="ttt-8925d60")
    args.add_argument("--protocol", type=Path, default=HERE / "protocol.md")
    args = args.parse_args()
    lock = json.loads(args.inputs.read_text())
    records = (args.directory / "inputs.jsonl").read_bytes()
    if sha256(records).hexdigest() != lock["input_sha256"]:
        raise ValueError("source data does not match the frozen projection")
    python = (args.runtime / "bin/python").resolve(strict=True)
    site = (args.runtime / "lib/python3.12/site-packages").resolve(strict=True)
    stage = args.directory / "stage" / args.stage_name
    mounts = [
        (python, "/runtime/python/bin/python3.12"),
        (python.parent.parent / "lib", "/runtime/python/lib"),
        (site, "/runtime/packages"),
        (HERE / "infer.py", "/candidate/infer.py"),
    ]
    for entry in lock["checkpoint"]["files"]:
        path = stage / entry["path"]
        if path.stat().st_size != entry["size"] or file_hash(path) != entry["sha256"]:
            raise ValueError(f"checkpoint hash mismatch in {entry['path']}")
        mounts.append((path, f"/checkpoint/{path.name}"))
    for name in SYSTEM_LIBS:
        path = Path("/usr/lib64") / name
        if path.is_file():
            mounts.append((path.resolve(strict=True), f"/lib64/{name}"))
    env = {
        "PYTHONHOME": "/runtime/python",
        "PYTHONPATH": "/runtime/packages",
        "PYTHONDONTWRITEBYTECODE": "1",
        "PYTHONNOUSERSITE": "1",
        "HOME": "/out",
        "HF_HOME": "/out",
        "HF_HUB_OFFLINE": "1",
        "TRANSFORMERS_OFFLINE": "1",
        "HF_HUB_DISABLE_TELEMETRY": "1",
        "TOKENIZERS_PARALLELISM": "false",
        "OMP_NUM_THREADS": "2",
        "MKL_NUM_THREADS": "2",
    }
    output, wall_ns = run_sandbox(
        ["/runtime/python/bin/python3.12", "-s", "/candidate/infer.py"],
        mounts, records, env,
    )
    model_weights = next(f for f in lock["checkpoint"]["files"] if f["path"] == "model.safetensors")
    if file_hash(stage / model_weights["path"]) != model_weights["sha256"]:
        raise ValueError("the weights changed during execution")
    write_new(args.directory / "predictions.jsonl", output)
    identity = {
        "source_revision": args.revision,
        "input_manifest_sha256": file_hash(args.inputs),
        "protocol_sha256": file_hash(args.protocol),
        "bridge_sha256": file_hash(HERE / "infer.py"),
        "runner_sha256": file_hash(Path(__file__)),
        "sandbox_sha256": file_hash(ROOT / "experiments/local-benchmarks/run.py"),
        "predictions_sha256": sha256(output).hexdigest(),
        "input_sha256": lock["input_sha256"],
        "checkpoint": lock["checkpoint"],
        "runtime_python_sha256": file_hash(python),
        "package_lock_sha256": file_hash(ROOT / "experiments/composite/proposals/python-resolved.txt"),
        "elapsed_sandbox_wall_seconds": wall_ns * 1e-9,
    }
    write_new(args.directory / "identity.json", (json.dumps(identity, indent=2) + "\n").encode())


if __name__ == "__main__":
    main()
