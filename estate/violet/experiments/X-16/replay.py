#!/usr/bin/env python3
"""Compile and verify immutable finite Rust repairs in the registered real checker."""

import argparse
from hashlib import sha256
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic_ns

from wire import assignment_ids, canonical_bytes, pool_manifest, read_rows, render, write_json

DEADLINE_NS = 5_000_000_000
CHECK_LIMIT = 8
SCORER_DIR = Path(__file__).resolve().parents[1] / "local-benchmarks"
HARNESS = Path(__file__).resolve().with_name("harness.rs")
ACCEPTED = "accepted"


def load_boundary(directory):
    sys.path.insert(0, str(directory.resolve(strict=True)))
    import campaign_runner
    import run
    return campaign_runner, run


def data_hash(path):
    return sha256(path.read_bytes()).hexdigest()


def ordered_rows(paths):
    rows = [read_rows(path) for path in paths]
    ids = [row["id"] for row in rows[0]]
    if not ids or len(ids) != len(set(ids)):
        raise ValueError("missing or duplicate case IDs")
    if any([row["id"] for row in run] != ids for run in rows[1:]):
        raise ValueError("release, frozen ranks and grading metadata must have identical case ID order")
    return zip(*rows, strict=True)


def expected_bytes(rows):
    if len(rows) != 81 or any(type(value) is not int or not -(2**31) <= value < 2**31 for value in rows):
        raise ValueError("expected outputs must be 81 ordered i32 values")
    return "".join(f"{value}\n" for value in rows).encode("ascii")


def validated(oracle, request, frozen=None):
    case = request["case"]
    if oracle["case"] != case:
        raise ValueError("public projection changed after release")
    table = expected_bytes(oracle["expected"])
    valid = set(oracle["valid_bits"])
    legal = set(assignment_ids(len(case["choices"])))
    if not valid or not valid <= legal or oracle["original_bits"] not in valid:
        raise ValueError("invalid grading table assignment metadata")
    if frozen:
        if frozen["status"] == ACCEPTED:
            ranked = frozen["prediction"]
            if len(ranked) != len(legal) or set(ranked) != legal:
                raise ValueError("frozen rank did not include complete pool")
        elif frozen["status"] not in ("timeout", "candidate_error", "invalid_output") or frozen["prediction"] is not None:
            raise ValueError("unknown frozen response status")
    return table, valid


def remaining(deadline):
    nanoseconds = deadline - monotonic_ns()
    if nanoseconds <= 0:
        raise TimeoutError("checker deadline expired")
    return nanoseconds / 1e9


class Checker:
    def __init__(self, offline):
        self.offline = offline
        self.toolchain = offline.toolchain_root()
        self.version = offline.rustc_version(self.toolchain)

    def verify(self, case, bits, expected, deadline):
        start = monotonic_ns()
        stages = {"compile_ns": None, "runtime_ns": None, "actual_sha256": None, "compiled": False}
        phase = "render"
        phase_start = start
        try:
            source = f"fn repair(x: i32, y: i32) -> i32 {{ {render(case, bits)} }}\n"
            with TemporaryDirectory() as directory:
                scratch = Path(directory)
                answer = scratch / "answer.rs"
                self.offline.write_new(answer, source.encode("utf-8"))
                phase = "compile"
                phase_start = monotonic_ns()
                program = self.offline.compile_rust(
                    self.toolchain, scratch, "repair", HARNESS, answer, timeout=remaining(deadline),
                )
                stages["compiled"] = True
                stages["compile_ns"] = monotonic_ns() - phase_start
                phase = "runtime"
                phase_start = monotonic_ns()
                actual = self.offline.run_candidate(program, b"", timeout=remaining(deadline))
                stages["runtime_ns"] = monotonic_ns() - phase_start
                stages["actual_sha256"] = sha256(actual).hexdigest()
            status = "match" if actual == expected else "mismatch"
            remaining(deadline)
        except (TimeoutError, subprocess.TimeoutExpired):
            if phase in ("compile", "runtime") and stages[f"{phase}_ns"] is None:
                stages[f"{phase}_ns"] = monotonic_ns() - phase_start
            status = "timeout"
        except ValueError as error:
            if phase == "render" or "bwrap:" in str(error):
                raise
            stages[f"{phase}_ns"] = monotonic_ns() - phase_start
            stages["diagnostic"] = str(error)
            status = f"{phase}_error"
        return {"bits": bits, "status": status, "elapsed_ns": monotonic_ns() - start, **stages}


def record_parity(result, valid):
    if result["status"] in ("match", "mismatch"):
        if (result["status"] == "match") != (result["bits"] in valid):
            result["oracle_disagreement"] = True


def event_stream(out, rows):
    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("xb") as stream:
        for value in rows:
            stream.write(canonical_bytes(value) + b"\n")
            stream.flush()
            if value.get("oracle_disagreement"):
                raise ValueError("independent oracle and compiled checker disagree")
            if value.get("checker_failure"):
                raise ValueError("qualification did not complete a compiled check")
    out.chmod(0o400)


def qualify(checker, cases, oracle, out):
    def rows():
        for request, truth in ordered_rows((cases, oracle)):
            expected, valid = validated(truth, request)
            case = request["case"]
            for bits in assignment_ids(len(case["choices"])):
                result = checker.verify(case, bits, expected, monotonic_ns() + DEADLINE_NS)
                record_parity(result, valid)
                yield {
                    "id": request["id"], "fixture_id": truth["fixture_id"],
                    "checker_failure": result["status"] not in ("match", "mismatch"), **result,
                }
    event_stream(out, rows())


def top_one(checker, cases, oracle, snapshot, out):
    def rows():
        for request, truth, frozen in ordered_rows((cases, oracle, snapshot)):
            expected, valid = validated(truth, request, frozen)
            row = {"id": request["id"], "stratum": truth["stratum"], "rank_status": frozen["status"]}
            if frozen["status"] != ACCEPTED:
                yield {**row, "pass_at_1": False, "check": None}
                continue
            result = checker.verify(request["case"], frozen["prediction"][0], expected, monotonic_ns() + DEADLINE_NS)
            record_parity(result, valid)
            yield {
                **row, "pass_at_1": result["status"] == "match", "check": result,
                "oracle_disagreement": result.get("oracle_disagreement", False),
            }
    event_stream(out, rows())


def search(checker, runner, binary, model, cases, oracle, snapshot, out):
    def rows():
        for request, truth, frozen in ordered_rows((cases, oracle, snapshot)):
            expected, valid = validated(truth, request, frozen)
            cold_start = monotonic_ns()
            row = {"id": request["id"], "stratum": truth["stratum"]}
            try:
                with runner.Ranker("repair", binary, model) as ranker:
                    cold_ns = ranker.cold_ns
                    replay = ranker.request(request)
            except TimeoutError:
                yield failure(row, "startup_timeout", monotonic_ns() - cold_start)
                continue
            except BrokenPipeError:
                yield failure(row, "startup_candidate_error", monotonic_ns() - cold_start)
                continue
            except (ValueError, RecursionError):
                yield failure(row, "startup_invalid_output", monotonic_ns() - cold_start)
                continue
            details = {**row, "cold_ns": cold_ns, "ranking_ns": replay.elapsed_ns, "rank_status": replay.status}
            if replay.status != ACCEPTED:
                yield failure(details, replay.status, cold_ns)
                continue
            if frozen["status"] != ACCEPTED:
                yield failure(details, "freeze_" + frozen["status"], cold_ns)
                continue
            if replay.prediction != frozen["prediction"]:
                yield failure(details, "changed_frozen_rank", cold_ns)
                continue
            deadline = replay.sent_ns + DEADLINE_NS
            attempts = []
            reason = "check_limit"
            for bits in replay.prediction[:CHECK_LIMIT]:
                if monotonic_ns() >= deadline:
                    reason = "deadline"
                    break
                result = checker.verify(request["case"], bits, expected, deadline)
                record_parity(result, valid)
                attempts.append(result)
                if result.get("oracle_disagreement"):
                    reason = "oracle_disagreement"
                    break
                if result["status"] == "match":
                    reason = "verified"
                    break
                if result["status"] == "timeout" or monotonic_ns() >= deadline:
                    reason = "deadline"
                    break
            elapsed = monotonic_ns() - replay.sent_ns
            if reason == "verified" and elapsed > DEADLINE_NS:
                reason = "deadline"
            solved = reason == "verified"
            yield {
                **details, "reason": reason, "solved": solved, "right_censored": not solved,
                "attempts": attempts, "observed_checks": len(attempts), "elapsed_ns": elapsed,
                "capped_checks": len(attempts) if solved else CHECK_LIMIT,
                "capped_elapsed_ns": elapsed if solved else DEADLINE_NS,
                "oracle_disagreement": reason == "oracle_disagreement",
            }
    event_stream(out, rows())


def failure(row, status, cold_ns):
    return {
        **row, "reason": status, "solved": False, "right_censored": True, "attempts": [],
        "observed_checks": 0, "capped_checks": CHECK_LIMIT, "capped_elapsed_ns": DEADLINE_NS,
        "cold_ns": cold_ns, "elapsed_ns": row.get("ranking_ns"),
    }


def manifest(cases, pools):
    for request, actual in ordered_rows((cases, pools)):
        if pool_manifest(request) != actual:
            raise ValueError("frozen public pool omits or reorders registered assignments")
        # Check the source template before any rank or grade leaves the trusted parent.
        render(request["case"], actual["pool"][0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--boundary", default=SCORER_DIR, type=Path)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("qualify", "top-one", "search"):
        sub = commands.add_parser(command)
        sub.add_argument("public", type=Path)
        sub.add_argument("pools", type=Path)
        sub.add_argument("oracle", type=Path)
        sub.add_argument("output", type=Path)
        if command != "qualify":
            sub.add_argument("--snapshot", required=True, type=Path)
        if command == "search":
            sub.add_argument("--binary", required=True, type=Path)
            sub.add_argument("--model", required=True, type=Path)
    args = parser.parse_args()
    runner, offline = load_boundary(args.boundary)
    manifest(args.public, args.pools)

    checker = Checker(offline)
    paths = {
        "public": args.public, "pools": args.pools, "oracle": args.oracle, "harness": HARNESS,
        "checker": Path(__file__), "local_runner": Path(offline.__file__),
        "campaign_runner": Path(runner.__file__), "wire_format": Path(__file__).with_name("wire.py"),
    }
    if args.command != "qualify":
        paths["snapshot"] = args.snapshot
    if args.command == "search":
        paths["binary"] = args.binary
        paths["model"] = args.model
    before = {label: data_hash(path) for label, path in paths.items()}
    started = monotonic_ns()
    if args.command == "qualify":
        qualify(checker, args.public, args.oracle, args.output)
    elif args.command == "top-one":
        top_one(checker, args.public, args.oracle, args.snapshot, args.output)
    else:
        search(checker, runner, args.binary, args.model, args.public, args.oracle, args.snapshot, args.output)
    if before != {label: data_hash(path) for label, path in paths.items()}:
        raise ValueError("input or sealed ranking changed during grading")
    write_json(args.output.with_suffix(".receipt.json"), {
        "command": args.command, "rustc": checker.version, "artifact_sha256": before,
        "output_sha256": data_hash(args.output), "elapsed_ns": monotonic_ns() - started,
    })


if __name__ == "__main__":
    main()
