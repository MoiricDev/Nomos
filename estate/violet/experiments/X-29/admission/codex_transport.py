"""Shared pinned Codex CLI transport and private receipt utilities."""

from __future__ import annotations

from datetime import datetime, timezone
from hashlib import sha256
import fcntl
import json
import os
from pathlib import Path
import re
import subprocess


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
CODEX = Path("/home/kmosoti/.local/bin/codex")
EXPECTED_VERSION = "codex-cli 0.167.1"
MODEL = "gpt-6-luna"
EFFORT = "low"
ARCHIVE_ROOT = Path("/data/violet/x29-runs/admission")
DISPATCH_LOCK = ARCHIVE_ROOT / ".subscription-dispatch.lock"
DISABLED_FEATURES = (
    "apps", "browser_use", "browser_use_external", "browser_use_full_cdp_access",
    "computer_use", "shell_tool", "view_image", "image_generation", "skill_search",
    "enable_mcp_apps", "mcp_2026_07_28", "standalone_web_search",
    "search_tool", "tool_search", "tool_search_always_defer_mcp_tools", "tool_suggest",
    "code_mode",
    "code_mode_only", "code_mode_tool_search", "multi_agent", "multi_agent_v2",
    "multi_agent_v2_dynamic_tools", "apps_early_resource_discovery", "plugins",
    "remote_plugin", "plugin_discovery_prefetch", "skill_mcp_dependency_install",
)


def digest(data: bytes) -> str:
    return sha256(data).hexdigest()


def canonical(value: object) -> bytes:
    return (json.dumps(value, sort_keys=True, separators=(",", ":"),
                       ensure_ascii=False) + "\n").encode("utf-8")


def write_private(path: Path, data: bytes) -> None:
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    try:
        os.write(fd, data)
        os.fsync(fd)
    finally:
        os.close(fd)


def append_jsonl(path: Path, row: dict) -> None:
    payload = canonical(row)
    fd = os.open(path, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
    try:
        os.write(fd, payload)
        os.fsync(fd)
    finally:
        os.close(fd)


def clean_env() -> dict[str, str]:
    env = {key: os.environ[key] for key in ("PATH", "HOME", "CODEX_HOME", "LANG", "LC_ALL", "TERM")
           if key in os.environ}
    env.setdefault("PATH", "/home/kmosoti/.local/bin:/usr/bin:/bin")
    env.setdefault("HOME", "/home/kmosoti")
    return env


def source_revision() -> str:
    result = subprocess.run(
        ["jj", "log", "--no-graph", "-r", "@-", "-T", "commit_id"], cwd=REPO,
        text=True, capture_output=True, check=True,
    )
    value = result.stdout.strip()
    if not re.fullmatch(r"[0-9a-f]{40,64}", value):
        raise RuntimeError("could not identify immutable source commit")
    return value


def preflight(model: str = MODEL, effort: str = EFFORT) -> dict:
    if (model, effort) not in {(MODEL, EFFORT), ("gpt-6.2-astra", "high")}:
        raise RuntimeError(f"model/effort is not authorized by the active X-29 subscription plans: {model}/{effort}")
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
    feature_cmd = [str(CODEX), "features", "list", "-c", 'web_search="disabled"']
    for feature in DISABLED_FEATURES:
        feature_cmd.extend(["--disable", feature])
    feature_run = subprocess.run(feature_cmd, env=clean_env(), text=True,
                                 capture_output=True, check=True, timeout=10)
    states = {}
    for line in feature_run.stdout.splitlines():
        columns = line.split()
        if len(columns) >= 2 and columns[0] not in {"Feature", "FEATURE"} and columns[-1] in {"true", "false"}:
            states[columns[0]] = columns[-1] == "true"
    required_disabled = {"apps", "browser_use", "browser_use_external", "browser_use_full_cdp_access",
                         "computer_use", "shell_tool", "web_search_request", "web_search_cached",
                         "standalone_web_search", "search_tool", "tool_search", "code_mode"}
    if any(states.get(name) is not False for name in required_disabled):
        raise RuntimeError("Codex CLI effective feature state did not disable all required tools")
    return {"cli_version": version, "auth_route": "ChatGPT sign-in",
            "auth_status": "Logged in using ChatGPT", "api_key_environment": "absent",
            "model_selector": model, "reasoning_effort": effort,
            "model_effort_source": "explicit Codex CLI model flag and model_reasoning_effort request configuration",
            "sandbox": "read-only", "ephemeral": True,
            "web_search_mode": "disabled (explicit top-level Codex config override)",
            "disabled_features": list(DISABLED_FEATURES),
            "effective_feature_states": {name: states.get(name) for name in sorted(required_disabled)},
            "effective_features_sha256": digest(feature_run.stdout.encode("utf-8"))}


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
    web_search_started = 0
    web_search_completed = 0
    web_search_results = 0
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
            if kind == "web_search":
                if event_type == "item.started":
                    web_search_started += 1
                else:
                    web_search_completed += 1
                    results = item.get("results", []) if isinstance(item, dict) else []
                    if isinstance(results, list):
                        web_search_results += len(results)
    quota = any("quota" in json.dumps(event).lower() or "usage limit" in json.dumps(event).lower()
                for event in parsed)
    return {"event_count": len(parsed), "malformed_event_lines": malformed,
            "non_answer_item_types": sorted(non_answer), "turn_completed_count": completed,
            "usage": usages[0] if len(usages) == 1 else None,
            "session_ids": sessions, "event_types": event_types,
            "unexpected_event_types": sorted(set(event_types) - recognized),
            "quota_response_detected": quota,
            "web_search_started_count": web_search_started,
            "web_search_completed_count": web_search_completed,
            "web_search_result_count": web_search_results}


def acquire_dispatch_lock() -> int:
    DISPATCH_LOCK.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    fd = os.open(DISPATCH_LOCK, os.O_WRONLY | os.O_CREAT, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError as exc:
        os.close(fd)
        raise RuntimeError("another native admission block holds the subscription dispatcher") from exc
    return fd
