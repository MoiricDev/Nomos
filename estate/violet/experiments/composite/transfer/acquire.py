#!/usr/bin/python3
"""Acquire content-addressed public transfer inputs before offline execution."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
from tempfile import TemporaryDirectory

from humaneval import PARQUET_SHA256, digest
from swe import REVIEW


HE = "https://huggingface.co/datasets/bigcode/humanevalpack/resolve/9a41762f73a8cb23bb5811b73d5aab164efcf378"
SWE = "https://huggingface.co/datasets/ByteDance-Seed/Multi-SWE-bench/resolve/56ff018c04a38e27ada1e9d0a6d5839a51f88f0d"
HE_HARNESS = "https://raw.githubusercontent.com/bigcode-project/bigcode-evaluation-harness/8fc5bae6479c4fbbb28c3f8b644f6a15b3f3b5bd"
HE_METRIC = "https://huggingface.co/spaces/Muennighoff/code_eval_octopack/raw/fee8e8d8ff689a4489e153233778dd36f865e7aa"
SWE_HARNESS = "https://codeload.github.com/multi-swe-bench/multi-swe-bench/tar.gz/24f493f8a103e72312ded4f6b9c89f081d69cb09"


def download(path, url, expected):
    if not path.exists():
        with TemporaryDirectory(dir=path.parent) as folder:
            temporary = Path(folder) / path.name
            subprocess.run(["curl", "--fail", "--silent", "--show-error", "--location", "--retry", "2",
                            "--output", str(temporary), url], check=True)
            if digest(temporary) != expected:
                raise ValueError(f"download digest mismatch: {path.name}")
            temporary.rename(path)
    elif digest(path) != expected:
        raise ValueError(f"existing archive digest mismatch: {path.name}")


def acquire(root):
    raw = root / "raw"
    raw.mkdir(parents=True, exist_ok=True)
    inputs = {
        "humanevalpack-rust.parquet": (HE + "/rust/test-00000-of-00001.parquet", PARQUET_SHA256),
        "humanevalpack-upstream.py": (HE_HARNESS + "/bigcode_eval/tasks/humanevalpack.py",
                                    "27fdc677637febcac9d6cb6687c7f7df6f7a9f8102b4b508685eac5ec5557b7a"),
        "humaneval-native.py": (HE_METRIC + "/execute.py",
                               "2143dc31471b777b37214376b9b48ec95baf5b00e501a8b9bff6bff96d267b4a"),
        "humaneval-metric.py": (HE_METRIC + "/code_eval_octopack.py",
                               "ed2534cdddc4f295a5b5f079a2e20012ec3021c9f9b74dd77969606fc24dab44"),
        "swe-harness.tar.gz": (SWE_HARNESS,
                              "ad2786dba9e03f34bc8d700248a901ef40af6bc6472b92b2959407def9ee7dd7"),
    }
    review = json.loads(REVIEW.read_text())
    inputs.update({name: (SWE + "/rust/" + name, value) for name, value in review["dataset_sha256"].items()})
    for filename, (url, expected) in inputs.items():
        download(raw / filename, url, expected)

    repositories = raw / "repository"
    repositories.mkdir(exist_ok=True)
    for case_id, spec in review["reviewed"].items():
        org, rest = case_id.split("__", 1)
        repo, _ = rest.rsplit("-", 1)
        tarball = repositories / f"{case_id}.tar.gz"
        download(tarball, f"https://codeload.github.com/{org}/{repo}/tar.gz/{spec['base']}", spec["archive_sha256"])
        target = repositories / case_id
        if not target.exists():
            with TemporaryDirectory(dir=repositories) as folder:
                with tarfile.open(tarball, "r:gz") as archive:
                    archive.extractall(folder, filter="data")
                entries = list(Path(folder).iterdir())
                if len(entries) != 1 or not entries[0].is_dir():
                    raise ValueError(f"unexpected top-level archive entries: {case_id}")
                shutil.move(entries[0], target)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--images", action="store_true", help="also fetch exact native OCI images")
    args = parser.parse_args()
    acquire(args.root)
    if args.images:
        review = json.loads(REVIEW.read_text())
        for spec in review["reviewed"].values():
            subprocess.run(["podman", "pull", spec["image"]], check=True)


if __name__ == "__main__":
    main()
