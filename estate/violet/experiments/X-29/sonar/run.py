"""Host projection, network-isolated native execution and separate FLORES grading."""

import argparse
from hashlib import sha256
import importlib.util
import json
from pathlib import Path
import subprocess
import time

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location(
    "violet_offline", HERE.parents[1] / "local-benchmarks/run.py"
)
offline = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(offline)
SOURCE_DIGEST = {
    "eng": "612e9fbe87997617c0fa8fa8929654a4f49b728d96738112c2b86ef6a1d78d88",
    "fra": "82f5b000db419ef9254eea7857cce82943b361090942f17ed696e3dce2944f42",
}
MARIAN_FILES = (
    "config.json",
    "generation_config.json",
    "pytorch_model.bin",
    "source.spm",
    "target.spm",
    "tokenizer_config.json",
    "vocab.json",
)


def dump(path, obj):
    with path.open("x") as out:
        json.dump(obj, out, ensure_ascii=False, indent=2, allow_nan=False)
        out.write("\n")


def digest(path):
    import hashlib

    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def sentences(root, lang):
    source = root / "source" / "flores200_dataset" / "devtest" / f"{lang}_Latn.devtest"
    if digest(source) != SOURCE_DIGEST[lang]:
        raise ValueError("incorrect original FLORES devtest source")
    rows = source.read_text().splitlines()
    if len(rows) != 1012 or not all(rows[:8]):
        raise ValueError("invalid FLORES denominator")
    return rows[:8]


def evaluate(root, stage, inputs):
    venv = root / "venv"
    runtime = (venv / "bin/python").resolve(strict=True)
    vendor = root / "source"
    packages = venv / "lib/python3.12/site-packages"
    mounts = [
        (runtime, "/runtime/python/bin/python3.12"),
        (runtime.parent.parent / "lib", "/runtime/python/lib"),
        (packages, "/runtime/packages"),
        (HERE / "native.py", "/candidate/native.py"),
        (Path("/usr/lib64"), "/lib64"),
        (venv / "lib/libtbb.so.12", "/runtime/vendor/libtbb.so.12"),
    ]
    pins = {}
    if stage == "marian":
        assets = [(vendor / "marian" / n, f"/marian/{n}") for n in MARIAN_FILES]
    else:
        step = "encoder" if stage == "encode" else "decoder"
        names = [f"sonar_text_{step}.pt", "sentencepiece.source.256000.model"]
        assets = [(vendor / n, f"/weights/{n}") for n in names]
        mounts.append((HERE / "cards", "/cards"))
    expected_pins = json.loads((HERE / "artifacts.json").read_text())
    for source, target in assets:
        key = target.rsplit("/", 1)[-1]
        if stage == "marian":
            key = f"marian/{key}"
        pins[key] = digest(source)
        if pins[key] != expected_pins[key]:
            raise ValueError(f"artifact mismatch: {key}")
    environment = {
        "PYTHONHOME": "/runtime/python",
        "PYTHONPATH": "/runtime/packages",
        "HOME": "/out",
        "PYTHONDONTWRITEBYTECODE": "1",
        "PYTHONNOUSERSITE": "1",
        "HF_HUB_OFFLINE": "1",
        "TRANSFORMERS_OFFLINE": "1",
        "HF_HOME": "/out",
        "LANG": "C.UTF-8",
        "FAIRSEQ2_USER_ASSET_DIR": "/cards",
        "FAIRSEQ2_CACHE_DIR": "/out",
        "LD_LIBRARY_PATH": "/runtime/vendor:/runtime/packages/torch/lib:/lib64",
        "OMP_NUM_THREADS": "4",
        "MKL_NUM_THREADS": "4",
        "TOKENIZERS_PARALLELISM": "false",
    }
    command = ["/runtime/python/bin/python3.12", "-s", "/candidate/native.py", stage]
    argv = offline.sandbox_argv(
        command, mounts + assets, environment=environment, dev_null=True
    )
    argv[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom", "--proc", "/proc"]
    started = time.monotonic()
    request = json.dumps(inputs, ensure_ascii=False).encode()
    run = subprocess.run(argv, input=request, capture_output=True, timeout=600, env={})
    if run.returncode:
        raise RuntimeError(run.stderr.decode(errors="replace")[-6500:])
    if len(run.stdout) > 131072:
        raise ValueError("oversized native output")
    result = json.loads(run.stdout)
    result["phase_wall_seconds"] = time.monotonic() - started
    result["input_sha256"] = sha256(request).hexdigest()
    result["assets"] = pins
    return result


def grade(root, product):
    from sacrebleu.metrics import CHRF

    source, refs = sentences(root, "eng"), sentences(root, "fra")
    sonar = json.loads((product / "decode.json").read_text())
    systems = {
        "identity_en_en": (source, source),
        "copy_en_fr": (source, refs),
        "sonar_en_en": (sonar["english"], source),
        "sonar_en_fr": (sonar["french"], refs),
        "shuffled_en_fr": (sonar["shuffled_french"], refs),
        "restored_en_fr": (sonar["restored_french"], refs),
    }
    marian = product / "marian.json"
    if marian.exists():
        systems["marian_en_fr"] = (json.loads(marian.read_text())["french"], refs)
    metric = CHRF(word_order=2)
    scores = {}
    for system, (predictions, targets) in systems.items():
        if len(predictions) != 8 or not all(isinstance(p, str) for p in predictions):
            raise ValueError(f"incomplete predictions: {system}")
        scores[system] = {
            "exact": sum(p == t for p, t in zip(predictions, targets, strict=True)),
            "corpus_chrfpp": metric.corpus_score(predictions, [targets]).score,
            "per_row_chrfpp": [
                metric.sentence_score(p, [t]).score
                for p, t in zip(predictions, targets, strict=True)
            ],
        }
    return {
        "rows": 8,
        "flores_devtest_indices": list(range(8)),
        "scores": scores,
        "metric": str(metric.get_signature()),
        "embedding_sha_restored": sonar["initial_sha256"] == sonar["restored_sha256"],
        "translated_outputs_restored": sum(
            a == b
            for a, b in zip(sonar["french"], sonar["restored_french"], strict=True)
        ),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("product", type=Path)
    parser.add_argument("stage", choices=["encode", "decode", "marian", "grade"])
    args = parser.parse_args()
    args.product.mkdir(exist_ok=True, parents=True)
    if args.stage == "grade":
        record = grade(args.root, args.product)
    elif args.stage == "decode":
        vectors = json.loads((args.product / "encode.json").read_text())
        record = evaluate(args.root, args.stage, {"vectors": vectors["vectors"]})
    else:
        record = evaluate(args.root, args.stage, sentences(args.root, "eng"))
    dump(args.product / f"{args.stage}.json", record)


if __name__ == "__main__":
    main()
