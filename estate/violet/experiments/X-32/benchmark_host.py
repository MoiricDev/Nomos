"""Measure replay overhead on a fixed paired 108-event lifecycle trace."""

import argparse
from contextlib import contextmanager
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
import itertools
import json
from pathlib import Path
import sqlite3
import subprocess
from time import perf_counter_ns


def load(path, name):
    spec = spec_from_file_location(name, path)
    module = module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def run(module, archive, binary):
    clock = itertools.count(0, 1_000)
    module.monotonic_ns = lambda: next(clock)
    counts = {"reducer_processes": 0, "replay_calls": 0, "replayed_events": 0}
    callback_count = 0
    callback_ns = 0

    class MeteredStore(module.Store):
        @contextmanager
        def _reducer(self):
            counts["reducer_processes"] += 1
            with super()._reducer() as command:
                yield command

        def _replay(self, database, core, at=None):
            seq, head = super()._replay(database, core, at)
            counts["replay_calls"] += 1
            counts["replayed_events"] += seq if at is None else at
            return seq, head

    def callback(effect):
        nonlocal callback_ns, callback_count
        start = perf_counter_ns()
        callback_count += 1
        if effect["role"] == "propose":
            out = store.put(f"synthetic Rust proposal {effect['id']}".encode())
            result = {"status": "delivered", "output_sha256": out}
        else:
            out = store.put(f"synthetic independent verification {effect['id']}".encode())
            passes = effect["case_id"] in {"case-00", "case-01", "case-08"} and ":0:" in effect["id"]
            result = {"status": "delivered", "output_sha256": out, "verdict": "pass" if passes else "fail"}
        callback_ns += perf_counter_ns() - start
        return result

    start = perf_counter_ns()
    store = MeteredStore(archive, binary)
    for n in range(12):
        objective = store.put(f"synthetic Rust case {n}".encode())
        store.admit(f"case-{n:02d}", "rust", objective, ["primary", "secondary"], "native-verifier")
    while pending := store.pending():
        store.run(pending[0]["id"], callback)
    snapshot = store.snapshot()
    elapsed_ns = perf_counter_ns() - start
    if snapshot["seq"] != 108 or snapshot["pending"] or snapshot["running"] or callback_count != 48:
        raise ValueError("fixed trace did not settle in exactly 108 events and 48 effects")
    with sqlite3.connect(store.database) as database:
        events = database.execute("SELECT seq,id,payload,chain FROM events ORDER BY seq").fetchall()
    result = {**counts, "callbacks": callback_count, "callback_seconds": callback_ns / 1e9,
              "whole_seconds": elapsed_ns / 1e9, "host_seconds": (elapsed_ns-callback_ns) / 1e9,
              "journal_sha256": snapshot["journal_sha256"]}
    return result, events, snapshot


def historical(binary, events):
    requests = [{"command": "snapshot"}]
    for _, _, payload, _ in events:
        requests.extend(({"command": "apply", "event": json.loads(payload)}, {"command": "snapshot"}))
    raw = b"".join(json.dumps(request).encode() + b"\n" for request in requests)
    result = subprocess.run([binary], input=raw, capture_output=True, check=True)
    responses = [json.loads(line) for line in result.stdout.splitlines()]
    if len(responses) != 217 or any(r != {"admission": "appended"} for r in responses[1::2]):
        raise ValueError("historical replay did not apply all events")
    return responses[::2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("baseline", "candidate", "binary", "scratch", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    paths = {"baseline": args.baseline, "candidate": args.candidate}
    versions = {name: load(path, f"host_{name}") for name, path in paths.items()}
    samples = []
    for n, order in enumerate((("baseline", "candidate"), ("candidate", "baseline"), ("baseline", "candidate")), 1):
        traces = {name: run(versions[name], args.scratch / f"sample-{n}-{name}", args.binary) for name in order}
        baseline, candidate = traces["baseline"], traces["candidate"]
        if baseline[1:] != candidate[1:]:
            raise ValueError("candidate changed event bytes or final state")
        if historical(args.binary, baseline[1]) != historical(args.binary, candidate[1]):
            raise ValueError("candidate changed a historical state")
        if baseline[0]["reducer_processes"] - candidate[0]["reducer_processes"] != 96:
            raise ValueError("unexpected change in the number of reducer invocations")
        samples.append({"order": order, "baseline": baseline[0], "candidate": candidate[0]})
    record = {"scope": "synthetic matched lifecycle trace with no model or verifier execution",
              "historical_positions_checked_per_pair": 109,
              "host_sha256": {name: sha256(path.read_bytes()).hexdigest() for name, path in paths.items()},
              "reducer_sha256": sha256(args.binary.read_bytes()).hexdigest(), "samples": samples}
    with args.output.open("x") as out:
        json.dump(record, out, indent=2)
        out.write("\n")


if __name__ == "__main__":
    main()
