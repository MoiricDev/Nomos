"""Present one opaque-indexed challenge at a time to a pinned offline program."""

import argparse
from dataclasses import dataclass
from hashlib import sha256
from itertools import product
import json
import os
from pathlib import Path
import select
import stat
import subprocess
import tempfile
from time import monotonic_ns

from run import PREDICTION_LIMIT, PROGRAM_LIMIT, limits, safe_read, sandbox_argv, write_new

DECISION_NS = 100_000_000
STARTUP_NS = 30_000_000_000
INPUT_LIMIT = 32 * 1024 * 1024


def object_from_pairs(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("JSON object contains duplicate keys")
    return result


def reject_constant(value):
    raise ValueError(f"non-finite JSON number: {value}")


def decode(line):
    return json.loads(line.decode("utf-8"), object_pairs_hook=object_from_pairs,
                      parse_constant=reject_constant)


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False,
                       ensure_ascii=False) + "\n").encode("utf-8")


def request_id(request):
    if (type(request) is not dict or set(request) != {"id", "case"}
            or type(request["id"]) is not str or not 1 <= len(request["id"]) <= 128
            or type(request["case"]) is not dict):
        raise ValueError("invalid public request envelope")
    return request["id"]


def expected_predictions(kind, case):
    if kind == "graph":
        return None
    if kind != "repair":
        raise ValueError("unknown campaign kind")
    choices = case.get("choices")
    if type(choices) is not list or not 3 <= len(choices) <= 6:
        raise ValueError("invalid public repair slot count")
    if not all(type(pair) is list and len(pair) == 2 for pair in choices):
        raise ValueError("invalid public repair choices")
    return {"".join(bits) for bits in product("01", repeat=len(choices))}


def prediction_of(line, ident, expected):
    response = decode(line)
    if (type(response) is not dict or set(response) != {"id", "prediction"}
            or response["id"] != ident):
        raise ValueError("prediction has an invalid envelope or request ID")
    prediction = response["prediction"]
    if expected is None:
        if type(prediction) is not bool:
            raise ValueError("graph prediction must be one Boolean")
    elif (type(prediction) is not list or len(prediction) != len(expected)
          or not all(type(bits) is str for bits in prediction) or set(prediction) != expected):
        raise ValueError("repair prediction must rank the complete public pool exactly once")
    return prediction


@dataclass(frozen=True)
class Response:
    id: str
    status: str
    prediction: object
    sent_ns: int
    elapsed_ns: int

    def frozen(self):
        return {"id": self.id, "status": self.status, "prediction": self.prediction}


def seconds_remaining(deadline):
    remaining = deadline - monotonic_ns()
    if remaining <= 0:
        raise TimeoutError("candidate deadline elapsed")
    return remaining / 1_000_000_000


def regular_file(path):
    path = Path(path).absolute()
    if not stat.S_ISREG(path.lstat().st_mode):
        raise ValueError(f"invalid mount source: {path.name}")
    return path


class Ranker:
    """Run predict once, admit warm requests, and restore isolation on transport failures."""

    def __init__(self, kind, binary, model, *, decision_ns=DECISION_NS):
        if kind not in ("graph", "repair") or not 0 < decision_ns <= DECISION_NS:
            raise ValueError("invalid candidate protocol or deadline")
        self.kind = kind
        self.decision_ns = decision_ns
        mount_paths = [(regular_file(binary), "/candidate/program"),
                       (regular_file(model), "/candidate/model.json")]
        argv = sandbox_argv(["/candidate/program", "predict", "/candidate/model.json"], mount_paths)
        self.buffer = bytearray()
        self.diagnostics = tempfile.TemporaryFile()
        self.process = None
        cold_start = monotonic_ns()
        try:
            self.process = subprocess.Popen(
                argv, bufsize=0, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=self.diagnostics, env={}, preexec_fn=self._limits,
            )
            os.set_blocking(self.process.stdin.fileno(), False)
            os.set_blocking(self.process.stdout.fileno(), False)
            ready = decode(self._read_line(cold_start + STARTUP_NS))
            if type(ready) is not dict or set(ready) != {"ready"} or ready["ready"] is not True:
                raise ValueError("candidate did not acknowledge readiness")
            if self.buffer:
                raise ValueError("candidate sent unsolicited bytes before its first request")
            seconds_remaining(cold_start + STARTUP_NS)
            self.cold_ns = monotonic_ns() - cold_start
        except BaseException:
            self.close()
            raise

    @staticmethod
    def _limits():
        # This bound applies candidate file sizes throughout a warm session. Each request
        # has its own wall clock, and the worker bounds aggregate campaign consumption.
        limits(False, limit_cpu=False)

    def _read_line(self, deadline):
        while True:
            end = self.buffer.find(b"\n")
            if end >= 0:
                if end > PREDICTION_LIMIT:
                    raise ValueError("candidate response exceeds byte bound")
                line = bytes(self.buffer[:end])
                del self.buffer[:end + 1]
                return line
            if len(self.buffer) > PREDICTION_LIMIT:
                raise ValueError("candidate response exceeds byte bound")
            fd = self.process.stdout.fileno()
            readable, _, _ = select.select([fd], [], [], seconds_remaining(deadline))
            if not readable:
                raise TimeoutError("candidate read timed out")
            chunk = os.read(fd, 4096)
            if not chunk:
                if self.buffer:
                    raise ValueError("candidate output ended mid-response")
                raise BrokenPipeError("candidate closed its output")
            self.buffer.extend(chunk)

    def _write_line(self, line, deadline):
        fd = self.process.stdin.fileno()
        while line:
            _, writable, _ = select.select([], [fd], [], seconds_remaining(deadline))
            if not writable:
                raise TimeoutError("candidate input timed out")
            line = line[os.write(fd, line):]

    def request(self, payload):
        ident = request_id(payload)
        expected = expected_predictions(self.kind, payload["case"])
        line = encode(payload)
        if len(line) > PREDICTION_LIMIT:
            raise ValueError("public request exceeds byte bound")
        sent = monotonic_ns()
        deadline = sent + self.decision_ns
        prediction = None
        try:
            if self.closed:
                raise BrokenPipeError("candidate is closed")
            if self.buffer:
                raise ValueError("candidate sent unsolicited bytes")
            self._write_line(memoryview(line), deadline)
            prediction = prediction_of(self._read_line(deadline), ident, expected)
            if self.buffer:
                raise ValueError("candidate sent multiple responses to one request")
            status = "accepted" if monotonic_ns() < deadline else "timeout"
        except TimeoutError:
            status = "timeout"
        except (ValueError, RecursionError):
            status = "invalid_output"
        except OSError:
            status = "candidate_error"
        elapsed = monotonic_ns() - sent
        if status != "accepted":
            prediction = None
            self.close()
        return Response(ident, status, prediction, sent, elapsed)

    @property
    def closed(self):
        return self.process is None

    def close(self):
        if self.process is not None:
            try:
                self.process.kill()
                self.process.wait(timeout=5)
            finally:
                self.process.stdin.close()
                self.process.stdout.close()
                self.process = None
        self.diagnostics.close()

    def __enter__(self):
        return self

    def __exit__(self, *_error):
        self.close()


def input_identity(binary, model, cases_path):
    return {
        "cases_sha256": sha256(safe_read(cases_path, INPUT_LIMIT)).hexdigest(),
        "model_sha256": sha256(safe_read(model, INPUT_LIMIT)).hexdigest(),
        "binary_sha256": sha256(safe_read(binary, PROGRAM_LIMIT)).hexdigest(),
    }


def evaluate(kind, binary, model, cases_path, out):
    contents = safe_read(cases_path, INPUT_LIMIT)
    identity = input_identity(binary, model, cases_path)
    if sha256(contents).hexdigest() != identity["cases_sha256"]:
        raise ValueError("public query manifest changed during staging")
    requests = [decode(line) for line in contents.splitlines()]
    ids = [request_id(request) for request in requests]
    if not ids or len(set(ids)) != len(ids):
        raise ValueError("public query manifest is empty or contains duplicate IDs")
    for request in requests:
        expected_predictions(kind, request["case"])
    out.mkdir(mode=0o700)
    predictions = []
    timing = []
    ranker = None
    startup_failure = None
    try:
        for request in requests:
            cold_ns = None
            started = monotonic_ns()
            if startup_failure is None and (ranker is None or ranker.closed):
                try:
                    ranker = Ranker(kind, binary, model)
                    cold_ns = ranker.cold_ns
                except TimeoutError:
                    startup_failure = "timeout"
                except BrokenPipeError:
                    startup_failure = "candidate_error"
                except (ValueError, RecursionError):
                    startup_failure = "invalid_output"
                if startup_failure:
                    cold_ns = monotonic_ns() - started
                    ranker = None
            if startup_failure:
                # Initialisation sees the model only, independently of the assigned
                # case. Preserve every unserved case without retrying a broken load.
                response = Response(request["id"], startup_failure, None, started, 0)
            else:
                response = ranker.request(request)
            predictions.append(response.frozen())
            timing.append({"id": response.id, "elapsed_ns": response.elapsed_ns, "cold_ns": cold_ns})
    finally:
        if ranker is not None:
            ranker.close()
    if input_identity(binary, model, cases_path) != identity:
        raise ValueError("candidate or public input changed during inference")
    for name, rows in [("predictions", predictions), ("timing", timing)]:
        data = b"".join(map(encode, rows))
        write_new(out / f"{name}.jsonl", data)
        identity[f"{name}_sha256"] = sha256(data).hexdigest()
    write_new(out / "identity.json", encode(identity))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("graph", "repair"))
    parser.add_argument("candidate", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument("cases", type=Path)
    parser.add_argument("output_dir", type=Path)
    args = parser.parse_args()
    evaluate(args.kind, args.candidate, args.model, args.cases, args.output_dir)


if __name__ == "__main__":
    main()
