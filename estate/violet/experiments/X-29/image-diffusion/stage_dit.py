"""Stage the digest-pinned DiT release and Imagenette artifacts into a private run directory."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent


def check(path, digest, size):
    if path.stat().st_size != size:
        raise ValueError(f"incorrect byte length for {path}")
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
            raise ValueError(f"incorrect SHA-256 for {path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    entries = json.loads((HERE / "assets.json").read_text())
    for entry in entries:
        target = args.archive / "assets" / entry["path"]
        digest, size, url = entry["sha256"], entry["bytes"], entry["url"]
        target.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        if target.exists():
            check(target, digest, size)
            continue
        with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as stream:
            partial = Path(stream.name)
        try:
            subprocess.run(["curl", "--retry", "3", "--fail", "--location", "--silent",
                            "--show-error", "--output", str(partial), url], check=True)
            check(partial, digest, size)
            partial.replace(target)
        finally:
            partial.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
