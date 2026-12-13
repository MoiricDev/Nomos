#!/usr/bin/env python3
"""Stage the pinned upstream implementations outside candidate and grader workspaces."""
import argparse
import fcntl
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from urllib.parse import urlparse

from registry import CATALOG, DEFAULT_ROOT


def git(directory, *args):
    return subprocess.check_output(["git", "-C", directory, *args], text=True).strip()


def stage(root, url):
    parts = urlparse(url).path.strip("/").split("/")
    owner, repo, _, revision = parts
    parent = root / "implementations" / owner / repo
    parent.mkdir(parents=True, exist_ok=True)
    target = parent / revision
    if not target.exists():
        with TemporaryDirectory(dir=parent) as tmp:
            candidate = Path(tmp) / "source"
            candidate.mkdir()
            git(candidate, "init", "--quiet")
            git(candidate, "fetch", "--quiet", "--depth=1", "--no-tags",
                f"https://github.com/{owner}/{repo}.git", revision)
            git(candidate, "checkout", "--quiet", "--detach", revision)
            candidate.rename(target)
    if git(target, "rev-parse", "HEAD") != revision or git(target, "status", "--porcelain"):
        raise ValueError(f"Upstream checkout differs from the pinned source: {target}")
    print(f"{owner}/{repo} {revision}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    root = parser.parse_args().root
    root.mkdir(parents=True, exist_ok=True)
    with (root / ".registry.lock").open("a") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        sources = {b["implementation"] for b in json.loads(CATALOG.read_text())["bundles"]}
        for url in sorted(s for s in sources if urlparse(s).netloc == "github.com"):
            stage(root, url)


if __name__ == "__main__":
    main()
