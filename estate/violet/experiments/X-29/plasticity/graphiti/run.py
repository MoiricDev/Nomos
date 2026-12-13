"""Run a frozen test selection in an offline namespace with an embedded DB."""

from argparse import ArgumentParser
from hashlib import file_digest, sha256
import json
from pathlib import Path
import subprocess
import xml.etree.ElementTree as ET

HERE = Path(__file__).resolve().parent
GRAPHITI = "9b8a4630092084734b080f2e6f409c2c23bdcc3a"
SOURCE = "9d0fad5729eb1a23e0e203de2f01baed5731ae4dcf0b6042d5ae4358a87a38e0"


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("python", type=Path)
    parser.add_argument("candidate_revision")
    args = parser.parse_args()
    assert digest(args.archive / "source.tar.gz") == SOURCE
    source = args.archive / f"graphiti-{GRAPHITI}"
    output = args.archive / "test-output"
    output.mkdir(mode=0o700)
    python = args.python.resolve(strict=True)
    python_lib = python.parent.parent / "lib"
    options = [
        "/usr/bin/bwrap", "--unshare-all", "--unshare-user", "--disable-userns",
        "--new-session", "--die-with-parent", "--clearenv", "--cap-drop", "ALL",
        "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp",
        "--ro-bind", str(python), "/python/bin/python3.12",
        "--ro-bind", str(python_lib), "/python/lib",
        "--ro-bind", "/usr/lib64", "/lib64",
        "--ro-bind", str(source), "/source",
        "--ro-bind", str(args.archive / "packages"), "/packages",
        "--ro-bind", str(HERE / "test_temporal_retrieval.py"), "/candidate/test_temporal_retrieval.py",
        "--bind", str(output), "/out",
    ]
    for key, value in {
        "HOME": "/tmp", "PYTHONHOME": "/python", "PYTHONPATH": "/packages:/source",
        "PYTHONNOUSERSITE": "1", "PYTHONHASHSEED": "0", "OPENAI_API_KEY": "offline-unused",
        "GRAPHITI_TELEMETRY_ENABLED": "false", "DISABLE_NEPTUNE": "1",
        "DISABLE_NEO4J": "1", "DISABLE_FALKORDB": "1", "OMP_NUM_THREADS": "1",
    }.items():
        options.extend(("--setenv", key, value))
    cases = (HERE / "cases.txt").read_text().splitlines()
    options.extend(("--remount-ro", "/", "--chdir", "/source", "--",
                    "/python/bin/python3.12", "-B", "-m", "pytest", "-q",
                    "-p", "no:cacheprovider", "-o", "asyncio_mode=auto",
                    "--junitxml=/out/junit.xml", *cases))
    result = subprocess.run(options, capture_output=True, timeout=67, check=False)
    (output / "stdout.log").write_bytes(result.stdout)
    (output / "stderr.log").write_bytes(result.stderr)
    xml = output / "junit.xml"
    stats = ET.parse(xml).getroot().findall(".//testcase") if xml.exists() else []
    actual = {case.attrib["name"]: list(case)[0].tag if len(case) else "passed" for case in stats}
    summary = {
        "source_revision": GRAPHITI, "source_archive_sha256": SOURCE,
        "source_lock_sha256": digest(source / "uv.lock"),
        "wheel_lock_sha256": digest(args.archive / "requirements-pytest.txt"),
        "case_manifest_sha256": digest(HERE / "cases.txt"),
        "candidate_revision": args.candidate_revision,
        "candidate_sha256": digest(HERE / "test_temporal_retrieval.py"),
        "junit_sha256": digest(xml) if xml.exists() else None,
        "stdout_sha256": sha256(result.stdout).hexdigest(),
        "stderr_sha256": sha256(result.stderr).hexdigest(),
        "returncode": result.returncode, "cases": actual,
    }
    (output / "summary.json").open("x").write(json.dumps(summary, indent=2) + "\n")
    assert set(actual) == {case.split("::")[1] for case in cases} and len(stats) == len(cases)
    assert set(actual.values()) == {"passed"} and result.returncode == 0


if __name__ == "__main__":
    main()
