#!/usr/bin/env python3
"""Run source-bound, static native Luna comparison manifests once per ID.

The manifest contains no grading labels. Each attempted ID is durably marked
before launch and is never retried. Prompts, raw responses, events and receipts
are written only to the private run archive.
"""

from __future__ import annotations

import argparse
from collections import Counter
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import subprocess
import time

import codex_transport as common


def unique_pairs(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def read_jsonl(path: Path) -> list[dict]:
    records = []
    for number, line in enumerate(path.read_bytes().splitlines(), 1):
        try:
            record = json.loads(line, object_pairs_hook=unique_pairs)
        except (ValueError, UnicodeDecodeError) as exc:
            raise RuntimeError(f"invalid projection JSON on line {number}") from exc
        if not isinstance(record, dict):
            raise RuntimeError(f"projection line {number} is not an object")
        records.append(record)
    return records


def load_material(manifest_path: Path) -> tuple[dict, list[dict]]:
    manifest_bytes = manifest_path.read_bytes()
    manifest = json.loads(manifest_bytes, object_pairs_hook=unique_pairs)
    if not isinstance(manifest, dict) or manifest.get("revision") != 1:
        raise RuntimeError("unsupported manifest structure")
    if ((manifest.get("model"), manifest.get("reasoning_effort")) not in {
            (common.MODEL, common.EFFORT), ("gpt-6.2-astra", "high")}
            or manifest.get("cli_version") != common.EXPECTED_VERSION):
        raise RuntimeError("manifest model, effort or CLI pin differs from authorization")
    projection_path = Path(manifest["projection_path"]).resolve(strict=True)
    if common.digest(projection_path.read_bytes()) != manifest.get("projection_sha256"):
        raise RuntimeError("projection digest differs from the frozen manifest")
    rows = read_jsonl(projection_path)
    rows_by_id = {}
    for row in rows:
        ident = row.get("id")
        if not isinstance(ident, str) or not ident or ident in rows_by_id:
            raise RuntimeError("projection has missing or duplicate opaque IDs")
        rows_by_id[ident] = row
    calls = manifest.get("calls")
    if (not isinstance(calls, list) or not calls or len(calls) != len(rows)
            or len(calls) != manifest.get("call_count")):
        raise RuntimeError("manifest call list does not cover the exact projection")
    if manifest.get("input_kind") == "verbatim_prompt":
        identity_path = Path(manifest["identity_path"]).resolve(strict=True)
        identity_bytes = identity_path.read_bytes()
        if common.digest(identity_bytes) != manifest.get("identity_sha256"):
            raise RuntimeError("H1 source identity differs from its frozen digest")
        identity = json.loads(identity_bytes, object_pairs_hook=unique_pairs)
        if identity.get("source_revision") != manifest.get("source_revision"):
            raise RuntimeError("H1 source revision does not match its frozen identity")
    call_ids = set()
    input_ids = set()
    materialized = []
    for call in calls:
        if not isinstance(call, dict):
            raise RuntimeError("call entry is not an object")
        call_id, input_id = call.get("call_id"), call.get("input_id")
        if (not isinstance(call_id, str) or not call_id or call_id in call_ids
                or not isinstance(input_id, str) or input_id not in rows_by_id or input_id in input_ids):
            raise RuntimeError("manifest call IDs or projection joins are invalid")
        call_ids.add(call_id)
        input_ids.add(input_id)
        row = rows_by_id[input_id]
        kind = manifest.get("input_kind")
        if kind == "cladder_fields":
            if set(row) != {"id", "background", "given_info", "question"}:
                raise RuntimeError("CLadder projection contains unexpected or missing fields")
            fields = (row["background"], row["given_info"], row["question"])
            if not all(isinstance(value, str) for value in fields):
                raise RuntimeError("CLadder visible fields must be strings")
            prompt = manifest["instruction"] + "\n\n" + "\n\n".join(fields)
            image_path = None
        elif kind in {"vltl_lifted", "vltl_composite", "vltl_composite_v2", "cleanup_transfer",
                      "cleanup_arbitration_propose", "cleanup_arbitration_review", "cleanup_compiled"}:
            prefix = kind.replace("_", "-")
            if (set(row) != {"id", "prompt"} or not isinstance(row["prompt"], str)
                    or len(input_id) != 24 or any(c not in "0123456789abcdef" for c in input_id)
                    or call_id != f"{prefix}-{input_id}" or call.get("image_sha256") is not None):
                raise RuntimeError("VLTL projection contains an unexpected input")
            prompt = row["prompt"]
            image_path = None
        elif kind in {"x31_transfer", "x32_transfer", "x32_claim_sources"}:
            if (set(row) != {"id", "source_id", "prompt"}
                    or not isinstance(row.get("source_id"), str)
                    or not isinstance(row.get("prompt"), str)
                    or not call_id.isascii() or not call_id.replace("-", "").isalnum()):
                raise RuntimeError("transfer projection contains an invalid identity or unexpected fields")
            prompt = row["prompt"]
            image_path = None
        elif kind == "verbatim_prompt":
            expected_keys = {"id", "dataset", "prompt"}
            if "image_path" in row:
                expected_keys |= {"image_path", "image_sha256"}
            if set(row) != expected_keys or not isinstance(row.get("prompt"), str):
                raise RuntimeError("verbatim projection row has unexpected or missing fields")
            prompt = row["prompt"]
            image_path = Path(row["image_path"]).resolve(strict=True) if "image_path" in row else None
            if image_path is not None:
                if not str(image_path).startswith("/data/violet/x29-runs/h1/dev-r1/images/"):
                    raise RuntimeError("H1 image is outside the frozen public development image directory")
                if common.digest(image_path.read_bytes()) != row["image_sha256"]:
                    raise RuntimeError("H1 raw image differs from its frozen manifest digest")
                if row["image_sha256"] != call.get("image_sha256"):
                    raise RuntimeError("manifest image digest does not match projection image digest")
        else:
            raise RuntimeError(f"unsupported input kind {kind!r}")
        prompt_bytes = prompt.encode("utf-8")
        if not prompt_bytes or len(prompt_bytes) > manifest["request_byte_limit"]:
            raise RuntimeError(f"prompt missing or exceeds registered cap: {call_id}")
        prompt_hash = common.digest(prompt_bytes)
        if prompt_hash != call.get("prompt_sha256"):
            raise RuntimeError(f"exact prompt digest differs from manifest: {call_id}")
        materialized.append({"call_id": call_id, "input_id": input_id,
                             "prompt": prompt, "prompt_sha256": prompt_hash,
                             "image_path": image_path,
                             "image_sha256": call.get("image_sha256"),
                             "projection_row_sha256": common.digest(common.canonical(row))})
    if input_ids != set(rows_by_id):
        raise RuntimeError("manifest omits projection rows")
    if manifest.get("input_kind") == "vltl_lifted" and (
            manifest.get("study"), manifest.get("lane"), len(calls), manifest["model"],
            manifest["reasoning_effort"], manifest.get("request_byte_limit"),
            manifest.get("response_byte_limit"), manifest.get("call_deadline_seconds")) != (
                "X-13", "warehouse-lifted", 8, common.MODEL, common.EFFORT, 4_096, 4_096, 90):
        raise RuntimeError("lifted VLTL requires its eight registered Luna Low calls and fixed budget")
    if manifest.get("input_kind") == "vltl_composite" and (
            manifest.get("study"), manifest.get("lane"), len(calls), manifest["model"],
            manifest["reasoning_effort"], manifest.get("request_byte_limit"),
            manifest.get("response_byte_limit"), manifest.get("call_deadline_seconds")) != (
                "X-13", "warehouse-composition", 16, common.MODEL, common.EFFORT, 12_288, 4_096, 90):
        raise RuntimeError("composed VLTL requires its sixteen registered Luna Low calls and fixed budget")
    if manifest.get("input_kind") == "vltl_composite_v2" and (
            manifest.get("study"), manifest.get("lane"), len(calls), manifest["model"],
            manifest["reasoning_effort"], manifest.get("request_byte_limit"),
            manifest.get("response_byte_limit"), manifest.get("call_deadline_seconds")) != (
                "X-13", "warehouse-composition-v2", 48, common.MODEL, common.EFFORT, 12_288, 4_096, 90):
        raise RuntimeError("fresh composed VLTL requires its 48 registered Luna Low calls and fixed budget")
    if manifest.get("input_kind") == "cleanup_transfer" and (
            manifest.get("study"), manifest.get("lane"), len(calls), manifest["model"],
            manifest["reasoning_effort"], manifest.get("request_byte_limit"),
            manifest.get("response_byte_limit"), manifest.get("call_deadline_seconds")) != (
                "X-13", "cleanup-transfer", 48, common.MODEL, common.EFFORT, 4_096, 4_096, 90):
        raise RuntimeError("CleanUp transfer requires its 48 registered Luna Low calls and fixed budget")
    if manifest.get("input_kind") == "cleanup_compiled" and (
            manifest.get("study"), manifest.get("lane"), len(calls), manifest["model"],
            manifest["reasoning_effort"], manifest.get("request_byte_limit"),
            manifest.get("response_byte_limit"), manifest.get("call_deadline_seconds")) != (
                "X-13", "cleanup-compiled", 48, common.MODEL, common.EFFORT, 4096, 4096, 90):
        raise RuntimeError("Compiled CleanUp requires its 48 registered Luna Low calls and fixed budget")
    kind = manifest.get("input_kind")
    if kind in {"cleanup_arbitration_propose", "cleanup_arbitration_review"}:
        count_valid = (len(calls) == 24 if kind.endswith("_propose")
                       else 2 <= len(calls) <= 48 and len(calls) % 2 == 0)
        if not count_valid or (
            manifest.get("study"), manifest.get("lane"), manifest["model"], manifest["reasoning_effort"],
            manifest.get("request_byte_limit"), manifest.get("response_byte_limit"), manifest.get("call_deadline_seconds")
        ) != ("X-13", kind.replace("_", "-"), common.MODEL, common.EFFORT, 4096, 4096, 90):
            raise RuntimeError("CleanUp arbitration exceeds its registered call or transport bounds")
    if manifest.get("input_kind") == "x31_transfer":
        counts = Counter(row["source_id"] for row in rows)
        if manifest.get("study") != "X-31" or sorted(counts.values()) != [8, 8, 8]:
            raise RuntimeError("X-31 requires eight transfer calls per source in a three-film panel")
    if manifest.get("input_kind") == "x32_transfer":
        expected = dict.fromkeys(("094y1Z2wpJg", "v3y8AIEX_dU", "spUNpyF58BY"), 8)
        if (manifest.get("study"), manifest.get("lane"), manifest.get("model"), manifest.get("reasoning_effort")) != (
                "X-32", "video", common.MODEL, common.EFFORT
        ) or Counter(row["source_id"] for row in rows) != expected:
            raise RuntimeError("X-32 requires the 24 registered Luna low video transfer requests")
    if kind == "x32_claim_sources":
        expected = {"094y1Z2wpJg": 12, "v3y8AIEX_dU": 16, "spUNpyF58BY": 32}
        if (
            manifest.get("study"), manifest.get("lane"), len(calls), manifest["model"],
            manifest["reasoning_effort"], manifest.get("request_byte_limit"),
            manifest.get("response_byte_limit"), manifest.get("call_deadline_seconds"),
        ) != ("X-32", "claim-sources", 60, common.MODEL, common.EFFORT, 8192, 4096, 90) or (
            Counter(row["source_id"] for row in rows) != expected
            or any(call.get("image_sha256") is not None for call in calls)
        ):
            raise RuntimeError("X-32 claim-source replay requires its 60 registered text prompts")
    if manifest.get("input_kind") == "verbatim_prompt":
        counts = {dataset: sum(row.get("dataset") == dataset for row in rows)
                  for dataset in ("conceptarc", "cogs", "cogent_raw_image")}
        if counts != {"conceptarc": 4, "cogs": 4, "cogent_raw_image": 8}:
            raise RuntimeError(f"H1 public development cell counts changed: {counts}")
    return manifest, materialized


def journal_rows(path: Path) -> list[dict]:
    if not path.exists():
        return []
    rows = []
    for number, line in enumerate(path.read_text().splitlines(), 1):
        try:
            row = json.loads(line, object_pairs_hook=unique_pairs)
        except ValueError as exc:
            raise RuntimeError(f"invalid reservation journal at line {number}") from exc
        if not isinstance(row, dict):
            raise RuntimeError(f"reservation journal line {number} is not an object")
        rows.append(row)
    return rows


def load_addendum(path: Path, manifest: dict, manifest_hash: str) -> tuple[dict, str]:
    raw = path.resolve(strict=True).read_bytes()
    addendum = json.loads(raw, object_pairs_hook=unique_pairs)
    if (not isinstance(addendum, dict)
            or addendum.get("base_manifest_sha256") != manifest_hash
            or addendum.get("study") != manifest.get("study")):
        raise RuntimeError("protocol addendum does not bind this call manifest")
    scorer_path = Path(addendum["scorer_path"]).resolve(strict=True)
    if common.digest(scorer_path.read_bytes()) != addendum.get("scorer_sha256"):
        raise RuntimeError("scorer protocol differs from its frozen digest")
    spec = addendum.get("scoring_specification", {})
    if (manifest.get("lane") == "H1"
            and (spec.get("input_sha256") != manifest.get("projection_sha256")
                 or spec.get("scope") != "16 public development rows; not confirmation")):
        raise RuntimeError("H1 score contract does not bind the frozen 16-row public panel")
    if (manifest.get("input_kind") in {"x32_transfer", "x32_claim_sources"}
            and spec.get("input_sha256") != manifest.get("projection_sha256")):
        raise RuntimeError("X-32 score contract does not bind the frozen projection")
    if (manifest.get("input_kind") in {"vltl_lifted", "vltl_composite", "vltl_composite_v2", "cleanup_transfer",
                                      "cleanup_arbitration_propose", "cleanup_arbitration_review", "cleanup_compiled"}
            and spec.get("input_sha256") != manifest.get("projection_sha256")):
        raise RuntimeError("VLTL score contract does not bind the common projection")
    return addendum, common.digest(raw)


def private_dir(path: Path) -> None:
    path.mkdir(parents=True, exist_ok=True, mode=0o700)
    os.chmod(path, 0o700)


def reserve(args: argparse.Namespace) -> None:
    manifest_path = args.manifest.resolve(strict=True)
    manifest, calls = load_material(manifest_path)
    archive = args.archive.resolve()
    private_dir(archive)
    private_dir(archive / "calls")
    lock_path = archive / ".manifest-reserve.lock"
    fd = os.open(lock_path, os.O_WRONLY | os.O_CREAT, 0o600)
    try:
        import fcntl
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError as exc:
        os.close(fd)
        raise RuntimeError("manifest reservation is already running") from exc
    journal = archive / "reservations.jsonl"
    rows = journal_rows(journal)
    manifest_hash = common.digest(manifest_path.read_bytes())
    old_hashes = {row.get("manifest_sha256") for row in rows if row.get("event") == "reserved"}
    if old_hashes and old_hashes != {manifest_hash}:
        raise RuntimeError("archive is bound to a different manifest")
    reserved = {row.get("call_id") for row in rows if row.get("event") == "reserved"}
    for call in calls:
        if call["call_id"] in reserved:
            continue
        common.append_jsonl(journal, {"event": "reserved", "study": manifest["study"],
                                      "call_id": call["call_id"], "input_id": call["input_id"],
                                      "manifest_sha256": manifest_hash,
                                      "projection_sha256": manifest["projection_sha256"],
                                      "prompt_sha256": call["prompt_sha256"],
                                      "image_sha256": call["image_sha256"],
                                      "source_revision": manifest["source_revision"],
                                      "authorized_route": "included ChatGPT subscription only; no API-key billing",
                                      "at_utc": datetime.now(timezone.utc).isoformat()})
    common.write_private(archive / "manifest-copy.json", manifest_path.read_bytes())
    print(json.dumps({"study": manifest["study"], "manifest_sha256": manifest_hash,
                      "projection_sha256": manifest["projection_sha256"],
                      "reserved_calls": len(calls), "call_ids": [c["call_id"] for c in calls],
                      "archive": str(archive)}, indent=2))
    os.close(fd)


def run_one(manifest: dict, call: dict, archive: Path, journal: Path,
            provider_report: dict, runner_revision: str,
            protocol_addendum: dict | None, addendum_hash: str | None) -> dict:
    ident = call["call_id"]
    call_dir = archive / "calls" / ident
    call_dir.mkdir(mode=0o700, exist_ok=False)
    os.chmod(call_dir, 0o700)
    work = call_dir / "cwd"
    work.mkdir(mode=0o700)
    if list(work.iterdir()):
        raise RuntimeError("fresh model working directory is not empty")
    prompt_bytes = call["prompt"].encode("utf-8")
    common.write_private(call_dir / "prompt.txt", prompt_bytes)
    response_path = call_dir / "response.txt"
    command = [str(common.CODEX), "exec", "--model", manifest["model"],
               "--sandbox", "read-only", "--ephemeral", "--ignore-user-config",
               "--skip-git-repo-check", "-c", f'model_reasoning_effort="{manifest["reasoning_effort"]}"',
               "-c", 'web_search="disabled"',
               "--strict-config", "--color", "never", "--json",
               "--output-last-message", str(response_path)]
    for feature in common.DISABLED_FEATURES:
        command.extend(["--disable", feature])
    if call["image_path"] is not None:
        command.extend(["--image", str(call["image_path"])])
    command.append("-")
    config = {"model_selector": manifest["model"], "reasoning_effort": manifest["reasoning_effort"],
              "web_search_mode": "disabled (explicit top-level CLI config override)",
              "input_id_host_only": True, "read_only": True, "ephemeral": True,
              "image_attached": call["image_path"] is not None,
              "disabled_features": list(common.DISABLED_FEATURES),
              "request_byte_limit": manifest["request_byte_limit"],
              "response_byte_limit": manifest["response_byte_limit"]}
    if addendum_hash:
        config["protocol_addendum_sha256"] = addendum_hash
    common.append_jsonl(journal, {"event": "attempt_started", "call_id": ident,
                                  "input_id": call["input_id"],
                                  "at_utc": datetime.now(timezone.utc).isoformat(),
                                  "runner_revision": runner_revision,
                                  "manifest_sha256": common.digest((archive / "manifest-copy.json").read_bytes()),
                                  "projection_sha256": manifest["projection_sha256"],
                                  "prompt_sha256": call["prompt_sha256"],
                                  "image_sha256": call["image_sha256"], "configuration": config})
    started = time.monotonic()
    exit_code = 124
    timed_out = False
    with (call_dir / "events.jsonl").open("wb") as events, \
            (call_dir / "stderr.log").open("wb") as stderr:
        os.chmod(call_dir / "events.jsonl", 0o600)
        os.chmod(call_dir / "stderr.log", 0o600)
        try:
            result = subprocess.run(command, cwd=work, input=prompt_bytes,
                                   stdout=events, stderr=stderr, env=common.clean_env(),
                                   timeout=manifest["call_deadline_seconds"], check=False)
            exit_code = result.returncode
        except subprocess.TimeoutExpired:
            timed_out = True
    elapsed = round(time.monotonic() - started, 3)
    raw = response_path.read_bytes() if response_path.exists() else b""
    if response_path.exists():
        os.chmod(response_path, 0o600)
    events = common.events_report(call_dir / "events.jsonl")
    try:
        event_objects = [json.loads(line) for line in (call_dir / "events.jsonl").read_text().splitlines()]
    except ValueError:
        event_objects = []
    final_messages = [event.get("item", {}).get("text") for event in event_objects
                      if event.get("type") == "item.completed"
                      and event.get("item", {}).get("type") == "agent_message"]
    text_matches_event = (len(final_messages) == 1
                          and isinstance(final_messages[0], str)
                          and final_messages[0].encode("utf-8") == raw)
    within = len(raw) <= manifest["response_byte_limit"]
    delivered = bool(exit_code == 0 and not timed_out and within
                     and events["malformed_event_lines"] == 0
                     and events["turn_completed_count"] == 1 and events["usage"] is not None
                     and len(events["session_ids"]) == 1
                     and not events["non_answer_item_types"]
                     and not events["unexpected_event_types"]
                     and text_matches_event)
    status = "delivered" if delivered else "invalid_or_indeterminate"
    response_text = raw.decode("utf-8", errors="replace")
    if manifest.get("answer_parser") == "strip, lowercase, accept exact yes/no only; preserve raw text":
        parsed_answer = response_text.strip().lower()
        answer_valid = parsed_answer in ("yes", "no")
    else:
        parsed_answer = None
        answer_valid = None
    receipt = {"call_id": ident, "input_id": call["input_id"], "study": manifest["study"],
               "status": status, "delivered_raw_text": response_text,
               "parsed_answer": parsed_answer if answer_valid else None,
               "answer_format_valid": answer_valid,
               "cli_version": provider_report["cli_version"], "auth_route": provider_report["auth_route"],
               "model_selector": manifest["model"], "reasoning_effort": manifest["reasoning_effort"],
               "source_revision": manifest["source_revision"], "runner_revision": runner_revision,
               "manifest_sha256": common.digest((archive / "manifest-copy.json").read_bytes()),
               "protocol_addendum_sha256": addendum_hash,
               "scorer_sha256": protocol_addendum.get("scorer_sha256") if protocol_addendum else None,
               "projection_sha256": manifest["projection_sha256"],
               "input_sha256": call["projection_row_sha256"],
               "prompt_sha256": call["prompt_sha256"], "image_sha256": call["image_sha256"],
               "response_sha256": common.digest(raw), "response_bytes": len(raw),
               "response_within_limit": within, "raw_output_matches_event": text_matches_event,
               "exit_code": exit_code, "timed_out": timed_out, "elapsed_seconds": elapsed,
               "usage": events["usage"], "events": events, "configuration": config}
    common.write_private(call_dir / "result.json", common.canonical(receipt))
    common.append_jsonl(journal, {"event": "attempt_finished", "call_id": ident,
                                  "at_utc": datetime.now(timezone.utc).isoformat(),
                                  "status": status, "response_sha256": receipt["response_sha256"],
                                  "receipt_sha256": common.digest(common.canonical(receipt))})
    return receipt


def run(args: argparse.Namespace) -> None:
    manifest_path = args.manifest.resolve(strict=True)
    manifest, calls = load_material(manifest_path)
    provider_report = common.preflight(manifest["model"], manifest["reasoning_effort"])
    archive = args.archive.resolve()
    journal = archive / "reservations.jsonl"
    rows = journal_rows(journal)
    manifest_hash = common.digest(manifest_path.read_bytes())
    reserved = {row.get("call_id") for row in rows if row.get("event") == "reserved"}
    started_ids = {row.get("call_id") for row in rows if row.get("event") == "attempt_started"}
    expected = {call["call_id"] for call in calls}
    if reserved != expected or any(row.get("manifest_sha256") != manifest_hash
                                   for row in rows if row.get("event") == "reserved"):
        raise RuntimeError("exact manifest call list must be reserved before any model request")
    addendum = None
    addendum_hash = None
    if args.protocol_addendum:
        addendum, addendum_hash = load_addendum(args.protocol_addendum, manifest, manifest_hash)
    if manifest.get("lane") == "H1" and addendum is None:
        raise RuntimeError("H1 hosted calls require the separately frozen scorer addendum")
    if addendum is None and manifest.get("input_kind") in {
        "x32_transfer", "x32_claim_sources", "vltl_lifted", "vltl_composite", "vltl_composite_v2", "cleanup_transfer",
        "cleanup_arbitration_propose", "cleanup_arbitration_review", "cleanup_compiled",
    }:
        raise RuntimeError("the hosted calls require the separately frozen scorer addendum")
    lock_fd = common.acquire_dispatch_lock()
    runner_revision = common.source_revision()
    if subprocess.run(["jj", "diff", "--summary"], cwd=common.REPO,
                      text=True, capture_output=True, check=True).stdout.strip():
        os.close(lock_fd)
        raise RuntimeError("pin the runner and manifest before dispatch")
    prior_quota = any(
        (archive / "calls" / call["call_id"] / "events.jsonl").exists()
        and common.events_report(archive / "calls" / call["call_id"] / "events.jsonl").get("quota_response_detected")
        for call in calls
    )
    if prior_quota and not args.subscription_window_available:
        os.close(lock_fd)
        raise RuntimeError("quota response found; wait for the same subscription window and pass --subscription-window-available")
    if addendum is not None:
        prior_bindings = [row for row in rows if row.get("event") == "protocol_addendum"]
        if any(row.get("addendum_sha256") != addendum_hash for row in prior_bindings):
            os.close(lock_fd)
            raise RuntimeError("archive already has a different pre-output protocol addendum")
        if not prior_bindings:
            if started_ids:
                os.close(lock_fd)
                raise RuntimeError("cannot bind scoring after a call has started")
            common.write_private(archive / "protocol-addendum.json", args.protocol_addendum.resolve().read_bytes())
            common.append_jsonl(journal, {"event": "protocol_addendum", "study": manifest["study"],
                                          "manifest_sha256": manifest_hash,
                                          "addendum_sha256": addendum_hash,
                                          "scorer_sha256": addendum["scorer_sha256"],
                                          "source_revision": manifest["source_revision"],
                                          "call_ids": [call["call_id"] for call in calls],
                                          "at_utc": datetime.now(timezone.utc).isoformat(),
                                          "attempts_started_before_binding": 0})
    common.write_private(archive / "provider-model-report.json", common.canonical(provider_report))
    receipts = {}
    for call in calls:
        result_path = archive / "calls" / call["call_id"] / "result.json"
        if result_path.exists():
            receipts[call["call_id"]] = json.loads(result_path.read_text())
    attempted = []
    for call in calls:
        if call["call_id"] in started_ids:
            continue
        receipt = run_one(manifest, call, archive, journal, provider_report,
                          runner_revision, addendum, addendum_hash)
        receipts[call["call_id"]] = receipt
        attempted.append(call["call_id"])
        if receipt["events"].get("quota_response_detected"):
            break
    summary = {"study": manifest["study"], "manifest_sha256": manifest_hash,
               "protocol_addendum_sha256": addendum_hash,
               "scorer_sha256": addendum.get("scorer_sha256") if addendum else None,
               "source_revision": manifest["source_revision"], "runner_revision": runner_revision,
               "provider_model_report": provider_report, "attempted_this_run": attempted,
               "delivered_count": sum(r["status"] == "delivered" for r in receipts.values()),
               "invalid_or_indeterminate_count": sum(r["status"] != "delivered" for r in receipts.values()),
               "reserved_not_started": sorted(expected - started_ids - set(attempted)),
               "receipts": list(receipts.values())}
    common.write_private(archive / "summary-latest.json", common.canonical(summary))
    print(json.dumps(summary, indent=2))
    os.close(lock_fd)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    for name, function in (("reserve", reserve), ("run", run)):
        child = sub.add_parser(name)
        child.add_argument("manifest", type=Path)
        child.add_argument("--archive", type=Path, required=True)
        if name == "run":
            child.add_argument("--protocol-addendum", type=Path,
                               help="pre-frozen scoring or evaluator identity bound to this manifest")
            child.add_argument("--subscription-window-available", action="store_true",
                               help="confirm same included subscription window after a quota response")
        child.set_defaults(function=function)
    args = parser.parse_args()
    args.function(args)


if __name__ == "__main__":
    main()
