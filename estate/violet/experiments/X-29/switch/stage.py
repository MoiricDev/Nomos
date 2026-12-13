"""Stage the registered checkpoints and C4 shard into a private run directory."""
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
    for directory in ("source", "inputs", "results"):
        (args.archive / directory).mkdir(mode=0o700, parents=True, exist_ok=True)
    for relative, digest, size, url in json.loads((HERE / "assets.json").read_text()):
        target = args.archive / relative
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
    source = args.archive / "source"
    with (source / "c4-validation.00000-of-00008.json.gz").open("rb") as data:
        prefix = data.read(65536)
    path = source / "prefix.gz"
    if path.exists():
        if path.read_bytes() != prefix:
            raise ValueError("staged C4 prefix differs from the registered shard")
    else:
        with path.open("xb") as stream:
            stream.write(prefix)


if __name__ == "__main__":
    main()
