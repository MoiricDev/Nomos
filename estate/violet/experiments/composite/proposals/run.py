"""Run source-blind typed proposal arms under the offline candidate runner."""

import argparse
from collections import Counter
from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
from time import monotonic_ns

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent.parent / "local-benchmarks"))
from campaign_runner import (  # noqa: E402
    INPUT_LIMIT, STARTUP_NS, Ranker, Response, decode, encode, expected_predictions,
    regular_file, request_id, seconds_remaining,
)
from run import PREDICTION_LIMIT, safe_read, sandbox_argv, write_new  # noqa: E402

DEADLINE_NS = 5_000_000_000
SYSTEM_LIBS = (
    "libstdc++.so.6", "libpthread.so.0", "libdl.so.2", "librt.so.1", "libz.so.1",
    "libbz2.so.1", "liblzma.so.5", "libcrypt.so.2", "libutil.so.1", "libgomp.so.1",
    "libexpat.so.1",
)


def file_hash(path):
    if path is None:
        return None
    with regular_file(path).open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def tree_files(root, files=None):
    root = root.absolute()
    if not root.is_dir():
        raise ValueError(f"missing staged directory {root}")
    selected = root.rglob("*") if files is None else (root / name for name in files)
    return {
        path.relative_to(root).as_posix(): file_hash(path.resolve(strict=True))
        for path in sorted(selected) if path.is_file()
    }


def model_mounts(venv, checkpoint):
    python = (venv / "bin/python").resolve(strict=True)
    python_home = python.parent.parent
    version = "3.12"
    packages = venv / f"lib/python{version}/site-packages"
    if not packages.is_dir():
        raise ValueError("Open-dCoder requires staged CPython 3.12 packages")
    pinned = json.loads((HERE / "checkpoint.json").read_bytes())
    model_names = pinned["files"]
    bindings = [
        (python, "/runtime/python/bin/python3.12"),
        (python_home / "lib", "/runtime/python/lib"),
        (packages, "/runtime/packages"),
        (regular_file(HERE / "dcoder.py"), "/candidate/dcoder.py"),
    ]
    bindings.extend((regular_file(checkpoint / name), f"/checkpoint/{name}") for name in model_names)
    for name in SYSTEM_LIBS:
        library = Path("/usr/lib64") / name
        if library.is_file():
            bindings.append((library.resolve(strict=True), f"/lib64/{name}"))
    identity = {
        "upstream_repository": pinned["repository"],
        "upstream_revision": pinned["revision"],
        "license": pinned["license"],
        "checkpoint": tree_files(checkpoint, model_names),
        "python_sha256": file_hash(python),
        "python_libraries_sha256": sha256(encode(tree_files(python_home / "lib"))).hexdigest(),
        "packages_sha256": sha256(encode(tree_files(packages))).hexdigest(),
        "system_libraries": {target: file_hash(path) for path, target in bindings if target.startswith("/lib64/")},
        "adapter_sha256": file_hash(HERE / "dcoder.py"),
    }
    if identity["checkpoint"] != pinned["files"]:
        raise ValueError("Open-dCoder checkpoint differs from the pinned release")
    environment = {
        "PYTHONHOME": "/runtime/python", "PYTHONPATH": "/runtime/packages",
        "PYTHONDONTWRITEBYTECODE": "1", "PYTHONNOUSERSITE": "1",
        "HOME": "/out", "HF_HOME": "/out", "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1",
        "OMP_NUM_THREADS": "6", "MKL_NUM_THREADS": "6",
    }
    return bindings, identity, environment


class ProposalRanker(Ranker):
    """Apply the existing sandbox, transport and lifecycle to bounded subsets."""

    def __init__(self, binary, config, policy, retrieval, unary, model):
        self.decision_ns = DEADLINE_NS
        self.policy = policy
        mounts = [
            (regular_file(binary), "/candidate/program"),
            (regular_file(config), "/candidate/config.json"),
        ]
        sources = {quota["source"] for quota in policy["sources"]}
        if "retrieval" in sources:
            mounts.append((regular_file(retrieval), "/candidate/retrieval.json"))
        if policy["selector"] == "unary":
            mounts.append((regular_file(unary), "/candidate/unary.json"))
        if "dcoder" in sources:
            dependencies, _, environment = model
            mounts.extend(dependencies)
            command = ["/runtime/python/bin/python3.12", "-s", "/candidate/dcoder.py"]
        else:
            environment = None
            command = ["/candidate/program", "predict", "/candidate/config.json"]

        argv = sandbox_argv(command, mounts, environment=environment, dev_null=True)
        if "dcoder" in sources:
            # Torch opens the kernel entropy device on import, even for
            # deterministic inference with zero sampling.
            argv[1:1] = ["--dev-bind", "/dev/urandom", "/dev/urandom"]
        self.buffer = bytearray()
        self.diagnostics = tempfile.TemporaryFile()
        self.process = None
        start = monotonic_ns()
        try:
            self.process = subprocess.Popen(
                argv, bufsize=0, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=self.diagnostics, env={}, preexec_fn=self._limits,
            )
            os.set_blocking(self.process.stdin.fileno(), False)
            os.set_blocking(self.process.stdout.fileno(), False)
            ready = decode(self._read_line(start + STARTUP_NS))
            if ready != {"ready": True} or self.buffer:
                raise ValueError("invalid candidate readiness acknowledgement")
            seconds_remaining(start + STARTUP_NS)
            self.cold_ns = monotonic_ns() - start
        except (OSError, ValueError, TimeoutError) as error:
            if self.process is not None:
                self.process.kill()
                self.process.wait(timeout=5)
            diagnostic = self.stderr()
            self.close()
            raise StartupError(str(error), diagnostic, monotonic_ns() - start) from error

    def stderr(self):
        return os.pread(self.diagnostics.fileno(), 8_192, 0).decode("utf-8", errors="replace")

    def request(self, payload):
        ident = request_id(payload)
        expected = expected_predictions("repair", payload["case"])
        counts = [min(quota["count"], len(expected)) for quota in self.policy["sources"]]
        line = encode(payload)
        if len(line) > PREDICTION_LIMIT:
            raise ValueError("public request exceeds byte bound")
        start = monotonic_ns()
        deadline = start + self.decision_ns
        result = None
        detail = None
        try:
            self._write_line(memoryview(line), deadline)
            response = decode(self._read_line(deadline))
            if type(response) is not dict or set(response) != {"id", "prediction"} or response["id"] != ident:
                raise ValueError("proposal response has an invalid envelope or ID")
            pool = response["prediction"]
            if (type(pool) is not list or not max(counts) <= len(pool) <= sum(counts)
                    or any(type(bits) is not str or bits not in expected for bits in pool)
                    or len(set(pool)) != len(pool) or self.buffer):
                raise ValueError("proposal response violates mask, uniqueness or quota bounds")
            seconds_remaining(deadline)
            status = "accepted"
            result = pool
        except TimeoutError:
            status = "timeout"
        except (ValueError, RecursionError) as error:
            status, detail = "invalid_output", str(error)
        except OSError as error:
            status, detail = "candidate_error", str(error)
        elapsed = monotonic_ns() - start
        if status != "accepted":
            diagnostics = self.stderr()
            detail = (detail or "") + diagnostics
            self.close()
        return Response(ident, status, result, start, elapsed), detail


class StartupError(Exception):
    def __init__(self, reason, diagnostic, elapsed_ns):
        super().__init__(reason)
        self.diagnostic = diagnostic
        self.elapsed_ns = elapsed_ns


def evaluate(args):
    registered_path = HERE / ("quota-arms.json" if args.source_quota_replay else "arms.json")
    registered = json.loads(registered_path.read_bytes())
    names = args.arm or list(registered)
    if len(names) != len(set(names)) or not set(names) <= set(registered):
        raise ValueError("requested arms must be distinct registered names")
    contents = safe_read(args.public, INPUT_LIMIT)
    requests = [decode(line) for line in contents.splitlines()]
    ids = [request_id(request) for request in requests]
    if not ids or len(set(ids)) != len(ids):
        raise ValueError("candidate public inputs must have distinct opaque IDs")
    for request in requests:
        expected_predictions("repair", request["case"])
    need_model = any(any(q["source"] == "dcoder" for q in registered[name]["sources"]) for name in names)
    if (args.python_env is None) != (args.checkpoint is None):
        raise ValueError("provide both the staged Python and pinned checkpoint, or neither")
    model = model_mounts(args.python_env, args.checkpoint) if need_model and args.python_env else None
    identity = {
        "inputs": {
            "arms_sha256": file_hash(registered_path),
            "runner_sha256": file_hash(Path(__file__)),
            "model_manifest_sha256": file_hash(HERE / "checkpoint.json") if model else None,
            "transport_sha256": file_hash(HERE.parent.parent / "local-benchmarks/campaign_runner.py"),
            "sandbox_sha256": file_hash(HERE.parent.parent / "local-benchmarks/run.py"),
            "cases_sha256": sha256(contents).hexdigest(),
            "binary_sha256": file_hash(args.binary),
            "retrieval_sha256": file_hash(args.retrieval),
            "unary_sha256": file_hash(args.unary),
            "dcoder": model[1] if model else None,
        },
        "endpoint_ns": DEADLINE_NS,
        "startup_limit_ns": STARTUP_NS,
        "arms": {},
    }
    args.output.mkdir(mode=0o700)
    stream = []
    diagnostics = []
    for name in names:
        policy = registered[name]
        sources = {quota["source"] for quota in policy["sources"]}
        missing = []
        if "dcoder" in sources and not model:
            missing.append("qualified Open-dCoder environment")
        if "retrieval" in sources and not args.retrieval:
            missing.append("licensed retrieval index")
        if policy["selector"] == "unary" and not args.unary:
            missing.append("trained X-16 unary selector")
        if missing:
            identity["arms"][name] = {"status": "unavailable", "missing": missing, "assigned": len(ids)}
            continue

        config = args.output / f"{name}.json"
        write_new(config, encode(policy))
        ranker = None
        startup_failure = None
        timing = []
        try:
            for request in requests:
                cold_ns = None
                try:
                    if ranker is None or ranker.closed:
                        ranker = ProposalRanker(args.binary, config, policy, args.retrieval, args.unary, model)
                        cold_ns = ranker.cold_ns
                    response, detail = ranker.request(request)
                except StartupError as error:
                    startup_failure = {"status": "startup_error", "reason": str(error),
                                       "diagnostic": error.diagnostic, "cold_ns": error.elapsed_ns}
                    break
                timing.append({"id": response.id, "status": response.status, "cold_ns": cold_ns,
                               "elapsed_ns": response.elapsed_ns, "pool_size": len(response.prediction or [])})
                stream.append({"id": response.id, "arm": name, "pool": response.prediction or [],
                               "elapsed_ms": response.elapsed_ns / 1_000_000})
                if detail:
                    diagnostics.append({"id": response.id, "arm": name, "detail": detail})
        finally:
            if ranker is not None:
                ranker.close()
        durations = [row["elapsed_ns"] for row in timing if row["status"] == "accepted"]
        cold = [row["cold_ns"] for row in timing if row["cold_ns"] is not None]
        timing_bytes = b"".join(map(encode, timing))
        write_new(args.output / f"{name}.timing.jsonl", timing_bytes)
        identity["arms"][name] = {
            "status": startup_failure or "measured",
            "assigned": len(ids),
            "outcomes": Counter(row["status"] for row in timing),
            "config_sha256": file_hash(config),
            "timing_sha256": sha256(timing_bytes).hexdigest(),
            "cold_median_ms": statistics.median(cold) / 1_000_000 if cold else None,
            "accepted_median_ms": statistics.median(durations) / 1_000_000 if durations else None,
            "accepted_p95_ms": sorted(durations)[(95 * len(durations) + 99) // 100 - 1] / 1_000_000
            if durations else None,
        }

    if (safe_read(args.public, INPUT_LIMIT) != contents
            or file_hash(args.binary) != identity["inputs"]["binary_sha256"]
            or file_hash(args.retrieval) != identity["inputs"]["retrieval_sha256"]
            or file_hash(args.unary) != identity["inputs"]["unary_sha256"]
            or (model and model_mounts(args.python_env, args.checkpoint)[1] != model[1])):
        raise ValueError("candidate inputs changed during the offline run")
    candidate = b"".join(map(encode, stream))
    write_new(args.output / "candidate.jsonl", candidate)
    identity["candidate_sha256"] = sha256(candidate).hexdigest()
    if diagnostics:
        write_new(args.output / "diagnostics.jsonl", b"".join(map(encode, diagnostics)))
    write_new(args.output / "identity.json", encode(identity))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("public", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--retrieval", type=Path)
    parser.add_argument("--unary", type=Path)
    parser.add_argument("--python-env", type=Path)
    parser.add_argument("--checkpoint", type=Path)
    parser.add_argument("--arm", action="append")
    parser.add_argument("--source-quota-replay", action="store_true",
                        help="replay the source-only four-mask inputs to the frozen mixtures")
    evaluate(parser.parse_args())


if __name__ == "__main__":
    main()
