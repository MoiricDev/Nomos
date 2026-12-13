#!/usr/bin/env python3
"""Prepare source-bound vision requests or attach a separately sealed GPU phase."""

import argparse
from hashlib import sha256
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "X-30/media"))

from inference import VISION_PROMPT, check_prediction, observations, profile
from media import digest, read_projection, seal, wire
from reason import strict_decode

REQUEST_SCHEMA = "x31-publisher-vision-request-v1"
RECEIPT_SCHEMA = "x31-publisher-vision-receipt-v1"
POLICY_SCHEMA = "x31-publisher-vision-policy-v1"
HEX = re.compile(r"[0-9a-f]{64}")


def require(valid, detail):
    if not valid:
        raise ValueError(detail)


def json_file(path):
    return strict_decode(path.read_bytes())


def projection_request(projection, source_id):
    data = read_projection(projection)
    source = json_file(HERE / "sources.json")[source_id]
    require(data.get("intake_only") is True and data.get("synthetic") is False
            and (data["episode"], data["media_sha256"], data["duration_ms"])
            == (source["video_id"], source["sha256"], source["duration_ms"]),
            "projection differs from the registered X-31 source")
    rows = [{"id": window["id"], "file": f"{window['id']}/{window['contact']['file']}",
             "sha256": window["contact"]["sha256"]}
            for window in data["windows"] if window["status"] == "ready"]
    return {"schema": REQUEST_SCHEMA, "source_id": source_id, "source_sha256": data["media_sha256"],
            "projection_sha256": digest(projection / "manifest.json"), "prompt": VISION_PROMPT, "rows": rows}


def policy_file(path, expected):
    raw = path.read_bytes()
    require(HEX.fullmatch(expected) and sha256(raw).hexdigest() == expected,
            "vision policy differs from the reviewed hash")
    policy = strict_decode(raw)
    require(set(policy) == {"schema", "worker_profile", "runtime_sha256", "method", "batch_size"}
            and policy["schema"] == POLICY_SCHEMA and HEX.fullmatch(policy["runtime_sha256"])
            and isinstance(policy["worker_profile"], str) and policy["worker_profile"]
            and policy["method"] in ("eager", "split_vision") and type(policy["batch_size"]) is int
            and policy["batch_size"] in (1, 2, 4)
            and (policy["method"] != "split_vision" or policy["batch_size"] > 1),
            "unsupported reviewed vision policy")
    return policy


def verify_archive(attempt, evidence):
    attempt = attempt.absolute()
    require(attempt.resolve(strict=True) == attempt and attempt.is_dir(), "expected a real terminal attempt directory")
    terminal_path = attempt / "terminal.json"
    require(terminal_path.is_file() and not terminal_path.is_symlink(), "attempt lacks a terminal record")
    raw_terminal = terminal_path.read_bytes()
    terminal = strict_decode(raw_terminal)
    required = {"launch.json", "worker.json", "stdout.log", "stderr.log"} | evidence
    require(terminal["attempt"] == attempt.name and terminal["status"] == "passed"
            and type(terminal["command_exit"]) is int and terminal["command_exit"] == 0
            and required <= terminal["files"].keys(), "attempt is incomplete or unsuccessful")
    for name, expected in terminal["files"].items():
        relative = Path(name)
        path = attempt / relative
        require(not relative.is_absolute() and relative.parts and ".." not in relative.parts
                and path.resolve(strict=True) == path and path.is_file()
                and path.stat().st_size == expected["bytes"] and digest(path) == expected["sha256"],
                f"terminal artifact differs from its seal: {name}")
    return attempt, terminal, sha256(raw_terminal).hexdigest()


def sealed_bytes(archive, terminal, name):
    expected = terminal["files"][name]
    raw = (archive / name).read_bytes()
    require(len(raw) == expected["bytes"] and sha256(raw).hexdigest() == expected["sha256"],
            f"GPU terminal artifact changed while loading: {name}")
    return raw


def vision_input(request):
    return [{"id": row["id"], "sha256": row["sha256"], "prompt": request["prompt"]}
            for row in request["rows"]]


def validate_worker(worker, policy):
    gpu = worker["gpu"]
    require(worker["status"] == "passed" and worker["mode"] == "gpu" and worker["physical_cores"] == 4
            and gpu["profile"] == policy["worker_profile"] and HEX.fullmatch(gpu["gate_sha256"])
            and gpu["initial_bytes"] == gpu["final_bytes"] == 0
            and 0 < gpu["sampled_peak_bytes"] <= gpu["hard_bytes"], "GPU worker evidence did not qualify")


def sealed_vision(attempt, request, policy, policy_sha256, expected_checkpoint):
    archive, terminal, terminal_sha = verify_archive(attempt, {
        "evidence/vision/receipt.json", "evidence/vision/predictions.jsonl",
    })
    worker_name, receipt_name = "worker.json", "evidence/vision/receipt.json"
    validate_worker(strict_decode(sealed_bytes(archive, terminal, worker_name)), policy)
    receipt = strict_decode(sealed_bytes(archive, terminal, receipt_name))
    expected = vision_input(request)
    request_sha = sha256(wire(request)).hexdigest()
    identity = {key: request[key] for key in ("source_id", "source_sha256", "projection_sha256")}
    required = {**identity, "schema": RECEIPT_SCHEMA, "request_sha256": request_sha,
                "ordered_ids": [row["id"] for row in expected], "requested": len(expected),
                "admitted": len(expected), "checkpoint": expected_checkpoint,
                **{key: policy[key] for key in ("runtime_sha256", "method", "batch_size")}}
    require(expected and all(receipt.get(key) == value for key, value in required.items())
            and all(type(receipt[key]) is int for key in ("requested", "admitted", "batch_size")),
            "GPU receipt differs from the approved projection, request, model or backend")
    predictions_name = "evidence/vision/predictions.jsonl"
    sealed = terminal["files"][predictions_name]
    require(receipt.get("predictions_sha256") == sealed["sha256"] and sealed["bytes"] <= 8 * 1024 * 1024,
            "GPU prediction stream differs from the vision receipt or exceeds its bound")
    raw_predictions = sealed_bytes(archive, terminal, predictions_name)
    predictions = [strict_decode(line) for line in raw_predictions.splitlines()]
    check_prediction(expected, predictions, "vision")
    for row in predictions:
        tokens = row["generated_token_ids"]
        require(isinstance(tokens, list) and 0 < len(tokens) <= 40
                and all(type(token) is int and token >= 0 for token in tokens)
                and isinstance(row["text"], str) and len(row["text"].encode()) <= 2_000
                and row.get("device") == "cuda" and row.get("method") == policy["method"]
                and row.get("batch_size") == policy["batch_size"] and isinstance(row.get("timing"), dict),
                f"invalid GPU vision result for {row['id']}")
    provenance = {**identity, "mode": "vision", "backend": "cuda", "gpu_attempt": archive.name,
                  "gpu_terminal_sha256": terminal_sha, "gpu_worker_sha256": terminal["files"][worker_name]["sha256"],
                  "gpu_receipt_sha256": terminal["files"][receipt_name]["sha256"], "policy_sha256": policy_sha256,
                  "request_sha256": request_sha, "predictions_sha256": sealed["sha256"],
                  "requested": len(expected), "admitted": len(predictions)}

    def provide(requests, directory):
        require([{key: row[key] for key in ("id", "sha256", "prompt")} for row in requests] == expected,
                "X-30 observer requested different vision inputs")
        directory.mkdir(mode=0o700)
        seal(directory / "predictions.jsonl", raw_predictions)
        seal(directory / "receipt.json", wire(provenance))
        return predictions

    return provide, provenance


def load_request(projection, request_path):
    raw = request_path.read_bytes()
    request = projection_request(projection, strict_decode(raw)["source_id"])
    require(raw == wire(request), "prepared vision request differs from the projection")
    return request


def phase_plan(args):
    project, _, project_sha = verify_archive(args.project_attempt, {
        "evidence/source.json", "evidence/projection/manifest.json", "evidence/vision-request.json",
    })
    artifacts = project / "evidence"
    request = load_request(artifacts / "projection", artifacts / "vision-request.json")
    policy = policy_file(args.policy, args.policy_sha256)
    checkpoint = profile("vision")[2]
    plan = {"source_id": request["source_id"], "source_sha256": request["source_sha256"],
            "projection_sha256": request["projection_sha256"], "project_attempt": project.name,
            "project_terminal_sha256": project_sha, "request_sha256": sha256(wire(request)).hexdigest(),
            "gpu_attempt": args.gpu_attempt.name, "policy_sha256": args.policy_sha256, "backend": "cpu"}
    if args.gpu_attempt.is_dir():
        require((args.gpu_attempt / "terminal.json").is_file(), "GPU attempt has no confirmed terminal outcome")
    try:
        _, receipt = sealed_vision(args.gpu_attempt, request, policy, args.policy_sha256, checkpoint)
    except (OSError, ValueError, KeyError, TypeError) as error:
        plan["fallback_reason"] = str(error)[:600]
        terminal = args.gpu_attempt / "terminal.json"
        if terminal.is_file() and not terminal.is_symlink():
            plan["gpu_terminal_sha256"] = digest(terminal)
    else:
        plan.update(receipt)
    seal(args.output, wire(plan))
    print(wire(plan).decode(), end="")


def assemble(args):
    request = load_request(args.projection, args.request)
    request_sha = sha256(wire(request)).hexdigest()
    approved = (args.gpu_attempt, args.policy, args.policy_sha256)
    require(not any(approved) or all(approved), "GPU attachment requires its terminal attempt, policy and policy hash")
    provider = None
    provenance = {"backend": "cpu", "request_sha256": request_sha, "projection_sha256": request["projection_sha256"]}
    if args.gpu_attempt:
        policy = policy_file(args.policy, args.policy_sha256)
        checkpoint = profile("vision")[2]
        provider, provenance = sealed_vision(args.gpu_attempt, request, policy, args.policy_sha256, checkpoint)
    anchors = json_file(args.anchors)
    require(isinstance(anchors, list) and len(set(anchors)) == len(anchors), "invalid temporal anchor roster")
    result = observations(args.projection, args.output, anchors, vision_provider=provider)
    require(result["projection_sha256"] == request["projection_sha256"], "projection changed during assembly")
    seal(args.output / "vision-provenance.json", wire(provenance))
    print(wire(result["counts"]).decode(), end="")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    prepare = commands.add_parser("prepare")
    prepare.add_argument("source_id")
    prepare.add_argument("projection", type=Path)
    prepare.add_argument("request", type=Path)
    plan = commands.add_parser("plan")
    plan.add_argument("project_attempt", type=Path)
    plan.add_argument("gpu_attempt", type=Path)
    plan.add_argument("policy", type=Path)
    plan.add_argument("policy_sha256")
    plan.add_argument("output", type=Path)
    attach = commands.add_parser("assemble")
    attach.add_argument("projection", type=Path)
    attach.add_argument("request", type=Path)
    attach.add_argument("anchors", type=Path)
    attach.add_argument("output", type=Path)
    attach.add_argument("--gpu-attempt", type=Path)
    attach.add_argument("--policy", type=Path)
    attach.add_argument("--policy-sha256")
    args = parser.parse_args()
    if args.command == "prepare":
        seal(args.request, wire(projection_request(args.projection, args.source_id)))
    elif args.command == "plan":
        phase_plan(args)
    else:
        assemble(args)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError) as error:
        sys.exit(f"publisher vision handoff: {error}")
