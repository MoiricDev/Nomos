"""Bind and read the isolated Luna low comparison for X-32 video transfer."""

import argparse
from collections import Counter
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
import json
import os
from pathlib import Path
import re

from host import STORAGE


SOURCES = ("094y1Z2wpJg", "v3y8AIEX_dU", "spUNpyF58BY")
CASE_DIR = "evidence/comparison"
CASE_ID = re.compile(r"[A-Za-z0-9_.-]{1,100}\Z")


def digest(data):
    return sha256(data).hexdigest()


def load(path):
    return STORAGE.strict_json(path.read_bytes())


def rows(raw):
    return [STORAGE.strict_json(line) for line in raw.splitlines()]


def write(path, raw):
    with path.open("xb") as stream:
        stream.write(raw)
        stream.flush()
        os.fsync(stream.fileno())
    path.chmod(0o400)


def sealed(directory, filename):
    terminal_path = directory / "terminal.json"
    terminal = load(terminal_path)
    path = directory / CASE_DIR / filename
    if (terminal["status"] != "passed" or terminal["command_exit"] != 0
            or terminal["attempt"] != directory.name or path.resolve(strict=True) != path.absolute()):
        raise ValueError("expected an exact terminal case attempt")
    raw = path.read_bytes()
    seal = terminal["files"][f"{CASE_DIR}/{filename}"]
    if (seal["sha256"], seal["bytes"]) != (digest(raw), len(raw)):
        raise ValueError("case attempt artifact differs from its seal")
    return raw, digest(terminal_path.read_bytes())


def freeze(args):
    roster = rows(args.roster.read_bytes())
    if (not re.fullmatch(r"[0-9a-f]{40}", args.revision)
            or digest(args.roster.read_bytes()) != args.roster_sha256
            or digest(args.cards.read_bytes()) != args.cards_sha256
            or digest(args.scorer.read_bytes()) != args.scorer_sha256):
        raise ValueError("source revision, independent roster, cards or scorer pin changed")
    expected = [(row["case_id"], row["source_id"]) for row in roster]
    if (len(expected) != 24 or len({row[0] for row in expected}) != 24
            or Counter(row[1] for row in expected) != dict.fromkeys(SOURCES, 8)):
        raise ValueError("transfer roster differs from the registered 24 cases")
    packets, terminals = [], []
    for directory in args.attempt:
        raw, terminal = sealed(directory, "luna.jsonl")
        packet = rows(raw)
        if len(packet) != 8 or len({row["source_id"] for row in packet}) != 1:
            raise ValueError("expected one eight-case hosted packet per attempt")
        for row in packet:
            if (set(row) != {"id", "source_id", "prompt"} or not CASE_ID.fullmatch(row["id"])
                    or not 0 < len(row["prompt"].encode("utf-8")) <= 8192):
                raise ValueError("invalid sealed packet")
        requests, request_terminal = sealed(directory, "requests.json")
        if request_terminal != terminal:
            raise ValueError("prompt packet and request book have different terminals")
        request_book = STORAGE.strict_json(requests)
        exact = {entry["id"]: entry["prompt"] for entry in request_book}
        if len(exact) != len(request_book) or any(exact.get(f"{row['id']}.checked") != row["prompt"] for row in packet):
            raise ValueError("hosted transfer prompt differs from the local checked request")
        terminals.append({"attempt": directory.name, "terminal_sha256": terminal,
                          "luna_sha256": digest(raw), "requests_sha256": digest(requests)})
        packets.extend(packet)
    if [(row["id"], row["source_id"]) for row in packets] != expected:
        raise ValueError("hosted prompts must follow the frozen transfer roster exactly")

    args.output.mkdir(mode=0o700)
    output = args.output.resolve(strict=True)
    projection = b"".join(STORAGE.encode(row) + b"\n" for row in packets)
    projection_hash = digest(projection)
    write(output / "projection.jsonl", projection)
    manifest = {
        "revision": 1, "study": "X-32", "lane": "video", "model": "gpt-6-luna",
        "reasoning_effort": "low", "cli_version": "codex-cli 0.167.1", "input_kind": "x32_transfer",
        "source_revision": args.revision, "projection_path": str(output / "projection.jsonl"),
        "projection_sha256": projection_hash, "call_count": 24,
        "request_byte_limit": 8192, "response_byte_limit": 4096, "call_deadline_seconds": 90,
        "calls": [{"call_id": f"x32-video-{index:02}", "input_id": row["id"],
                   "prompt_sha256": digest(row["prompt"].encode("utf-8"))}
                  for index, row in enumerate(packets, 1)],
    }
    manifest_raw = STORAGE.encode(manifest)
    write(output / "manifest.json", manifest_raw)
    addendum = {
        "study": "X-32", "base_manifest_sha256": digest(manifest_raw),
        "scorer_path": str(args.scorer.resolve(strict=True)), "scorer_sha256": args.scorer_sha256,
        "scoring_specification": {"input_sha256": projection_hash, "roster_sha256": args.roster_sha256,
                                  "cards_sha256": args.cards_sha256, "scope": "separate hosted transfer comparison"},
    }
    write(output / "addendum.json", STORAGE.encode(addendum))
    write(output / "binding.json", STORAGE.encode({"terminals": terminals, "manifest_sha256": digest(manifest_raw),
        "addendum_sha256": digest(STORAGE.encode(addendum)), "exact_local_prompt_matches": 24}))


def extract(args):
    manifest_raw = (args.frozen / "manifest.json").read_bytes()
    manifest = STORAGE.strict_json(manifest_raw)
    manifest_sha256 = digest(manifest_raw)
    addendum_sha256 = digest((args.frozen / "addendum.json").read_bytes())
    if manifest_raw != (args.archive / "manifest-copy.json").read_bytes():
        raise ValueError("hosted archive uses a different frozen manifest")
    packet_raw = (args.frozen / "projection.jsonl").read_bytes()
    if digest(packet_raw) != manifest["projection_sha256"]:
        raise ValueError("hosted projection changed")
    packets = {row["id"]: row for row in rows(packet_raw)}
    journal = rows((args.archive / "reservations.jsonl").read_bytes())
    output = []
    for call in manifest["calls"]:
        ident = call["call_id"]
        packet = packets[call["input_id"]]
        directory = args.archive / "calls" / ident
        result = directory / "result.json"
        finished = [row for row in journal if row.get("event") == "attempt_finished" and row.get("call_id") == ident]
        started = [row for row in journal if row.get("event") == "attempt_started" and row.get("call_id") == ident]
        if len(started) > 1 or len(finished) > 1:
            raise ValueError("duplicate hosted attempt")
        row = {"case_id": packet["id"], "source_id": packet["source_id"], "status": "unavailable"}
        if result.is_file() and len(started) == len(finished) == 1:
            raw_receipt = result.read_bytes()
            receipt = STORAGE.strict_json(raw_receipt)
            if (receipt["manifest_sha256"] != manifest_sha256 or receipt["protocol_addendum_sha256"] != addendum_sha256
                    or receipt["projection_sha256"] != manifest["projection_sha256"]
                    or receipt["call_id"] != ident or receipt["input_id"] != packet["id"]
                    or receipt["prompt_sha256"] != call["prompt_sha256"]
                    or digest((directory / "prompt.txt").read_bytes()) != call["prompt_sha256"]
                    or finished[0]["receipt_sha256"] != digest(raw_receipt)
                    or receipt["model_selector"] != manifest["model"]
                    or receipt["reasoning_effort"] != manifest["reasoning_effort"]):
                raise ValueError("hosted receipt differs from the frozen prompt or transport journal")
            row["receipt_sha256"] = digest(raw_receipt)
            if receipt["status"] == "delivered":
                raw = (directory / "response.txt").read_bytes()
                if digest(raw) != receipt["response_sha256"] or raw.decode("utf-8") != receipt["delivered_raw_text"]:
                    raise ValueError("hosted response differs from its receipt")
                row.update(status="delivered", raw=raw.decode("utf-8"))
        output.append(row)
    write(args.output, b"".join(STORAGE.encode(row) + b"\n" for row in output))


def score_inputs(args):
    binding = load(args.frozen / "binding.json")
    projection = rows((args.frozen / "projection.jsonl").read_bytes())
    prompts = {row["id"]: row for row in projection}
    outputs = rows(args.responses.read_bytes())
    hosted = {row["case_id"]: row for row in outputs}
    if len(outputs) != 24 or hosted.keys() != prompts.keys():
        raise ValueError("hosted response map must account for every frozen case")
    spec = spec_from_file_location("x32_video_compare", Path(__file__).parent / "video" / "compare.py")
    compare = module_from_spec(spec)
    spec.loader.exec_module(compare)
    scored = []
    if len(binding["terminals"]) != len(args.attempt):
        raise ValueError("case attempt count differs from hosted binding")
    for terminal, directory in zip(binding["terminals"], args.attempt, strict=True):
        raw, seal = sealed(directory, "comparison.jsonl")
        packets, packet_seal = sealed(directory, "packets.jsonl")
        if (terminal["attempt"] != directory.name or terminal["terminal_sha256"] != seal or packet_seal != seal):
            raise ValueError("graded response and context packet must match the frozen local terminal")
        retained = {row["case_id"]: row["shown"] for row in rows(packets)}
        for row in rows(raw):
            ident = row["case_id"]
            prompt = prompts[ident]["prompt"]
            response = hosted[ident]
            if (response["source_id"] != row["source_id"] or prompts[ident]["source_id"] != row["source_id"]
                    or row["arms"]["checked"]["prompt_sha256"] != digest(prompt.encode("utf-8"))):
                raise ValueError("hosted and local results do not bind the same case and prompt")
            supplied = {"status": "delivered", "text": response["raw"]} if response["status"] == "delivered" else None
            scored.append({**row, "arms": {"flat": row["arms"]["flat"],
                "checked": compare.parse_answer(supplied, prompt, retained[ident])}})
    if [row["id"] for row in projection] != [row["case_id"] for row in scored]:
        raise ValueError("graded hosted rows do not follow the frozen local comparison order")
    write(args.output, b"".join(STORAGE.encode(row) + b"\n" for row in scored))


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    freeze_command = commands.add_parser("freeze")
    freeze_command.add_argument("revision")
    for item in ("roster", "cards", "scorer"):
        freeze_command.add_argument(f"--{item}", type=Path, required=True)
        freeze_command.add_argument(f"--{item}-sha256", required=True)
    freeze_command.add_argument("output", type=Path)
    freeze_command.add_argument("attempt", type=Path, nargs=3)
    extract_command = commands.add_parser("extract")
    for item in ("frozen", "archive", "output"):
        extract_command.add_argument(item, type=Path)
    score_command = commands.add_parser("score-inputs")
    for item in ("frozen", "responses", "output"):
        score_command.add_argument(item, type=Path)
    score_command.add_argument("attempt", type=Path, nargs=3)
    args = parser.parse_args()
    {"freeze": freeze, "extract": extract, "score-inputs": score_inputs}[args.command](args)


if __name__ == "__main__":
    main()
