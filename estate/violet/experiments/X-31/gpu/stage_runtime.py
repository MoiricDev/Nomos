"""Stage the pinned public CUDA wheelhouse without installing host packages."""

from concurrent.futures import ThreadPoolExecutor
from hashlib import file_digest, sha256
import json
from pathlib import Path
import subprocess
import sys
from urllib.request import urlopen


LOCK = Path(__file__).with_name("torch-cu126-wheels.json")
MAX_WHEELHOUSE_BYTES = 6_000_000_000
CHUNK = 4 * 1024 * 1024
PYTHON = Path("/data/violet/composite-v1/proposals/upstream/python/cpython-3.12-linux-x86_64-gnu/bin/python3.12")


def fingerprint(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def download(wheelhouse, row):
    target = wheelhouse / row["file"]
    if target.is_file():
        if target.stat().st_size != row["bytes"] or fingerprint(target) != row["sha256"]:
            raise ValueError(f"retained wheel differs from its pin: {target.name}")
        return target

    incomplete = target.with_suffix(".part")
    digest = sha256()
    with urlopen(row["url"], timeout=30) as source, incomplete.open("wb") as sink:
        remaining = row["bytes"]
        while remaining:
            data = source.read(min(CHUNK, remaining))
            if not data:
                raise ValueError(f"truncated download: {target.name}")
            digest.update(data)
            sink.write(data)
            remaining -= len(data)
        if source.read(1) or digest.hexdigest() != row["sha256"]:
            raise ValueError(f"wheel differs from its pin: {target.name}")
    incomplete.chmod(0o400)
    incomplete.rename(target)
    print(f"Verified {target.name}", flush=True)
    return target


def inventory(packages):
    return {
        path.relative_to(packages).as_posix(): {
            "size": path.stat().st_size, "sha256": fingerprint(path),
        }
        for path in sorted(packages.rglob("*"))
        if path.is_file()
    }


def main():
    root = Path(sys.argv[1]).resolve(strict=True)
    wheelhouse = root / "wheelhouse"
    wheelhouse.mkdir(mode=0o700, exist_ok=True)
    packages = root / "site-packages"
    temporary_packages = root / "site-packages.partial"
    manifest = root / "installed.json"

    lock = json.loads(LOCK.read_text())
    rows = lock["wheels"]
    if (sum(row["bytes"] for row in rows) != lock["wheelhouse_bytes"]
            or lock["wheelhouse_bytes"] > MAX_WHEELHOUSE_BYTES):
        raise ValueError("runtime wheelhouse exceeds the approved staging budget")
    if any(path.exists() for path in (packages, temporary_packages, manifest)):
        raise ValueError("installed or partial package tree already exists")

    with ThreadPoolExecutor(max_workers=2) as executor:
        wheels = list(executor.map(lambda row: download(wheelhouse, row), rows))
    subprocess.run(
        ["/usr/bin/uv", "--no-cache", "pip", "install", "--offline", "--no-index", "--no-deps",
         "--python", str(PYTHON), "--target", str(temporary_packages), *map(str, wheels)],
        check=True,
    )
    files = inventory(temporary_packages)
    temporary_packages.rename(packages)
    with manifest.open("x") as stream:
        json.dump({"wheel_lock_sha256": fingerprint(LOCK),
                   "package_bytes": sum(row["size"] for row in files.values()),
                   "files": files}, stream, indent=2)
        stream.write("\n")
    manifest.chmod(0o400)


if __name__ == "__main__":
    main()
