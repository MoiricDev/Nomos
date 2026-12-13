"""Durably enroll the twelve independent frozen CoGenT raw-image blocks."""

from argparse import ArgumentParser
from collections import Counter
from contextlib import contextmanager
from datetime import datetime, timezone
import fcntl
from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import re
import signal
import subprocess
from tempfile import NamedTemporaryFile
from time import monotonic, sleep


CANDIDATE_SOURCE = "1533062d3839de3c41c559da487dcdb75ca532e7"
CANDIDATE_SHA256 = "b6e3c70340a473145e5a973fb4726ce64a78e4515f035905f7215c8b2bf00e36"
MODEL_SHA256 = "74dea5904032e5ae99a2e0eef5179e6ac0f1dedc3ab0c7c2a5d4d387c843203e"
BLOCK_IDS = [f"block-{index:02}" for index in range(12)]
CASES_PER_BLOCK = 8
LEASE_SECONDS = 1200
HANDOFF_SECONDS = 2
INPUT_LIMIT = 512 * 1024
HEX = re.compile(r"[0-9a-f]{64}\Z")


class QueueWaitExpired(TimeoutError):
    """A reservation expired before candidate enrollment."""


def utc_now():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def load_json(path, byte_limit):
    with path.open("rb") as stream:
        raw = stream.read(byte_limit + 1)
    if len(raw) > byte_limit:
        raise ValueError(f"JSON exceeds the limit: {path.name}")
    return json.loads(raw), sha256(raw).hexdigest()


def frozen_json(path, value):
    with NamedTemporaryFile(mode="w", dir=path.parent) as stream:
        json.dump(value, stream, sort_keys=True, indent=2)
        stream.write("\n")
        stream.flush()
        os.fsync(stream.fileno())
        os.link(stream.name, path)
        directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(directory)
        finally:
            os.close(directory)


def queue_event(path, event):
    with path.open("a", encoding="utf-8") as stream:
        stream.write(json.dumps({"created_at": utc_now(), **event}, sort_keys=True) + "\n")
        stream.flush()
        os.fsync(stream.fileno())


def queue_expired(_signum, _frame):
    raise QueueWaitExpired("non-compute reservation expired before enrollment")


@contextmanager
def worker_lease(path):
    with path.open("a+b") as stream:
        previous = signal.signal(signal.SIGALRM, queue_expired)
        try:
            signal.alarm(LEASE_SECONDS)
            fcntl.flock(stream, fcntl.LOCK_EX)
        finally:
            signal.alarm(0)
            signal.signal(signal.SIGALRM, previous)
        yield stream


def released_blocks(path, expected_hash):
    release, actual_hash = load_json(path, 32 * 1024)
    if actual_hash != expected_hash or type(release) is not dict or release.keys() != {"blocks"}:
        raise ValueError("custody transport manifest differs from the approved release")
    blocks = release["blocks"]
    if type(blocks) is not list or len(blocks) != len(BLOCK_IDS):
        raise ValueError("custody release must contain twelve ordered blocks")
    for block_id, block in zip(BLOCK_IDS, blocks, strict=True):
        if (type(block) is not dict or block.keys() != {"id", "cases_sha256"}
                or block["id"] != block_id or type(block["cases_sha256"]) is not str
                or not HEX.fullmatch(block["cases_sha256"])):
            raise ValueError("invalid or misordered custody block")
    return blocks


def require_frozen_candidate(workspace):
    source = workspace / "experiments/X-29/visual-control"
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True, cwd=workspace).strip()
    if head != CANDIDATE_SOURCE or digest(source / "predict.py") != CANDIDATE_SHA256:
        raise ValueError("candidate source, visual prompt or parser implementation changed")
    subprocess.run(["git", "diff", "--exit-code", head, "--", str(source)], cwd=workspace, check=True)
    return source


def block_receipt(archive, block, launch_status):
    block_id = block["id"]
    receipt = archive / f"{block_id}.worker.json"
    folder = archive / "blocks" / block_id
    evidence = {"block": block_id, "assigned_decisions": CASES_PER_BLOCK,
                "launch_status": launch_status, "status": "attempted_unresolved",
                "returned_decisions": 0}
    try:
        worker, receipt_hash = load_json(receipt, 128 * 1024)
    except FileNotFoundError:
        return evidence
    evidence.update(worker_receipt_sha256=receipt_hash, worker_outcome=worker["status"],
                    worker_exit=worker.get("worker_exit"), service_exit=worker.get("service_exit"),
                    elapsed_seconds=worker.get("elapsed_seconds"),
                    memory_peak_bytes=worker.get("memory_peak_bytes"))
    partial = folder / "candidate.stdout"
    if partial.exists():
        evidence["raw_candidate_output_sha256"] = digest(partial)
    predictions = folder / "predictions.jsonl"
    info = folder / "inference.json"
    if predictions.is_file() and info.is_file():
        inference, info_hash = load_json(info, 128 * 1024)
        expected = inference.get("candidate_stdout_sha256")
        if (worker.get("worker_exit") == 0 and worker.get("source_revision") == CANDIDATE_SOURCE
                and inference.get("candidate_exit") == 0 and inference.get("git_commit") == CANDIDATE_SOURCE
                and inference.get("dataset_sha256") == block["cases_sha256"]
                and inference.get("case_count") == CASES_PER_BLOCK
                and inference.get("candidate_sha256") == CANDIDATE_SHA256
                and inference.get("weights_sha256") == MODEL_SHA256 and digest(predictions) == expected):
            evidence.update(status="completed", returned_decisions=CASES_PER_BLOCK,
                            predictions_sha256=expected, inference_sha256=info_hash)
            return evidence
    evidence["status"] = "attempted_incomplete"
    return evidence


def run_block(args, block, source, lease):
    name = block["id"]
    stage = args.manifest.parent / name
    visible = stage / "cases.jsonl"
    if visible.stat().st_size > INPUT_LIMIT or digest(visible) != block["cases_sha256"]:
        raise ValueError(f"{name}: custody cases differ from the frozen manifest")
    state = args.archive / f"{name}.enrolled.json"
    result = args.archive / f"{name}.result.json"
    status = None
    if not state.exists():
        frozen_json(state, {"block": name, "cases_sha256": block["cases_sha256"],
                            "manifest_sha256": args.release_sha256, "source_commit": CANDIDATE_SOURCE,
                            "model_weights_sha256": MODEL_SHA256, "enrolled_at": utc_now()})
        run = [str(args.workspace / "workflow/run-cpu"), "--physical-cores", "4", "--receipt",
               str(args.archive / f"{name}.worker.json"), "--", "/usr/bin/python3", "-B",
               str(source / "launch.py"), "--case-count", str(CASES_PER_BLOCK), str(stage),
               str(args.bundle), str(args.archive / "blocks" / name), CANDIDATE_SOURCE]
        with (args.archive / f"{name}.log").open("xb") as log:
            try:
                status = subprocess.run(run, cwd=args.workspace, stdout=log, stderr=subprocess.STDOUT,
                                        pass_fds=(lease.fileno(),)).returncode
            except OSError as error:
                log.write(f"worker launch failed: {type(error).__name__}\n".encode())
                status = "launch_error"
    observed = block_receipt(args.archive, block, status)
    frozen_json(result, observed)
    print(f"{name} {observed['status']} {observed['returned_decisions']}/{CASES_PER_BLOCK}", flush=True)


def watch(args, blocks, source):
    binding = {"custody_manifest_sha256": args.release_sha256, "candidate_source": CANDIDATE_SOURCE,
               "candidate_sha256": CANDIDATE_SHA256, "model_weights_sha256": MODEL_SHA256,
               "model_scope": "unqualified descriptive original CoGenT RGB comparison",
               "assigned_decisions": CASES_PER_BLOCK * len(blocks), "model_retries": 0,
               "physical_cores_per_block": 4, "native_command_wall_limit_seconds": 240,
               "utf8_question_request_limit_bytes": 32 * 1024, "candidate_stdout_acceptance_bytes": 128 * 1024,
               "maximum_new_tokens_per_decision": 12}
    run = args.archive / "run.json"
    if run.exists():
        if load_json(run, 32 * 1024)[0] != binding:
            raise ValueError("archive is already bound to different model or release inputs")
    else:
        frozen_json(run, binding)
    queue = args.archive / "queue.jsonl"
    for block in blocks:
        name = block["id"]
        if (args.archive / f"{name}.result.json").exists():
            continue
        while True:
            start = monotonic()
            try:
                with worker_lease(args.queue) as lease:
                    queue_event(queue, {"block": name, "status": "lease_acquired", "wait_s": monotonic() - start})
                    run_block(args, block, source, lease)
                break
            except QueueWaitExpired:
                queue_event(queue, {"block": name, "status": "pre_enrollment_wait_expired",
                                    "wait_s": monotonic() - start})
        sleep(HANDOFF_SECONDS)
    results = []
    for block in BLOCK_IDS:
        result, result_hash = load_json(args.archive / f"{block}.result.json", 32 * 1024)
        results.append({**result, "result_sha256": result_hash})
    returned = sum(row["returned_decisions"] for row in results)
    summary = {**binding, "returned_decisions": returned, "block_statuses": dict(Counter(row["status"] for row in results)),
               "missing_decisions": binding["assigned_decisions"] - returned, "blocks": results}
    output = args.archive / "outputs.json"
    if not output.exists():
        frozen_json(output, summary)
    elif load_json(output, 128 * 1024)[0] != summary:
        raise ValueError("final output manifest differs from frozen block evidence")
    print(f"all twelve blocks accounted for with {returned}/96 complete decisions", flush=True)
    return 0 if returned == 96 else 1


def main():
    parser = ArgumentParser(description=__doc__)
    for field in ("manifest", "bundle", "workspace", "archive", "queue"):
        parser.add_argument(field, type=lambda value: Path(value).resolve())
    parser.add_argument("release_sha256")
    args = parser.parse_args()
    blocks = released_blocks(args.manifest, args.release_sha256)
    source = require_frozen_candidate(args.workspace)
    args.archive.mkdir(mode=0o700, parents=True, exist_ok=True)
    (args.archive / "blocks").mkdir(mode=0o700, exist_ok=True)
    with (args.archive / "watcher.lock").open("a+b") as own:
        fcntl.flock(own, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return watch(args, blocks, source)


if __name__ == "__main__":
    os.umask(0o077)
    raise SystemExit(main())
