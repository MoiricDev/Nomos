"""Private crash-safe immutable files for campaign orchestration."""
from contextlib import contextmanager
from hashlib import sha256
from pathlib import Path
from tempfile import NamedTemporaryFile
import fcntl
import json
import os


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n").encode()


def digest(raw):
    return sha256(raw).hexdigest()


def read(path):
    return json.loads(Path(path).read_bytes())


def put(path, raw):
    """Publish a complete file once. A retry must have byte-identical input."""
    path = Path(path)
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    with NamedTemporaryFile(dir=path.parent, delete=False) as f:
        tmp = Path(f.name)
        try:
            f.write(raw)
            f.flush()
            os.fsync(f.fileno())
            try:
                os.link(tmp, path)
            except FileExistsError:
                if path.read_bytes() != raw:
                    raise ValueError(f"conflicting immutable input for {path.name}")
            directory = os.open(path.parent, os.O_DIRECTORY)
            try:
                os.fsync(directory)
            finally:
                os.close(directory)
        finally:
            tmp.unlink(missing_ok=True)
    return path


@contextmanager
def locked(archive):
    archive.mkdir(parents=True, exist_ok=True, mode=0o700)
    with (archive / "coordinator.lock").open("a") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        yield
