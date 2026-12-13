"""Launch the released XSum codec with only its public fixture and weights."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess

REGISTRY = Path("/data/violet/public-models")
RUNTIME = Path("/data/violet/composite-v1/proposals/upstream")
SOURCE_REV = "c70274273f489abc73832b2b98584a8483b6b203"
WEIGHT_REV = "d342ce8aaea58830eef3b8ad473664673e41f692"
BPE_REV = "607a30d783dfa663caf39e06633721c8d4cfcd7e"
SOURCE_FILES = {
    "models/__init__.py": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "models/common.py": "41b7c2c653d7ba312d583caca878ea3708d83da1a770b0b39651dbfd19754b73",
    "models/quant.py": "5fd16053a826a5a0af580715a79bb03dc3eea49669514969c1086c445e9c9e2b",
    "models/vae.py": "7d393b56813342278def3b053e83ec4ff4e56a492e4ddf2a2441e1c9f78d4317",
    "models/vqvae.py": "9873af280da08ca39360388f652f993f17ace761a751ffa812caa706f66f592b",
    "tokenization/__init__.py": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "tokenization/hf_tokenizer.py": "76438d8e102a365cb30fd053e47ca138712649c893a06a92b0cc1448b5dcd49d",
    "tokenization/tokenizer.py": "e527d47e4ed8634c673d48a872a07c9cc8828d30988331de2d4bd3b7c21ddcb7",
    "tokenization/vqvae_tokenizer.py": "8fd909578fd384da49ebf44d1589f414c43860a6a84cb85e2c6659a6b0ff37ee",
    "utils/__init__.py": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "utils/misc.py": "7e766c7ee036648f4959323ab671e6a7c5d3e873adb9ed60fbec83497728b452",
    "utils/registry.py": "28ecdf5be072c55e18348e519b5bd079c58dee085561abfb3f4587e5eac7938a",
}
WEIGHT_FILES = {
    "config.yaml": "5dee6b7339645a22362f695fbadb27df6e5254db2d3be0bff8516138d95da493",
    "tokenizer.pt": "1f806ddaf8e023d1933e95efeabcaaf99f795576c0a05045f1a0f9389ab34fa7",
}
BPE_FILES = {
    "config.json": "0daed7749b4f02b8f76240d5444551d7b08712dab4d0adb8239c56ba823bb7b4",
    "merges.txt": "1ce1664773c50f3e0cc8842619a93edc4624525b728b188a9e0be33b7726adc5",
    "tokenizer.json": "8414cab924d8b9b33013f0d221c5862f365ee9be39c5c2bfae8a5a9e970478a6",
    "tokenizer_config.json": "5e04eb606e3a1583530a42e36c2a6b6615c86f34fe77e44d9ddeb43ff940931f",
    "vocab.json": "196139668be63f3b5d6574427317ae82f612a97c5d1cdaf36ed2256dbf636783",
}


def digest(path):
    with path.open("rb") as stream:
        check = sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            check.update(block)
        return check.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("public", type=Path)
    parser.add_argument("public_sha256")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    source = REGISTRY / "implementations/HazyResearch/ncm" / SOURCE_REV
    weights = REGISTRY / "baselines/ncm-xsum" / WEIGHT_REV / "xsum"
    gpt2 = REGISTRY / "baselines/gpt2" / BPE_REV
    probe = Path(__file__).with_name("probe.py").resolve(strict=True)
    public = args.public.resolve(strict=True)
    mounts = [
        (RUNTIME / "python/cpython-3.12-linux-x86_64-gnu", "/runtime/python"),
        (RUNTIME / "venv/lib/python3.12/site-packages", "/runtime/packages"),
        (REGISTRY / "runtime/ncm-extras", "/runtime/extras"),
        (probe, "/app/probe.py"),
        (public, "/inputs/public.tsv"),
    ]
    lock = {"public_sha256": args.public_sha256, "probe_sha256": digest(probe),
            "upstream_source_revision": SOURCE_REV, "weights_revision": WEIGHT_REV,
            "gpt2_revision": BPE_REV, "files": {}}
    if digest(public) != args.public_sha256:
        raise ValueError("Source-only input does not match frozen fixture")
    for directory, target, hashes in [(source, "/inputs/native/", SOURCE_FILES),
                                       (weights, "/inputs/", WEIGHT_FILES),
                                       (gpt2, "/inputs/gpt2/", BPE_FILES)]:
        for name, expected in hashes.items():
            original, mounted = directory / name, target + name
            if digest(original) != expected:
                raise ValueError(f"Public dependency digest mismatch: {original}")
            mounts.append((original, mounted))
            lock["files"][mounted] = expected

    args.output.mkdir(mode=0o700)
    command = [
        "/usr/bin/timeout", "--kill-after=2", "90",
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL",
        "--ro-bind", "/usr/lib64", "/lib64", "--dev", "/dev", "--size", "16777216",
        "--tmpfs", "/tmp", "--setenv", "HOME", "/tmp", "--setenv", "LANG", "C.UTF-8",
        "--setenv", "PYTHONPATH", "/runtime/extras:/runtime/packages",
        "--setenv", "HF_HUB_OFFLINE", "1", "--setenv", "TRANSFORMERS_OFFLINE", "1",
        "--setenv", "TORCH_FORCE_WEIGHTS_ONLY_LOAD", "1",
        "--setenv", "TOKENIZERS_PARALLELISM", "false", "--setenv", "CUDA_VISIBLE_DEVICES", "",
    ]
    for original, mounted in mounts:
        command.extend(("--ro-bind", str(original), mounted))
    command += ["--bind", str(args.output.resolve()), "/outputs", "--remount-ro", "/",
                "--chdir", "/tmp", "--", "/runtime/python/bin/python3.12",
                "-B", "-s", "/app/probe.py"]
    lock["sandbox_argv"] = command
    lock_path = args.output.with_suffix(".lock.json")
    with lock_path.open("x", encoding="utf-8") as stream:
        json.dump(lock, stream, indent=2, sort_keys=True)
        stream.write("\n")
    return subprocess.run(command, env={}, stdin=subprocess.DEVNULL, check=False).returncode


if __name__ == "__main__":
    raise SystemExit(main())
