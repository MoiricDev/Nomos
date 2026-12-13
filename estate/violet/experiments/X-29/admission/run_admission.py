#!/usr/bin/env python3
"""Run the frozen X-29 public hosted-route admission calls exactly once each.

All prompt/response material and the append-only reservation journal live in
the private run archive. A call ID with an attempt-started record is never
retried, including after timeout, interruption, or malformed output.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
from hashlib import sha256
import fcntl
import json
import os
from pathlib import Path
import re
import subprocess
import time


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
STUDY = HERE / "hosted-calls.json"
FIXTURE = HERE / "public-h3-dev"
CODEX = Path("/home/kmosoti/.local/bin/codex")
ARCHIVE_ROOT = Path("/data/violet/x29-runs/admission")
DISPATCH_LOCK = ARCHIVE_ROOT / ".subscription-dispatch.lock"
EXPECTED_VERSION = "codex-cli 0.167.1"
MODEL = "gpt-6-luna"
EFFORT = "low"
MAX_BYTES = 8192
DISABLED_FEATURES = (
    "apps",
    "browser_use",
    "browser_use_external",
    "browser_use_full_cdp_access",
    "computer_use",
    "shell_tool",
    "view_image",
    "image_generation",
    "skill_search",
    "enable_mcp_apps",
    "mcp_2026_07_28",
    "standalone_web_search",
    "search_tool",
    "tool_search",
    "tool_search_always_defer_mcp_tools",
    "tool_suggest",
    "code_mode",
    "code_mode_only",
    "code_mode_tool_search",
    "multi_agent",
    "multi_agent_v2",
    "multi_agent_v2_dynamic_tools",
    "apps_early_resource_discovery",
    "plugins",
    "remote_plugin",
    "plugin_discovery_prefetch",
    "skill_mcp_dependency_install",
)


def digest(data: bytes) -> str:
    return sha256(data).hexdigest()


def canonical(value: object) -> bytes:
    return (json.dumps(value, sort_keys=True, separators=(",", ":"),
                       ensure_ascii=False) + "\n").encode("utf-8")


def append_jsonl(path: Path, row: dict) -> None:
    payload = canonical(row)
    fd = os.open(path, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
    try:
        os.write(fd, payload)
        os.fsync(fd)
    finally:
        os.close(fd)


def write_private(path: Path, data: bytes) -> None:
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    try:
        os.write(fd, data)
        os.fsync(fd)
    finally:
        os.close(fd)


def acquire_dispatch_lock() -> int:
    DISPATCH_LOCK.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    fd = os.open(DISPATCH_LOCK, os.O_WRONLY | os.O_CREAT, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError as exc:
        os.close(fd)
        raise RuntimeError("another native admission block holds the subscription dispatcher") from exc
    return fd


def read_journal(path: Path) -> list[dict]:
    if not path.exists():
        return []
    rows = []
    for number, line in enumerate(path.read_text().splitlines(), 1):
        try:
            row = json.loads(line)
        except ValueError as exc:
            raise RuntimeError(f"journal line {number} is invalid JSON") from exc
        if not isinstance(row, dict):
            raise RuntimeError(f"journal line {number} is not an object")
        rows.append(row)
    return rows


def study_data() -> dict:
    spec = json.loads(STUDY.read_text())
    if (spec.get("maximum_requests") != 7 or spec.get("model") != MODEL
            or spec.get("reasoning_effort") != EFFORT
            or len(spec.get("requests", [])) != 7):
        raise RuntimeError("hosted-call specification differs from the authorized seven-call block")
    ids = [item.get("id") for item in spec["requests"]]
    if len(ids) != len(set(ids)) or [item.get("kind") for item in spec["requests"]] != [
            "text", "text", "image", "image", "interactive", "interactive", "interactive"]:
        raise RuntimeError("call IDs or public admission ordering changed")
    return spec


def source_revision() -> str:
    result = subprocess.run(
        ["jj", "log", "--no-graph", "-r", "@-", "-T", "commit_id"], cwd=REPO,
        text=True, capture_output=True, check=True,
    )
    value = result.stdout.strip()
    if not re.fullmatch(r"[0-9a-f]{40,64}", value):
        raise RuntimeError("could not identify immutable source commit")
    return value


def clean_env() -> dict[str, str]:
    # The CLI still reads ChatGPT sign-in from CODEX_HOME (or its default under
    # HOME); no arbitrary inherited environment reaches the request process.
    env = {key: os.environ[key] for key in ("PATH", "HOME", "CODEX_HOME", "LANG", "LC_ALL", "TERM")
           if key in os.environ}
    env.setdefault("PATH", "/home/kmosoti/.local/bin:/usr/bin:/bin")
    env.setdefault("HOME", "/home/kmosoti")
    return env


def preflight() -> dict:
    for key in os.environ:
        if re.search(r"(OPENAI.*KEY|API.?KEY)", key, re.IGNORECASE):
            raise RuntimeError(f"API-key environment variable is present: {key}")
    version = subprocess.run([str(CODEX), "--version"], env=clean_env(), text=True,
                             capture_output=True, check=True, timeout=10).stdout.strip()
    if version != EXPECTED_VERSION:
        raise RuntimeError(f"unexpected Codex CLI version: {version!r}")
    auth = subprocess.run([str(CODEX), "login", "status"], env=clean_env(), text=True,
                          capture_output=True, timeout=10)
    auth_text = (auth.stdout + auth.stderr).strip()
    if auth.returncode != 0 or "Logged in using ChatGPT" not in auth_text:
        raise RuntimeError("ChatGPT sign-in was not verified by codex login status")
    return {"cli_version": version, "auth_route": "ChatGPT sign-in",
            "auth_status": "Logged in using ChatGPT", "api_key_environment": "absent",
            "model_selector": MODEL, "reasoning_effort": EFFORT,
            "model_effort_source": "explicit Codex CLI model flag and model_reasoning_effort request configuration",
            "sandbox": "read-only", "ephemeral": True,
            "disabled_features": list(DISABLED_FEATURES)}


def request_prompt(item: dict, prior_action: str | None = None,
                   env_result: str | None = None, observation: str | None = None) -> str:
    if item["kind"] != "interactive":
        return item["prompt"]
    if item.get("step") == 1:
        return item["prompt"]
    template = item["prompt_template"]
    replacements = {"previous_action": prior_action or "<invalid-or-unparseable>",
                    "environment_observation": observation or "",
                    "environment_result": env_result or ""}
    return template.format(**replacements)


def action_from(outcome: dict) -> str | None:
    value = outcome.get("response", {}).get("action")
    if isinstance(value, str) and 0 < len(value.encode("utf-8")) <= 96:
        return value
    return None


def interactive_environment(step: int, action: str | None, spec: dict) -> tuple[str, str]:
    transitions = spec["interactive_transition"]
    if step == 1:
        return transitions["step_2"].get(action, transitions["step_2"]["invalid"]), ""
    if step == 2:
        row = transitions["step_3"].get(action, transitions["step_3"]["other"])
        return row["environment_observation"], row["environment_result"]
    return "", ""


def request_material(item: dict, spec: dict, results: dict[str, dict]) -> tuple[str, Path | None, Path]:
    prior_action = None
    env_result = None
    observation = None
    if item.get("step") == 2:
        first = results.get("x29-admit-interactive-01", {})
        prior_action = action_from(first)
        observation, env_result = interactive_environment(1, prior_action, spec)
    elif item.get("step") == 3:
        second = results.get("x29-admit-interactive-02", {})
        prior_action = action_from(second)
        observation, env_result = interactive_environment(2, prior_action, spec)
    prompt = request_prompt(item, prior_action, env_result, observation)
    schema_path = FIXTURE / Path(item["schema"]).name
    image_path = REPO / item["image"] if item.get("image") else None
    return prompt, image_path, schema_path


def events_report(path: Path) -> dict:
    parsed = []
    malformed = 0
    for line in path.read_text(errors="replace").splitlines():
        try:
            parsed.append(json.loads(line))
        except ValueError:
            malformed += 1
    non_answer = set()
    usages = []
    sessions = []
    completed = 0
    event_types = []
    recognized = {"thread.started", "turn.started", "turn.completed", "item.started",
                  "item.completed", "turn.failed", "error"}
    for event in parsed:
        event_type = event.get("type")
        if isinstance(event_type, str):
            event_types.append(event_type)
        if event_type == "thread.started" and isinstance(event.get("thread_id"), str):
            sessions.append(event["thread_id"])
        elif event_type == "turn.completed":
            completed += 1
            if isinstance(event.get("usage"), dict):
                usages.append(event["usage"])
        elif event_type in ("item.started", "item.completed"):
            item = event.get("item", {})
            kind = item.get("type") if isinstance(item, dict) else None
            if kind and kind not in ("agent_message", "reasoning"):
                non_answer.add(str(kind))
    quota = any("quota" in json.dumps(event).lower() or "usage limit" in json.dumps(event).lower()
                for event in parsed)
    return {"event_count": len(parsed), "malformed_event_lines": malformed,
            "non_answer_item_types": sorted(non_answer), "turn_completed_count": completed,
            "usage": usages[0] if len(usages) == 1 else None,
            "session_ids": sessions, "event_types": event_types,
            "unexpected_event_types": sorted(set(event_types) - recognized),
            "quota_response_detected": quota}


def schema_valid(response: object, kind: str) -> bool:
    if not isinstance(response, dict):
        return False
    if kind == "interactive":
        return (set(response) == {"action"} and isinstance(response["action"], str)
                and len(response["action"].encode("utf-8")) <= 96)
    return (set(response) == {"answer", "abstain"}
            and isinstance(response["answer"], str) and len(response["answer"]) <= 128
            and isinstance(response["abstain"], bool))


def run_call(item: dict, spec: dict, archive: Path, journal: Path,
             report: dict, revision: str, prior_results: dict[str, dict]) -> dict:
    ident = item["id"]
    prompt, image_path, schema_path = request_material(item, spec, prior_results)
    prompt_bytes = prompt.encode("utf-8")
    image_digest = digest(image_path.read_bytes()) if image_path else None
    input_hash = digest(canonical({"prompt_utf8": prompt, "schema_sha256": digest(schema_path.read_bytes()),
                                   "image_sha256": image_digest}))
    attempt_dir = archive / "calls" / ident
    calls_dir = archive / "calls"
    calls_dir.mkdir(parents=True, exist_ok=True, mode=0o700)
    os.chmod(calls_dir, 0o700)
    attempt_dir.mkdir(mode=0o700, exist_ok=False)
    os.chmod(attempt_dir, 0o700)
    workdir = attempt_dir / "cwd"
    workdir.mkdir(mode=0o700)
    if list(workdir.iterdir()):
        raise RuntimeError("request working directory is not empty")
    write_private(attempt_dir / "prompt.txt", prompt_bytes)
    command = [str(CODEX), "exec", "--model", MODEL, "--sandbox", "read-only", "--ephemeral",
               "--ignore-user-config", "--skip-git-repo-check", "-c", f'model_reasoning_effort="{EFFORT}"',
               "-c", 'web_search="disabled"',
               "--strict-config",
               "--color", "never", "--json", "--output-schema", str(schema_path),
               "--output-last-message", str(attempt_dir / "response.txt")]
    for feature in DISABLED_FEATURES:
        command.extend(["--disable", feature])
    if image_path:
        command.extend(["--image", str(image_path)])
    command.append("-")
    command_report = {"model_selector": MODEL, "reasoning_effort": EFFORT,
                      "sandbox": "read-only", "ephemeral": True,
                      "image_attached": image_path is not None,
                      "disabled_features": list(DISABLED_FEATURES),
                      "schema_sha256": digest(schema_path.read_bytes()),
                      "image_sha256": image_digest}
    append_jsonl(journal, {"event": "attempt_started", "call_id": ident,
                           "at_utc": datetime.now(timezone.utc).isoformat(),
                           "source_revision": revision, "input_sha256": input_hash,
                           "configuration": command_report})
    started = time.monotonic()
    exit_code = 124
    timed_out = False
    with (attempt_dir / "events.jsonl").open("wb") as events, \
            (attempt_dir / "stderr.log").open("wb") as stderr:
        os.chmod(attempt_dir / "events.jsonl", 0o600)
        os.chmod(attempt_dir / "stderr.log", 0o600)
        try:
            completed = subprocess.run(command, cwd=attempt_dir / "cwd", input=prompt_bytes,
                                       stdout=events, stderr=stderr, env=clean_env(),
                                       timeout=120, check=False)
            exit_code = completed.returncode
        except subprocess.TimeoutExpired:
            timed_out = True
    elapsed = round(time.monotonic() - started, 3)
    response_bytes = (attempt_dir / "response.txt").read_bytes() if (attempt_dir / "response.txt").exists() else b""
    if (attempt_dir / "response.txt").exists():
        os.chmod(attempt_dir / "response.txt", 0o600)
    try:
        response = json.loads(response_bytes)
    except (ValueError, UnicodeDecodeError):
        response = None
    ev = events_report(attempt_dir / "events.jsonl")
    valid = schema_valid(response, item["kind"])
    within_bytes = len(response_bytes) <= MAX_BYTES
    accepted = bool(exit_code == 0 and not timed_out and ev["malformed_event_lines"] == 0
                    and ev["turn_completed_count"] == 1 and ev["usage"] is not None
                    and not ev["non_answer_item_types"] and not ev["unexpected_event_types"]
                    and valid and within_bytes)
    status = "accepted" if accepted else "invalid_or_indeterminate"
    result = {"call_id": ident, "kind": item["kind"], "status": status,
              "cli_version": report["cli_version"], "auth_route": report["auth_route"],
              "model_selector": MODEL, "reasoning_effort": EFFORT,
              "model_effort_verification": "explicit CLI request configuration; CLI events do not expose server-selected model telemetry",
              "source_revision": revision, "input_sha256": input_hash,
              "prompt_sha256": digest(prompt_bytes), "schema_sha256": command_report["schema_sha256"],
              "image_sha256": image_digest, "submitted_answer_utf8_bytes": len(response_bytes),
              "submitted_answer_within_limit": within_bytes,
              "response": response, "response_schema_valid": valid,
              "exit_code": exit_code, "timed_out": timed_out, "elapsed_seconds": elapsed,
              "events": ev, "configuration": command_report}
    write_private(attempt_dir / "result.json", canonical(result))
    append_jsonl(journal, {"event": "attempt_finished", "call_id": ident,
                           "at_utc": datetime.now(timezone.utc).isoformat(),
                           "status": status, "receipt_sha256": digest(canonical(result))})
    return result


def reserve(args: argparse.Namespace) -> None:
    spec = study_data()
    archive = args.archive.resolve()
    archive.mkdir(parents=True, exist_ok=True, mode=0o700)
    os.chmod(archive, 0o700)
    lock_path = archive / ".admission.lock"
    lock_fd = os.open(lock_path, os.O_WRONLY | os.O_CREAT, 0o600)
    try:
        fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError as exc:
        os.close(lock_fd)
        raise RuntimeError("another admission process holds the archive lock") from exc
    journal = archive / "reservations.jsonl"
    rows = read_journal(journal)
    reserved = {row.get("call_id") for row in rows if row.get("event") == "reserved"}
    started = {row.get("call_id") for row in rows if row.get("event") == "attempt_started"}
    if rows and {row.get("study") for row in rows if row.get("study")} not in ({"X-29 hosted route admission"}, set()):
        raise RuntimeError("archive journal belongs to a different study")
    revision = source_revision()
    spec_hash = digest(STUDY.read_bytes())
    for item in spec["requests"]:
        ident = item["id"]
        if ident in reserved:
            continue
        append_jsonl(journal, {"event": "reserved", "study": spec["study"],
                               "call_id": ident, "kind": item["kind"],
                               "at_utc": datetime.now(timezone.utc).isoformat(),
                               "source_revision": revision, "spec_sha256": spec_hash,
                               "billing_route": "included ChatGPT subscription; API-key billing prohibited",
                               "attempt_already_started": ident in started})
    print(json.dumps({"archive": str(archive), "reserved_call_ids": [x["id"] for x in spec["requests"]],
                      "attempted_call_ids": sorted(started), "source_revision": revision}, indent=2))
    os.close(lock_fd)


def run(args: argparse.Namespace) -> None:
    spec = study_data()
    report = preflight()
    archive = args.archive.resolve()
    lock_fd = acquire_dispatch_lock()
    journal = archive / "reservations.jsonl"
    rows = read_journal(journal)
    reserved = {row.get("call_id") for row in rows if row.get("event") == "reserved"}
    started = {row.get("call_id") for row in rows if row.get("event") == "attempt_started"}
    if reserved != {item["id"] for item in spec["requests"]}:
        raise RuntimeError("all seven frozen calls must be reserved before execution")
    revision = source_revision()
    prior_quota = any(
        (archive / "calls" / item["id"] / "events.jsonl").exists()
        and events_report(archive / "calls" / item["id"] / "events.jsonl").get("quota_response_detected")
        for item in spec["requests"]
    )
    if prior_quota and not args.subscription_window_available:
        raise RuntimeError("prior quota response detected; resume only after the same subscription window is available, then pass --subscription-window-available")
    write_private(archive / "provider-model-report.json", canonical(report))
    runs = {}
    for item in spec["requests"]:
        result_path = archive / "calls" / item["id"] / "result.json"
        if result_path.exists():
            try:
                runs[item["id"]] = json.loads(result_path.read_text())
            except ValueError as exc:
                raise RuntimeError(f"saved result is invalid JSON for {item['id']}") from exc
    attempted_this_run = []
    for item in spec["requests"]:
        ident = item["id"]
        if ident in started:
            continue
        runs[ident] = run_call(item, spec, archive, journal, report, revision, runs)
        attempted_this_run.append(ident)
        if runs[ident]["events"].get("quota_response_detected"):
            # A quota response ends the block. The journal keeps all remaining
            # reservations, and a later invocation will only attempt those IDs.
            break
    write_private(archive / "provider-model-report.json", canonical(report))
    summary = {"study": spec["study"], "source_revision": revision,
               "provider_model_report": report, "calls_attempted_this_run": attempted_this_run,
               "accepted_count": sum(r["status"] == "accepted" for r in runs.values()),
               "invalid_or_indeterminate_count": sum(r["status"] != "accepted" for r in runs.values()),
               "reserved_not_started": sorted(reserved - started - set(attempted_this_run)),
               "calls": list(runs.values())}
    write_private(archive / "summary-latest.json", canonical(summary))
    print(json.dumps(summary, indent=2))
    os.close(lock_fd)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    for name, fn in (("reserve", reserve), ("run", run)):
        child = sub.add_parser(name)
        child.add_argument("--archive", type=Path, default=ARCHIVE_ROOT / "public-h3-dev-v1")
        if name == "run":
            child.add_argument("--subscription-window-available", action="store_true",
                               help="confirm the same included subscription window is available after a recorded quota response")
        child.set_defaults(fn=fn)
    args = parser.parse_args()
    args.fn(args)


if __name__ == "__main__":
    main()
