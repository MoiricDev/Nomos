"""Run an answer-free visual projection in the existing offline sandbox."""

from argparse import ArgumentParser
from hashlib import file_digest, sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryFile
from time import monotonic_ns

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "local-benchmarks"))
from run import sandbox_argv, write_new


MODEL_REVISION = "d039ab0d4b9311b617e8ffec1d06c8464364aeb3"
WEIGHTS_SHA256 = "74dea5904032e5ae99a2e0eef5179e6ac0f1dedc3ab0c7c2a5d4d387c843203e"
RUNTIME = Path("/data/violet/composite-v1/proposals/upstream")
PILLOW = Path("/data/violet/public-models/module-survey-01/latents/runtime")
LIBS = (
    "libstdc++.so.6",
    "libpthread.so.0",
    "libdl.so.2",
    "librt.so.1",
    "libz.so.1",
    "libbz2.so.1",
    "liblzma.so.5",
    "libcrypt.so.2",
    "libutil.so.1",
    "libgomp.so.1",
    "libexpat.so.1",
)
MODEL_ASSETS = (
    "added_tokens.json",
    "chat_template.json",
    "config.json",
    "generation_config.json",
    "merges.txt",
    "model.safetensors",
    "preprocessor_config.json",
    "processor_config.json",
    "special_tokens_map.json",
    "tokenizer.json",
    "tokenizer_config.json",
    "vocab.json",
)
BYTE_LIMIT = 128 * 1024


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--case-count", type=int, choices=(4, 8), default=8)
    args = parser.parse_args()
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    if revision != args.commit:
        raise ValueError("runner differs from requested immutable commit")
    subprocess.run(["git", "diff", "--exit-code", revision, "--", str(HERE)], check=True)
    args.output.mkdir(mode=0o700)
    checkpoint = args.bundle / "model"
    manifest = args.bundle / "model-manifest.json"
    release = json.loads(manifest.read_text())
    hashes = {item["path"]: item["sha256"] for item in release["files"]}
    if release["revision"] != MODEL_REVISION or hashes["model.safetensors"] != WEIGHTS_SHA256:
        raise ValueError("unexpected checkpoint identity")
    if any(digest(checkpoint / name) != hashes[name] for name in MODEL_ASSETS):
        raise ValueError("checkpoint files differ from locked hashes")
    dataset = (args.inputs / "cases.jsonl").read_bytes()
    rows = [json.loads(line) for line in dataset.splitlines()]
    identifiers = [f"case-{index:02}" for index in range(args.case_count)]
    if [row["id"] for row in rows] != identifiers:
        raise ValueError("case manifest differs from expected ordered public frame")
    mounts = [
        (RUNTIME / "python/cpython-3.12-linux-x86_64-gnu", "/runtime/python"),
        (RUNTIME / "venv/lib/python3.12/site-packages", "/runtime/packages"),
        (HERE / "predict.py", "/candidate/predict.py"),
        (args.inputs / "cases.jsonl", "/input/cases.jsonl"),
    ]
    mounts.extend((PILLOW / name, f"/runtime/pillow/{name}")
                  for name in ("PIL", "pillow.libs", "pillow-12.2.0.dist-info"))
    mounts.extend((checkpoint / name, f"/checkpoint/{name}") for name in MODEL_ASSETS)
    mounts.extend((args.inputs / f"{case_id}.png", f"/input/{case_id}.png") for case_id in identifiers)
    mounts.extend((Path("/usr/lib64") / name, f"/lib64/{name}") for name in LIBS)
    env = {
        "PYTHONPATH": "/runtime/packages:/runtime/pillow",
        "HOME": "/out",
        "HF_HOME": "/out",
        "HF_HUB_OFFLINE": "1",
        "TRANSFORMERS_OFFLINE": "1",
        "HF_HUB_DISABLE_TELEMETRY": "1",
        "PYTHONNOUSERSITE": "1",
        "TOKENIZERS_PARALLELISM": "false",
        "CUDA_VISIBLE_DEVICES": "",
        "OMP_NUM_THREADS": "4",
        "MKL_NUM_THREADS": "4",
    }
    command = ["/runtime/python/bin/python3.12", "-B", "-s", "/candidate/predict.py"]
    sandbox = sandbox_argv(command, mounts, environment=env, dev_null=True)
    sandbox[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
    start = monotonic_ns()
    with TemporaryFile() as stdout, TemporaryFile() as stderr:
        try:
            status = subprocess.run(sandbox, env={}, stdout=stdout, stderr=stderr, timeout=240).returncode
        except subprocess.TimeoutExpired:
            status = 124
        elapsed = monotonic_ns() - start
        stdout.seek(0)
        stderr.seek(0)
        output = stdout.read(BYTE_LIMIT + 1)
        diagnostic = stderr.read(BYTE_LIMIT)
    write_new(args.output / "stderr.log", diagnostic)
    write_new(args.output / "candidate.stdout", output)
    if len(output) > BYTE_LIMIT:
        status = 90
    malformed = None
    if status == 0:
        try:
            predictions = [json.loads(line) for line in output.splitlines()]
            if [row["id"] for row in predictions] != identifiers:
                raise ValueError("prediction frame differs from the frozen cohort")
            for given, result in zip(rows, predictions, strict=True):
                if (given["image_sha256"] != result["image_sha256"]
                        or sha256(given["question"].encode()).hexdigest() != result["question_sha256"]):
                    raise ValueError("candidate received different evidence")
        except (KeyError, ValueError) as error:
            malformed = str(error)
            status = 91
    if status == 0:
        write_new(args.output / "predictions.jsonl", output)
    receipt = {
        "git_commit": revision,
        "candidate_exit": status,
        "malformed": malformed,
        "case_count": len(rows),
        "model_revision": MODEL_REVISION,
        "model_manifest_sha256": digest(manifest),
        "weights_sha256": WEIGHTS_SHA256,
        "dataset_sha256": sha256(dataset).hexdigest(),
        "candidate_stdout_sha256": sha256(output).hexdigest(),
        "candidate_sha256": digest(HERE / "predict.py"),
        "launcher_sha256": digest(Path(__file__)),
        "sandbox_sha256": digest(HERE.parents[1] / "local-benchmarks/run.py"),
        "command_wall_ns": elapsed,
        "runtime": {
            "python_sha256": digest(RUNTIME / "python/cpython-3.12-linux-x86_64-gnu/bin/python3.12"),
            "torch_record_sha256": digest(RUNTIME / "venv/lib/python3.12/site-packages/torch-2.8.0+cpu.dist-info/RECORD"),
            "transformers_record_sha256": digest(RUNTIME / "venv/lib/python3.12/site-packages/transformers-4.51.3.dist-info/RECORD"),
            "pillow_record_sha256": digest(PILLOW / "pillow-12.2.0.dist-info/RECORD"),
        },
    }
    write_new(args.output / "inference.json", (json.dumps(receipt, indent=2) + "\n").encode())
    if status:
        sys.stderr.write(diagnostic.decode(errors="replace"))
    return status


if __name__ == "__main__":
    raise SystemExit(main())
