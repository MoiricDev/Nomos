#!/usr/bin/env python3
"""Run the one reserved synthetic no-web-search transport canary."""

from __future__ import annotations

from datetime import datetime, timezone
import fcntl
import json
import os
from pathlib import Path
import subprocess
import time

import codex_transport as common


IDENT = "x29-web-search-canary-02"
ARCHIVE = common.ARCHIVE_ROOT / "web-search-canary-v1"
SCHEMA = Path(__file__).resolve().parent / "public-h3-dev" / "answer.schema.json"
PROMPT = ("Use only this synthetic record. What color is the marker? "
          "Return JSON with answer and abstain only. Record: marker=violet.")
EXPECTED = {"answer": "violet", "abstain": False}
EXPECTED_CLI_SHA256 = "dd5bfdf19d794dcc6fb482d2d5a2d9fb31d11f6caa44b303bb72890d461e8a02"
WEB_SEARCH_CONFIG = 'web_search="disabled"'


def read_rows(path: Path) -> list[dict]:
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text().splitlines() if line]


def build_command(response_path: Path) -> list[str]:
    command = [str(common.CODEX), "exec", "--model", common.MODEL,
               "--sandbox", "read-only", "--ephemeral", "--ignore-user-config",
               "--skip-git-repo-check", "-c", f'model_reasoning_effort="{common.EFFORT}"',
               "-c", WEB_SEARCH_CONFIG, "--strict-config", "--color", "never",
               "--json", "--output-schema", str(SCHEMA),
               "--output-last-message", str(response_path)]
    for feature in common.DISABLED_FEATURES:
        command.extend(["--disable", feature])
    command.append("-")
    return command


def run() -> dict:
    report = common.preflight()
    cli_path = common.CODEX.resolve(strict=True)
    cli_sha256 = common.digest(cli_path.read_bytes())
    if cli_sha256 != EXPECTED_CLI_SHA256:
        raise RuntimeError("Codex CLI binary differs from the frozen canary digest")
    ARCHIVE.mkdir(parents=True, exist_ok=True, mode=0o700)
    os.chmod(ARCHIVE, 0o700)
    lock_fd = common.acquire_dispatch_lock()
    reserve_lock = os.open(ARCHIVE / ".canary.lock", os.O_WRONLY | os.O_CREAT, 0o600)
    try:
        fcntl.flock(reserve_lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        journal = ARCHIVE / "reservations.jsonl"
        rows = read_rows(journal)
        if any(row.get("call_id") == IDENT for row in rows):
            raise RuntimeError(f"frozen canary ID already exists; never retry: {IDENT}")

        attempt = ARCHIVE / "calls" / IDENT
        (ARCHIVE / "calls").mkdir(parents=True, exist_ok=True, mode=0o700)
        os.chmod(ARCHIVE / "calls", 0o700)
        attempt.mkdir(mode=0o700)
        work = attempt / "cwd"
        work.mkdir(mode=0o700)
        if list(work.iterdir()):
            raise RuntimeError("canary working directory is not empty")
        prompt_bytes = PROMPT.encode("utf-8")
        schema_bytes = SCHEMA.read_bytes()
        common.write_private(attempt / "prompt.txt", prompt_bytes)
        common.write_private(attempt / "schema.json", schema_bytes)
        command = build_command(attempt / "response.txt")
        config = {"model_selector": common.MODEL, "reasoning_effort": common.EFFORT,
                  "cli_binary_sha256": cli_sha256,
                  "web_search_mode": "disabled (top-level CLI config override)",
                  "read_only": True, "ephemeral": True,
                  "disabled_features": list(common.DISABLED_FEATURES),
                  "effective_feature_states": report["effective_feature_states"],
                  "effective_features_sha256": report["effective_features_sha256"],
                  "schema_sha256": common.digest(schema_bytes)}
        common.append_jsonl(journal, {"event": "reserved", "call_id": IDENT,
                                     "study": "X-29 synthetic web-search transport canary",
                                     "at_utc": datetime.now(timezone.utc).isoformat(),
                                     "input_sha256": common.digest(prompt_bytes),
                                     "authorized_route": "ChatGPT sign-in only; API-key billing prohibited"})
        common.write_private(ARCHIVE / "provider-model-report.json", common.canonical(report))
        common.append_jsonl(journal, {"event": "attempt_started", "call_id": IDENT,
                                     "at_utc": datetime.now(timezone.utc).isoformat(),
                                     "input_sha256": common.digest(prompt_bytes),
                                     "configuration": config})
        started = time.monotonic()
        exit_code = 124
        timed_out = False
        with (attempt / "events.jsonl").open("wb") as events, (attempt / "stderr.log").open("wb") as stderr:
            os.chmod(attempt / "events.jsonl", 0o600)
            os.chmod(attempt / "stderr.log", 0o600)
            try:
                result = subprocess.run(command, cwd=work, input=prompt_bytes,
                                        stdout=events, stderr=stderr, env=common.clean_env(),
                                        timeout=120, check=False)
                exit_code = result.returncode
            except subprocess.TimeoutExpired:
                timed_out = True
        elapsed = round(time.monotonic() - started, 3)
        response_path = attempt / "response.txt"
        response_bytes = response_path.read_bytes() if response_path.exists() else b""
        if response_path.exists():
            os.chmod(response_path, 0o600)
        try:
            response = json.loads(response_bytes)
        except (ValueError, UnicodeDecodeError):
            response = None
        events = common.events_report(attempt / "events.jsonl")
        accepted = (exit_code == 0 and not timed_out and response == EXPECTED
                    and events["malformed_event_lines"] == 0
                    and events["turn_completed_count"] == 1 and events["usage"] is not None
                    and len(events["session_ids"]) == 1
                    and not events["non_answer_item_types"]
                    and not events["unexpected_event_types"]
                    and not events["quota_response_detected"]
                    and events["web_search_started_count"] == 0
                    and events["web_search_completed_count"] == 0
                    and len(response_bytes) <= 8192)
        receipt = {"call_id": IDENT, "status": "accepted" if accepted else "invalid_or_indeterminate",
                   "cli_version": report["cli_version"], "auth_route": report["auth_route"],
                   "model_selector": common.MODEL, "reasoning_effort": common.EFFORT,
                   "cli_binary_sha256": cli_sha256,
                   "source_revision": common.source_revision(),
                   "source_files_sha256": {
                       Path(__file__).name: common.digest(Path(__file__).read_bytes()),
                       Path(common.__file__).name: common.digest(Path(common.__file__).read_bytes()),
                   },
                   "input_sha256": common.digest(prompt_bytes),
                   "schema_sha256": config["schema_sha256"],
                   "submitted_answer_utf8_bytes": len(response_bytes),
                   "response": response, "exit_code": exit_code, "timed_out": timed_out,
                   "elapsed_seconds": elapsed, "events": events, "configuration": config}
        receipt_bytes = common.canonical(receipt)
        common.write_private(attempt / "result.json", receipt_bytes)
        common.append_jsonl(journal, {"event": "attempt_finished", "call_id": IDENT,
                                     "at_utc": datetime.now(timezone.utc).isoformat(),
                                     "status": receipt["status"],
                                     "receipt_sha256": common.digest(receipt_bytes)})
        common.write_private(ARCHIVE / "summary-latest.json", receipt_bytes)
        print(json.dumps(receipt, indent=2))
        return receipt
    finally:
        os.close(reserve_lock)
        os.close(lock_fd)


if __name__ == "__main__":
    run()
