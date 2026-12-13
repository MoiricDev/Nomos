#!/usr/bin/env python3
"""Run Extropic's pinned Ising developer checks on the CPU backend."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

from arc_vsa import RUNTIME, digest, git_tree_digests, save

REVISION = "429577c7da92d2c9f6482aca17becde735759a6d"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(mode=0o700)
    source = args.inputs / "thrml-src"
    tree_file = args.inputs / "sources/extropic-ai--thrml-tree.json"
    tree = json.loads(tree_file.read_text())
    files = {entry["path"] for entry in tree["tree"] if entry["type"] == "blob"}
    required = {path for path in files if path.startswith("thrml/") and path.endswith(".py")}
    required.update(f"tests/{module}.py" for module in ("__init__", "conftest", "test_ising", "utils"))
    source_digests = git_tree_digests(tree_file, source, (source / path for path in required), REVISION)
    packages = args.inputs / "reference-py312/lib/python3.12/site-packages"
    runtime = RUNTIME / "python/cpython-3.12-linux-x86_64-gnu"
    invocation = ["/usr/bin/timeout", "--kill-after=2", "100", "/usr/bin/bwrap",
                  "--unshare-all", "--unshare-user", "--disable-userns", "--die-with-parent",
                  "--new-session", "--clearenv", "--cap-drop", "ALL",
                  "--dev", "/dev", "--size", str(32 * 1024 * 1024), "--tmpfs", "/tmp",
                  "--setenv", "HOME", "/tmp", "--setenv", "JAX_PLATFORMS", "cpu",
                  "--setenv", "PYTHONPATH", "/source:/packages", "--setenv", "OMP_NUM_THREADS", "2",
                  "--setenv", "PYTEST_DISABLE_PLUGIN_AUTOLOAD", "1",
                  "--ro-bind", "/usr/lib64", "/lib64", "--ro-bind", str(runtime), "/runtime",
                  "--ro-bind", str(packages), "/packages", "--ro-bind", str(source), "/source",
                  "--remount-ro", "/", "--chdir", "/tmp", "--", "/runtime/bin/python3.12",
                  "-Bs", "-m", "pytest", "-p", "no:cacheprovider", "-vv", "-rA", "/source/tests/test_ising.py"]
    save(args.output / "inputs.json", {"source_revision": REVISION, "source_sha256": source_digests,
                                     "packages": sorted(path.name for path in packages.glob("*.dist-info")),
                                     "runner_sha256": digest(Path(__file__)), "command": invocation})
    log = args.output / "pytest.log"
    with log.open("xb") as stream:
        result = subprocess.run(invocation, stdin=subprocess.DEVNULL, stdout=stream, stderr=subprocess.STDOUT, env={})
    save(args.output / "result.json", {"exit_code": result.returncode, "pytest_log_sha256": digest(log)})
    return result.returncode


if __name__ == "__main__":
    sys.exit(main())
