"""SQLite and content-addressed host for the Violet case reducer."""

import argparse
import fcntl
from importlib.util import module_from_spec, spec_from_file_location
import os
from pathlib import Path
import re
import sqlite3
import stat
import subprocess
from contextlib import contextmanager
from time import monotonic_ns


HERE = Path(__file__).resolve().parent
SPEC = spec_from_file_location("violet_world_storage", HERE.parent / "X-30/state/journal.py")
STORAGE = module_from_spec(SPEC)
SPEC.loader.exec_module(STORAGE)
OBJECT_LIMIT = 16 * 1024 * 1024
MAX_RESPONSE_BYTES = 16 * 1024 * 1024
SCHEMA = 2
SHA256 = re.compile(r"[0-9a-f]{64}\Z")


def private_directory(path):
    path.mkdir(mode=0o700, exist_ok=True)
    metadata = path.lstat()
    if (not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != os.getuid()
            or metadata.st_mode & 0o077 or path.resolve(strict=True) != path):
        raise ValueError(f"expected an owned private directory: {path}")
    return path


def file_bytes(path, maximum=OBJECT_LIMIT):
    fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
    with os.fdopen(fd, "rb") as stream:
        if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
            raise ValueError(f"expected a regular file: {path}")
        data = stream.read(maximum + 1)
    if len(data) > maximum:
        raise ValueError(f"file exceeds byte limit: {path}")
    return data


def resource_ids(event):
    data = event["data"]
    if data["kind"] == "admit":
        return [data["input_sha256"], *data["dependencies"]]
    if data["kind"] == "completed":
        return [sha for sha in (data["receipt_sha256"], data["completion"].get("output_sha256")) if sha is not None]
    return []


def unique_event(kind, identity, **fields):
    return {"id": f"{kind}.{STORAGE.digest(identity.encode())}",
            "data": {"kind": kind, **fields}}


class Store:
    """Trusted local host. Candidate processes receive only adapter inputs."""

    def __init__(self, root, core_binary):
        self.root = private_directory(Path(root).absolute())
        self.objects = private_directory(self.root / "objects")
        self.receipts = private_directory(self.root / "receipts")
        self.locks = private_directory(self.root / "locks")
        self.database = self.root / "lifecycle.sqlite"
        self.binary = Path(core_binary).resolve(strict=True)
        self.binary_sha256 = STORAGE.digest(file_bytes(self.binary, 256 * 1024 * 1024))
        # SQLite and its WAL are inside the owner-only archive.
        if self.database.is_symlink():
            raise ValueError("journal database must not be a symlink")
        with self._connect(write=True, initialize=True):
            pass

    @contextmanager
    def _connect(self, write, initialize=False):
        for suffix in ("", "-wal", "-shm"):
            if self.database.with_name(self.database.name + suffix).is_symlink():
                raise ValueError("journal path must not be a symlink")
        connection = sqlite3.connect(self.database, timeout=10, isolation_level=None)
        try:
            if initialize:
                connection.execute("PRAGMA journal_mode=WAL")
            if write:
                connection.execute("PRAGMA synchronous=FULL")
            connection.execute("BEGIN IMMEDIATE" if write else "BEGIN")
            version = connection.execute("PRAGMA user_version").fetchone()[0]
            if version == 0 and initialize:
                if connection.execute("SELECT 1 FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'").fetchone():
                    raise ValueError("refusing to initialize an unrelated database")
                connection.execute("CREATE TABLE events(seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, payload BLOB NOT NULL, chain TEXT NOT NULL)")
                connection.execute("CREATE TABLE journal_head(singleton INTEGER PRIMARY KEY CHECK(singleton=1), seq INTEGER NOT NULL, chain TEXT NOT NULL, reducer TEXT NOT NULL)")
                connection.execute("INSERT INTO journal_head VALUES (1,0,?,?)", (STORAGE.ZERO, self.binary_sha256))
                connection.execute(f"PRAGMA user_version={SCHEMA}")
            elif version != SCHEMA:
                raise ValueError("unsupported lifecycle archive version")
            if connection.execute("SELECT reducer FROM journal_head WHERE singleton=1").fetchone() != (self.binary_sha256,):
                raise ValueError("reducer does not match the sealed archive")
            yield connection
            connection.commit()
        finally:
            connection.close()

    def put(self, data):
        if not isinstance(data, bytes) or len(data) > OBJECT_LIMIT:
            raise ValueError("object must be bounded bytes")
        sha = STORAGE.digest(data)
        if not (self.objects / sha).exists():
            try:
                STORAGE.store_blob(self.objects, data)
            except FileExistsError:
                # Another writer published this digest between the lookup and link.
                pass
        if self.get(sha) != data:
            raise ValueError("existing object differs from supplied bytes")
        return sha

    def get(self, sha):
        if not isinstance(sha, str) or not SHA256.fullmatch(sha):
            raise ValueError("invalid object digest")
        data = file_bytes(self.objects / sha)
        if STORAGE.digest(data) != sha:
            raise ValueError(f"object digest mismatch: {sha}")
        return data

    @contextmanager
    def _reducer(self):
        if STORAGE.digest(file_bytes(self.binary, 256 * 1024 * 1024)) != self.binary_sha256:
            raise ValueError("reducer binary changed after admission")
        with subprocess.Popen([self.binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as process:
            def call(command):
                process.stdin.write(STORAGE.encode(command) + b"\n")
                process.stdin.flush()
                raw = process.stdout.readline(MAX_RESPONSE_BYTES + 1)
                if not raw.endswith(b"\n") or len(raw) > MAX_RESPONSE_BYTES:
                    raise ValueError("reducer response missing or oversized")
                reply = STORAGE.strict_json(raw)
                if "error" in reply:
                    raise ValueError(reply["error"])
                return reply
            try:
                yield call
            finally:
                process.stdin.close()
                process.stdout.close()
                if process.wait() != 0:
                    raise ValueError("lifecycle reducer exited unsuccessfully")

    def _replay(self, database, core, at=None):
        expected_seq, head = database.execute("SELECT seq,chain FROM journal_head WHERE singleton=1").fetchone()
        if at is not None and (type(at) is not int or not 0 <= at <= expected_seq):
            raise ValueError("requested position is outside the committed journal")
        seq, chain, view_head, checked_objects = 0, STORAGE.ZERO, STORAGE.ZERO, set()
        for index, key, encoded, row_chain in database.execute(
            "SELECT seq,id,payload,chain FROM events ORDER BY seq"
        ):
            event = STORAGE.strict_json(encoded)
            if (index != seq + 1 or key != event.get("id") or STORAGE.encode(event) != encoded
                    or STORAGE.digest(bytes.fromhex(chain) + encoded) != row_chain):
                raise ValueError(f"event chain mismatch at sequence {index}")
            if at is None or index <= at:
                self._validate_references(event, checked_objects)
                if core({"command": "apply", "event": event}) != {"admission": "appended"}:
                    raise ValueError(f"persisted event was duplicated at sequence {index}")
                view_head = row_chain
            seq, chain = index, row_chain
        if (seq, chain) != (expected_seq, head):
            raise ValueError("journal head does not match committed history")
        return seq, view_head

    def _validate_references(self, event, checked):
        payload = event["data"]
        for sha in resource_ids(event):
            if sha not in checked:
                self.get(sha)
                checked.add(sha)
        if payload["kind"] == "completed":
            receipt = STORAGE.strict_json(self.get(payload["receipt_sha256"]))
            if (set(receipt) != {"effect", "completion", "elapsed_ns"}
                    or receipt["effect"] != payload["effect"]
                    or receipt["completion"] != payload["completion"]
                    or type(receipt["elapsed_ns"]) is not int or receipt["elapsed_ns"] < 0):
                raise ValueError("terminal receipt differs from committed completion")

    def _validate(self, core, event):
        if len(STORAGE.encode(event)) > STORAGE.MAX_ROW_BYTES:
            raise ValueError("event exceeds journal byte limit")
        applied = core({"command": "apply", "event": event})["admission"]
        if applied == "appended":
            self._validate_references(event, set())
        elif applied != "duplicate":
            raise ValueError("unknown reducer admission result")
        return applied

    def _record(self, database, seq, head, event):
        encoded = STORAGE.encode(event)
        chain = STORAGE.digest(bytes.fromhex(head) + encoded)
        database.execute("INSERT INTO events VALUES (?,?,?,?)", (seq+1, event["id"], encoded, chain))
        database.execute("UPDATE journal_head SET seq=?, chain=? WHERE singleton=1", (seq+1, chain))

    def append(self, event):
        # Validate and record the event before publishing any reducer output.
        with self._connect(write=True) as database, self._reducer() as core:
            seq, head = self._replay(database, core)
            applied = self._validate(core, event)
            if applied == "appended":
                self._record(database, seq, head, event)
        return applied

    def admit(self, case_id, workflow, input_sha256, proposers, verifier, *, dependencies=(), supersedes=None):
        return self.append(unique_event("admit", case_id, case_id=case_id, workflow=workflow,
                                        input_sha256=input_sha256, proposers=list(proposers), verifier=verifier,
                                        dependencies=list(dependencies), supersedes=supersedes))

    def snapshot(self, at=None):
        with self._connect(write=False) as database, self._reducer() as core:
            _, head = self._replay(database, core, at)
            return {**core({"command": "snapshot"})["snapshot"], "journal_sha256": head}

    def pending(self):
        return self.snapshot()["pending"]

    def invalidate(self, object_sha256, reason):
        self.get(object_sha256)
        return self.append(unique_event("invalidate", object_sha256, object_sha256=object_sha256, reason=reason))

    @contextmanager
    def _effect_lock(self, effect_id):
        path = self.locks / STORAGE.digest(effect_id.encode())
        fd = os.open(path, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
        with os.fdopen(fd, "rb") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            yield

    def _receipt(self, effect):
        path = self.receipts / f"{STORAGE.digest(effect['id'].encode())}.json"
        if not path.exists():
            return None
        marker = file_bytes(path, 64).decode("ascii")
        receipt = STORAGE.strict_json(self.get(marker))
        if receipt.get("effect") != effect:
            raise ValueError("terminal receipt does not bind the selected effect")
        return marker, receipt

    def _finish(self, receipt_sha256, receipt):
        effect = receipt["effect"]
        return self.append(unique_event("completed", effect["id"], effect=effect,
                                        completion=receipt["completion"], receipt_sha256=receipt_sha256))

    def _reserve(self, effect_id):
        with self._connect(write=True) as database, self._reducer() as core:
            seq, head = self._replay(database, core)
            ready = core({"command": "snapshot"})["snapshot"]["pending"]
            effect = next((item for item in ready if item["id"] == effect_id), None)
            if effect is None or self._receipt(effect) is not None:
                raise ValueError("effect is not available for dispatch")
            event = unique_event("started", effect_id, effect=effect)
            if self._validate(core, event) != "appended":
                raise ValueError("ready effect already has a durable start")
            self._record(database, seq, head, event)
        return effect

    def _seal(self, effect_id, digest):
        key = STORAGE.digest(effect_id.encode())
        stored_marker = STORAGE.store_blob(self.receipts, digest.encode("ascii"))
        try:
            os.link(self.receipts / stored_marker, self.receipts / f"{key}.json")
            STORAGE.sync_dir(self.receipts)
        finally:
            (self.receipts / stored_marker).unlink()

    def run(self, effect_id, callback):
        """Durably start an effect, invoke its trusted adapter, and seal its receipt."""
        with self._effect_lock(effect_id):
            effect = self._reserve(effect_id)
            start = monotonic_ns()
            completion = callback(dict(effect))
            receipt = {"effect": effect, "completion": completion, "elapsed_ns": monotonic_ns() - start}
            digest = self.put(STORAGE.encode(receipt))
            event = unique_event("completed", effect_id, effect=effect, completion=completion, receipt_sha256=digest)
            with self._connect(write=True) as database, self._reducer() as core:
                seq, head = self._replay(database, core)
                if self._validate(core, event) != "appended":
                    raise ValueError("running effect already has a durable completion")
                # Recovery attaches a sealed receipt even if this transaction rolls back.
                self._seal(effect_id, digest)
                self._record(database, seq, head, event)
            return completion

    def recover(self, *, confirmed_stopped=False):
        """Attach sealed terminals. The host certifies that orphaned workers have stopped."""
        for effect in self.snapshot()["running"]:
            try:
                with self._effect_lock(effect["id"]):
                    if effect not in self.snapshot()["running"]:
                        continue
                    receipt = self._receipt(effect)
                    if receipt is not None:
                        self._finish(*receipt)
                    elif confirmed_stopped:
                        self.append(unique_event("interrupted", effect["id"], effect=effect,
                                                 reason="No sealed result and the prior worker has stopped"))
            except BlockingIOError:
                continue
        return self.snapshot()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("reducer", type=Path)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("snapshot").add_argument("--at", type=int)
    commands.add_parser("recover").add_argument("--confirmed-stopped", action="store_true")
    withdraw = commands.add_parser("withdraw")
    withdraw.add_argument("object_sha256")
    withdraw.add_argument("reason")
    args = parser.parse_args()
    if not (args.archive / "lifecycle.sqlite").is_file():
        parser.error("archive must already contain a lifecycle journal")
    store = Store(args.archive, args.reducer)
    if args.command == "snapshot":
        result = store.snapshot(args.at)
    elif args.command == "recover":
        result = store.recover(confirmed_stopped=args.confirmed_stopped)
    else:
        result = {"admission": store.invalidate(args.object_sha256, args.reason)}
    print(STORAGE.encode(result).decode("utf-8"))


if __name__ == "__main__":
    main()
