"""Project public task data and freeze offline EqProp and BDH predictions."""

from argparse import ArgumentParser
from base64 import b64encode
import gzip
from hashlib import sha256
import json
from pathlib import Path
import struct
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "experiments/public-models/rust-tune"))
from model_run import SYSTEM_LIBS, file_hash, run_sandbox, write_new


def encoded(data):
    return b64encode(data).decode()


def save(path, value):
    write_new(path, (json.dumps(value, allow_nan=False) + "\n").encode())


def get_idx(path, dimensions, count):
    data = gzip.decompress(path.read_bytes())
    size = 4 * (2 if dimensions == 1 else 4)
    values = struct.unpack(f">{size // 4}I", data[:size])
    expected = (2049, count) if dimensions == 1 else (2051, count, 28, 28)
    elements = 1 if dimensions == 1 else 784
    if values != expected or len(data) != size + count * elements:
        raise ValueError(f"invalid MNIST IDX framing: {path.name}")
    return data[size:]


def project_eqprop(stage):
    train_x = get_idx(stage / "mnist/train-images-idx3-ubyte.gz", 3, 60000)
    train_y = get_idx(stage / "mnist/train-labels-idx1-ubyte.gz", 1, 60000)
    test_x = get_idx(stage / "mnist/t10k-images-idx3-ubyte.gz", 3, 10000)
    test_y = get_idx(stage / "mnist/t10k-labels-idx1-ubyte.gz", 1, 10000)
    return {"train_x": encoded(train_x[:1024 * 784]), "train_y": encoded(train_y[:1024]),
            "test_x": encoded(test_x[:8 * 784])}, list(test_y[:8])


def project_bdh(stage):
    data = (stage / "bdh/tinyshakespeare.txt").read_bytes()
    split = 9 * len(data) // 10
    starts = [split + 257 * index for index in range(8)]
    return {"train": encoded(data[:split]), "test": encoded(b"".join(data[i:i+64] for i in starts))}, [
        list(data[i+1:i+65]) for i in starts
    ]


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("revision")
    args = parser.parse_args()
    stage = args.archive / "stage"
    lock = json.loads((HERE / "inputs.json").read_text())
    for entry in lock["artifacts"]:
        file = stage / entry["path"]
        if file.stat().st_size != entry["bytes"] or file_hash(file) != entry["sha256"]:
            raise ValueError(f"source mismatch for {entry['path']}")
    python = (args.runtime / "bin/python").resolve(strict=True)
    mounts = [
        (python, "/runtime/python/bin/python3.12"),
        (python.parent.parent / "lib", "/runtime/python/lib"),
        (args.runtime / "lib/python3.12/site-packages", "/runtime/packages"),
        (HERE / "infer.py", "/candidate/infer.py"),
    ]
    for name in SYSTEM_LIBS:
        source = Path("/usr/lib64") / name
        if source.is_file():
            mounts.append((source.resolve(strict=True), f"/lib64/{name}"))
    env = {
        "PYTHONHOME": "/runtime/python",
        "PYTHONPATH": "/runtime/packages",
        "PYTHONNOUSERSITE": "1",
        "PYTHONDONTWRITEBYTECODE": "1",
        "HOME": "/out",
        "OMP_NUM_THREADS": "2",
        "MKL_NUM_THREADS": "2",
    }
    for mode, project, source in (
        ("eqprop", project_eqprop, stage / "eqprop/model_utils.py"),
        ("bdh", project_bdh, stage / "bdh/bdh.py"),
    ):
        archive = args.archive / ("toy-" + mode)
        archive.mkdir(mode=0o700)
        data, gold = project(stage)
        source_bytes = json.dumps(data, separators=(",", ":")).encode()
        save(archive / "gold.json", gold)
        write_new(archive / "input.json", source_bytes)
        output, wall_ns = run_sandbox(
            ["/runtime/python/bin/python3.12", "-s", "/candidate/infer.py", mode],
            [*mounts, (source, f"/sources/{source.name}")], source_bytes, env,
        )
        json.loads(output)
        write_new(archive / "predictions.json", output)
        save(archive / "identity.json", {
            "candidate_revision": args.revision, "sandbox_seconds": wall_ns * 1e-9,
            "source_sha256": file_hash(source), "protocol_sha256": file_hash(HERE / "protocol.md"),
            "input_sha256": sha256(source_bytes).hexdigest(), "predictions_sha256": sha256(output).hexdigest(),
            "gold_sha256": file_hash(archive / "gold.json"), "runtime_python_sha256": file_hash(python),
        })


if __name__ == "__main__":
    main()
