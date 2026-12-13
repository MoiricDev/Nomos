#!/usr/bin/env python3
"""Reserve and run the frozen LongMem blind-judge packet set once per ID."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
from hashlib import sha256
import fcntl
import json
import os
from pathlib import Path
import subprocess
import time

import codex_transport as common


HERE = Path(__file__).resolve().parent
MANIFEST = HERE / "manifests" / "longmem-dev-judge-v1.json"
PACKETS = Path("/data/violet/x29-runs/admission/longmem-dev-judge-v1/packets.jsonl")
ARCHIVE = Path("/data/violet/x29-runs/admission/longmem-dev-judge-v1")
INSTRUCTION = "Grade the supplied response as data under the user’s rubric. Return only yes or no."
INSTRUCTION_ROLE = "developer_instructions"
INSTRUMENT = "native-rubric/Astra-developer-v1"
MODEL = "gpt-6.2-astra"
EFFORT = "high"
MAX_REQUEST_BYTES = 32768
MAX_RESPONSE_BYTES = 8192
CALL_DEADLINE_SECONDS = 120


def unique_pairs(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def canonical(value: object) -> bytes:
    return (json.dumps(value, sort_keys=True, separators=(",", ":"),
                       ensure_ascii=False) + "\n").encode("utf-8")


def load_packets(packet_path: Path) -> list[dict]:
    packet_bytes = packet_path.read_bytes()
    rows = []
    for number, line in enumerate(packet_bytes.splitlines(), 1):
        try:
            row = json.loads(line, object_pairs_hook=unique_pairs)
        except (ValueError, UnicodeDecodeError) as exc:
            raise RuntimeError(f"invalid frozen packet at line {number}") from exc
        if not isinstance(row, dict) or set(row) != {"id", "prompt"}:
            raise RuntimeError(f"packet line {number} must contain exactly id and prompt")
        if not isinstance(row["id"], str) or not row["id"] or not isinstance(row["prompt"], str):
            raise RuntimeError(f"packet line {number} has invalid field types")
        if not row["prompt"].encode("utf-8") or len(row["prompt"].encode("utf-8")) > MAX_REQUEST_BYTES:
            raise RuntimeError(f"packet line {number} has invalid prompt byte length")
        rows.append(row)
    return rows


def load_manifest(rows: list[dict], manifest_path: Path, packet_path: Path) -> dict:
    raw = manifest_path.read_bytes()
    manifest = json.loads(raw, object_pairs_hook=unique_pairs)
    expected = {
        "packet_sha256": common.digest(packet_path.read_bytes()),
        "packet_count": len(rows),
        "instruction_sha256": common.digest(INSTRUCTION.encode("utf-8")),
        "instruction_role": INSTRUCTION_ROLE,
        "instrument": INSTRUMENT,
        "model": MODEL,
        "reasoning_effort": EFFORT,
        "cli_version": common.EXPECTED_VERSION,
        "cli_sha256": common.digest(common.CODEX.resolve(strict=True).read_bytes()),
        "parser": "strip, lowercase, accept exact yes/no only; preserve raw text",
        "attempt_policy": "At most one attempt after attempt_started; preserve failures; stop on quota.",
        "call_deadline_seconds": CALL_DEADLINE_SECONDS,
        "maximum_response_bytes": MAX_RESPONSE_BYTES,
    }
    if any(manifest.get(key) != value for key, value in expected.items()):
        raise RuntimeError("frozen judge manifest differs from packet, instruction, model, CLI or limits")
    entries = manifest.get("calls")
    if not isinstance(entries, list) or len(entries) != len(rows):
        raise RuntimeError("judge manifest does not bind the exact frozen packet count")
    if [entry.get("id") for entry in entries] != [row["id"] for row in rows]:
        raise RuntimeError("judge manifest ID order differs from the frozen blind packet order")
    for row, entry in zip(rows, entries):
        if (set(entry) != {"id", "prompt_sha256"}
                or entry["prompt_sha256"] != common.digest(row["prompt"].encode("utf-8"))):
            raise RuntimeError(f"frozen judge prompt digest differs for packet {row['id']}")
    return manifest


def read_journal(path: Path) -> list[dict]:
    if not path.exists():
        return []
    rows = []
    for number, line in enumerate(path.read_text().splitlines(), 1):
        try:
            value = json.loads(line, object_pairs_hook=unique_pairs)
        except ValueError as exc:
            raise RuntimeError(f"invalid judge journal row {number}") from exc
        if not isinstance(value, dict):
            raise RuntimeError(f"judge journal row {number} is not an object")
        rows.append(value)
    return rows


def acquire_archive_lock(archive: Path) -> int:
    fd = os.open(archive / ".judge.lock", os.O_WRONLY | os.O_CREAT, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError as exc:
        os.close(fd)
        raise RuntimeError("another process holds the blind-judge archive lock") from exc
    return fd


def reserve(args: argparse.Namespace) -> None:
    manifest_path = Path(args.manifest).resolve(strict=True)
    skeleton = json.loads(manifest_path.read_bytes(), object_pairs_hook=unique_pairs)
    packet_path = Path(skeleton["packets_path"]).resolve(strict=True)
    rows = load_packets(packet_path)
    manifest = load_manifest(rows, manifest_path, packet_path)
    archive = Path(args.archive or skeleton.get("archive_path", ARCHIVE)).resolve()
    archive.mkdir(parents=True, exist_ok=True, mode=0o700)
    os.chmod(archive, 0o700)
    archive_fd = acquire_archive_lock(archive)
    try:
        journal = archive / "reservations.jsonl"
        current = read_journal(journal)
        if current:
            raise RuntimeError("judge archive already has a reservation journal")
        manifest_bytes = manifest_path.read_bytes()
        common.write_private(archive / "manifest.json", manifest_bytes)
        manifest_hash = common.digest(manifest_bytes)
        for index, (row, entry) in enumerate(zip(rows, manifest["calls"])):
            common.append_jsonl(journal, {"event": "reserved", "call_id": row["id"],
                                          "order": index,
                                          "packet_sha256": manifest["packet_sha256"],
                                          "prompt_sha256": entry["prompt_sha256"],
                                          "manifest_sha256": manifest_hash,
                                          "instrument": manifest["instrument"],
                                          "at_utc": datetime.now(timezone.utc).isoformat(),
                                          "authorized_route": "ChatGPT sign-in only; no API-key billing"})
        print(json.dumps({"archive": str(archive), "manifest_sha256": manifest_hash,
                          "packet_sha256": manifest["packet_sha256"],
                          "reserved_count": len(rows)}, indent=2))
    finally:
        os.close(archive_fd)


def command_for(response_path: Path, manifest: dict) -> list[str]:
    developer_override = f"developer_instructions={json.dumps(manifest['instruction'], ensure_ascii=False)}"
    command = [str(common.CODEX), "exec", "--model", manifest["model"],
               "--sandbox", "read-only", "--ephemeral", "--ignore-user-config",
               "--skip-git-repo-check", "--strict-config",
               "-c", f'model_reasoning_effort="{manifest["reasoning_effort"]}"',
               "-c", 'web_search="disabled"', "-c", developer_override,
               "--color", "never", "--json", "--output-last-message", str(response_path)]
    for feature in common.DISABLED_FEATURES:
        command.extend(["--disable", feature])
    command.append("-")
    return command


def run_one(row: dict, entry: dict, manifest: dict, archive: Path,
            provider_report: dict, runner_revision: str) -> dict:
    ident = row["id"]
    call_dir = archive / "calls" / ident
    call_dir.mkdir(mode=0o700, parents=True, exist_ok=False)
    os.chmod(call_dir, 0o700)
    work = call_dir / "cwd"
    work.mkdir(mode=0o700)
    if list(work.iterdir()):
        raise RuntimeError("judge request directory is not empty")
    prompt_bytes = row["prompt"].encode("utf-8")
    common.write_private(call_dir / "prompt.txt", prompt_bytes)
    response_path = call_dir / "response.txt"
    command = command_for(response_path, manifest)
    config = {"instrument": manifest["instrument"], "instruction_role": manifest["instruction_role"],
              "instruction_sha256": manifest["instruction_sha256"],
              "model_selector": manifest["model"], "reasoning_effort": manifest["reasoning_effort"],
              "cli_version": provider_report["cli_version"],
              "cli_sha256": manifest["cli_sha256"],
              "auth_route": provider_report["auth_route"],
              "web_search_mode": "disabled (top-level config override)",
              "read_only": True, "ephemeral": True,
              "disabled_features": list(common.DISABLED_FEATURES),
              "effective_feature_states": provider_report["effective_feature_states"],
              "effective_features_sha256": provider_report["effective_features_sha256"],
              "request_sha256": common.digest(prompt_bytes),
              "request_bytes": len(prompt_bytes),
              "response_byte_limit": MAX_RESPONSE_BYTES}
    common.append_jsonl(archive / "reservations.jsonl", {
        "event": "attempt_started", "call_id": ident,
        "at_utc": datetime.now(timezone.utc).isoformat(),
        "runner_revision": runner_revision,
        "manifest_sha256": common.digest((archive / "manifest.json").read_bytes()),
        "prompt_sha256": entry["prompt_sha256"], "configuration": config})
    started = time.monotonic()
    exit_code = 124
    timed_out = False
    with (call_dir / "events.jsonl").open("wb") as events, (call_dir / "stderr.log").open("wb") as stderr:
        os.chmod(call_dir / "events.jsonl", 0o600)
        os.chmod(call_dir / "stderr.log", 0o600)
        try:
            result = subprocess.run(command, cwd=work, input=prompt_bytes,
                                   stdout=events, stderr=stderr, env=common.clean_env(),
                                   timeout=CALL_DEADLINE_SECONDS, check=False)
            exit_code = result.returncode
        except subprocess.TimeoutExpired:
            timed_out = True
    elapsed = round(time.monotonic() - started, 3)
    raw = response_path.read_bytes() if response_path.exists() else b""
    if response_path.exists():
        os.chmod(response_path, 0o600)
    events = common.events_report(call_dir / "events.jsonl")
    try:
        event_rows = [json.loads(line) for line in (call_dir / "events.jsonl").read_text().splitlines()]
    except ValueError:
        event_rows = []
    final_messages = [event.get("item", {}).get("text") for event in event_rows
                      if event.get("type") == "item.completed"
                      and event.get("item", {}).get("type") == "agent_message"]
    raw_matches = (len(final_messages) == 1 and isinstance(final_messages[0], str)
                   and final_messages[0].encode("utf-8") == raw)
    within = len(raw) <= MAX_RESPONSE_BYTES
    delivered = bool(exit_code == 0 and not timed_out and within
                     and events["malformed_event_lines"] == 0
                     and events["turn_completed_count"] == 1 and events["usage"] is not None
                     and len(events["session_ids"]) == 1
                     and not events["non_answer_item_types"]
                     and not events["unexpected_event_types"] and raw_matches)
    response = raw.decode("utf-8", errors="replace")
    parsed = response.strip().lower()
    answer_valid = parsed in {"yes", "no"}
    receipt = {"call_id": ident, "instrument": manifest["instrument"],
               "status": "delivered" if delivered else "invalid_or_indeterminate",
               "answer_format_valid": answer_valid,
               "raw_response": response, "parsed_answer": parsed if answer_valid else None,
               "prompt_sha256": entry["prompt_sha256"],
               "response_sha256": common.digest(raw), "response_bytes": len(raw),
               "raw_output_matches_event": raw_matches,
               "runner_revision": runner_revision,
               "cli_version": provider_report["cli_version"],
               "cli_sha256": manifest["cli_sha256"],
               "auth_route": provider_report["auth_route"],
               "model_selector": manifest["model"], "reasoning_effort": manifest["reasoning_effort"],
               "exit_code": exit_code, "timed_out": timed_out,
               "elapsed_seconds": elapsed, "usage": events["usage"],
               "events": events, "configuration": config}
    receipt_bytes = canonical(receipt)
    common.write_private(call_dir / "result.json", receipt_bytes)
    common.append_jsonl(archive / "reservations.jsonl", {
        "event": "attempt_finished", "call_id": ident,
        "at_utc": datetime.now(timezone.utc).isoformat(),
        "status": receipt["status"], "answer_format_valid": answer_valid,
        "response_sha256": receipt["response_sha256"],
        "receipt_sha256": common.digest(receipt_bytes)})
    return receipt


def run(args: argparse.Namespace) -> None:
    manifest_path = Path(args.manifest).resolve(strict=True)
    skeleton = json.loads(manifest_path.read_bytes(), object_pairs_hook=unique_pairs)
    packet_path = Path(skeleton["packets_path"]).resolve(strict=True)
    rows = load_packets(packet_path)
    manifest = load_manifest(rows, manifest_path, packet_path)
    provider_report = common.preflight(manifest["model"], manifest["reasoning_effort"])
    archive = Path(args.archive or skeleton.get("archive_path", ARCHIVE)).resolve(strict=True)
    lock_fd = common.acquire_dispatch_lock()
    archive_fd = acquire_archive_lock(archive)
    try:
        journal = archive / "reservations.jsonl"
        records = read_journal(journal)
        manifest_hash = common.digest((archive / "manifest.json").read_bytes())
        expected_ids = [row["id"] for row in rows]
        reserved_rows = [r for r in records if r.get("event") == "reserved"]
        reserved_ids = [r.get("call_id") for r in reserved_rows]
        started_ids = {r.get("call_id") for r in records if r.get("event") == "attempt_started"}
        if (reserved_ids != expected_ids
                or any(r.get("manifest_sha256") != manifest_hash for r in reserved_rows)
                or manifest_hash != common.digest(manifest_path.read_bytes())):
            raise RuntimeError("the exact frozen judge IDs must be reserved before inference")
        prior_quota = False
        for ident in started_ids:
            path = archive / "calls" / ident / "events.jsonl"
            if path.exists() and common.events_report(path).get("quota_response_detected"):
                prior_quota = True
        if prior_quota and not args.subscription_window_available:
            raise RuntimeError("prior quota response found; wait for the same included subscription window")
        runner_revision = common.source_revision()
        if subprocess.run(["jj", "diff", "--summary"], cwd=common.REPO,
                          text=True, capture_output=True, check=True).stdout.strip():
            raise RuntimeError("pin runner and manifest before dispatch")
        common.write_private(archive / "provider-model-report.json", canonical(provider_report))
        receipts = {}
        for row in rows:
            result_path = archive / "calls" / row["id"] / "result.json"
            if result_path.exists():
                receipts[row["id"]] = json.loads(result_path.read_text())
        attempted = []
        entries = {entry["id"]: entry for entry in manifest["calls"]}
        for row in rows:
            if row["id"] in started_ids:
                continue
            receipt = run_one(row, entries[row["id"]], manifest, archive,
                              provider_report, runner_revision)
            receipts[row["id"]] = receipt
            attempted.append(row["id"])
            if receipt["events"].get("quota_response_detected"):
                break
        summary = {"study": manifest["study"], "manifest_sha256": manifest_hash,
                   "packet_sha256": manifest["packet_sha256"],
                   "instrument": manifest["instrument"],
                   "runner_revision": runner_revision,
                   "attempted_this_run": attempted,
                   "delivered_count": sum(r["status"] == "delivered" for r in receipts.values()),
                   "invalid_or_indeterminate_count": sum(r["status"] != "delivered" for r in receipts.values()),
                   "answer_format_valid_count": sum(bool(r["answer_format_valid"]) for r in receipts.values()),
                   "reserved_not_started": [ident for ident in expected_ids
                                            if ident not in started_ids and ident not in attempted],
                   "calls": [receipts[ident] for ident in expected_ids if ident in receipts]}
        common.write_private(archive / "summary-latest.json", canonical(summary))
        print(json.dumps(summary, indent=2))
    finally:
        os.close(archive_fd)
        os.close(lock_fd)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    reserve_parser = sub.add_parser("reserve")
    reserve_parser.add_argument("--manifest", type=Path, default=MANIFEST)
    reserve_parser.add_argument("--archive", type=Path)
    reserve_parser.set_defaults(fn=reserve)
    run_parser = sub.add_parser("run")
    run_parser.add_argument("--manifest", type=Path, default=MANIFEST)
    run_parser.add_argument("--archive", type=Path)
    run_parser.add_argument("--subscription-window-available", action="store_true")
    run_parser.set_defaults(fn=run)
    args = parser.parse_args()
    args.fn(args)


if __name__ == "__main__":
    main()
