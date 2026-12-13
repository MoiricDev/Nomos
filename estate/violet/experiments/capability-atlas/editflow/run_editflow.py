"""Bind pinned artifacts, run the candidate offline, freeze predictions, and grade."""

import csv
from hashlib import file_digest
import json
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "local-benchmarks"))
from run import sandbox_argv, write_new  # noqa: E402


SOURCE = "8ca7a94f3b978d160fc21db7d676df9d7763a87b"
CHECKPOINT = "be50975bf28ac929f43df15d288faa61a899a199c3bbe528fbbc5142192fabb2"
CORPUS = "a6640522afe85d1963ad56c05b0ede0a0c000dddc9671758a6cc09b7a38e5232"
LIBRARIES = (
    "libstdc++.so.6", "libpthread.so.0", "libdl.so.2", "librt.so.1", "libz.so.1",
    "libbz2.so.1", "liblzma.so.5", "libcrypt.so.2", "libutil.so.1", "libgomp.so.1", "libexpat.so.1",
)


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def score(graded):
    totals = {}
    for row in csv.DictReader(graded.decode().splitlines(), delimiter="\t"):
        arm = totals.setdefault(row["arm"], {})
        for scope in ("all", row["true_operation"]):
            group = arm.setdefault(scope, {"cases": 0, "top1": 0, "top5": 0, "top1_type": 0})
            group["cases"] += 1
            for label in ("top1", "top5", "top1_type"):
                group[label] += int(row[label])
    totals["no_op"] = {"all": {"cases": 18, "top1": 0}}
    return totals


def main(archive, out):
    out.mkdir(mode=0o700)
    python = (archive / "venv/bin/python").resolve(strict=True)
    packages = archive / "venv/lib/python3.12/site-packages"
    upstream = archive / "upstream"
    checkpoint = archive / "text8.ckpt"
    corpus = archive / "text8.zip"
    assert checkpoint.stat().st_size == 2_887_183_269 and digest(checkpoint) == CHECKPOINT
    assert corpus.stat().st_size == 31_344_016 and digest(corpus) == CORPUS
    assert subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip() == SOURCE
    assert not subprocess.check_output(["git", "-C", upstream, "status", "--porcelain"])
    shutil.copyfile(archive / "runtime.requirements.txt", out / "runtime.requirements.txt")
    subprocess.run([archive / "venv/bin/python", "-B", HERE / "fixtures.py", archive, out], check=True)

    native = out / "native"
    native.mkdir()
    mounts = [
        (python, "/runtime/python/bin/python3.12"),
        (python.parent.parent / "lib", "/runtime/python/lib"),
        (packages, "/runtime/packages"),
        (upstream / "editflows", "/model/editflows"),
        (checkpoint, "/model/text8.ckpt"),
        (HERE / "native.py", "/candidate/native.py"),
        (out / "cases.jsonl", "/input/cases.jsonl"),
        (out / "bigram.npy", "/input/bigram.npy"),
    ]
    mounts.extend((Path("/usr/lib64") / name, f"/lib64/{name}") for name in LIBRARIES)
    environment = {
        "PYTHONHOME": "/runtime/python", "PYTHONPATH": "/runtime/packages:/model",
        "PYTHONDONTWRITEBYTECODE": "1", "PYTHONNOUSERSITE": "1", "HOME": "/out",
        "HF_HOME": "/out", "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1",
        "OMP_NUM_THREADS": "6", "MKL_NUM_THREADS": "6",
    }
    command = [
        "/runtime/python/bin/python3.12", "-B", "-s", "/candidate/native.py",
        "/model/text8.ckpt", "/input/cases.jsonl", "/input/bigram.npy", "/out",
    ]
    argv = sandbox_argv(command, mounts, build_output=native, environment=environment, dev_null=True)
    argv[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
    with (out / "native.log").open("xb") as err:
        subprocess.run(argv, env={}, stdout=err, stderr=err, check=True, timeout=210)
    predictions = native / "predictions.tsv"
    frozen = digest(predictions)
    for path in native.iterdir():
        path.chmod(0o400)
    subprocess.run([
        "rustc", "+1.100.0", "--edition=2024", "-O", HERE / "grade.rs", "-o", out / "grade",
    ], check=True, timeout=20)
    grade = subprocess.check_output([out / "grade", out / "targets.tsv", predictions], timeout=10)
    assert digest(predictions) == frozen
    write_new(out / "grades.tsv", grade)
    result = {
        "schema": "violet/editflow-readback/v1",
        "source_revision": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
        "upstream_revision": SOURCE,
        "checkpoint_sha256": CHECKPOINT,
        "text8_zip_sha256": CORPUS,
        "fixture": json.loads((out / "fixture.json").read_bytes()),
        "model": json.loads((native / "model.json").read_bytes()),
        "scores": score(grade),
        "files_sha256": {
            str(path.relative_to(out)): digest(path)
            for path in sorted(out.rglob("*")) if path.is_file()
        },
        "source_sha256": {
            name: digest(HERE / name)
            for name in ("protocol.md", "fixtures.py", "native.py", "grade.rs", "run_editflow.py")
        },
    }
    write_new(out / "readback.json", (json.dumps(result, indent=2) + "\n").encode())
    print(json.dumps(result["scores"], sort_keys=True))


if __name__ == "__main__":
    main(*(Path(arg).absolute() for arg in sys.argv[1:]))
