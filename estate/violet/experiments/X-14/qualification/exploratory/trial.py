#!/usr/bin/env python3
"""Run one frozen-model exploratory turn or score completed turns offline."""
import argparse
from contextlib import closing
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from challenge import bm25_search, decide, indexed, read_rows, text_index, typed_search

FIXTURES = HERE / "fixtures"
MODEL = "gpt-6-luna"
CODEX = "/home/kmosoti/.local/bin/codex"
ARMS = ("fixed-bm25", "fixed-typed", "adaptive-bm25", "adaptive-typed")
IDS = ("E0", "E1", "E2")
BASE = """Answer only from the synthetic catalogue evidence supplied below. Match the whole project,
host, gate and revision requested. A passed or failed answer requires the matching complete
inventory and a finalized receipt at the exact scope. An unknown answer is evidence-backed
when you can cite the matching complete empty inventory. When the evidence is insufficient,
return unknown and no evidence IDs. Cite only the needed evidence, without duplicates.
Do not call tools or access files. Return only one JSON object with three fields:
conclusion (passed, failed, or unknown), evidence (list of record ID strings), and
lesson (a string, empty on evaluation)."""
SCHEMA = {
    "type": "object",
    "properties": {
        "conclusion": {"type": "string", "enum": ["passed", "failed", "unknown"]},
        "evidence": {"type": "array", "items": {"type": "string"}},
        "lesson": {"type": "string"},
    },
    "required": ["conclusion", "evidence", "lesson"],
    "additionalProperties": False,
}
SAFE_LESSON = re.compile(r"[A-Za-z][A-Za-z ,.:;()/'-]{4,219}")


def read_trial(folder, arm, ident):
    return json.loads((folder / f"{arm}-{ident}" / "turn.json").read_text())


def accepted_lesson(result):
    lesson = result.get("response", {}).get("lesson", "")
    if (isinstance(lesson, str) and SAFE_LESSON.fullmatch(lesson)
            and len(lesson.split()) <= 28 and not result.get("tool_items")
            and result.get("completed") and result.get("exit") == 0):
        return lesson
    return ""


def run(folder, arm, ident):
    output = folder / f"{arm}-{ident}"
    output.mkdir(parents=True)
    q = indexed(read_rows(FIXTURES / "questions.jsonl"))[ident]
    corpus = read_rows(FIXTURES / "corpus.jsonl")
    indexed_records = indexed(corpus)
    with closing(text_index(corpus)) as db:
        ids = (typed_search(corpus, q["scope"]) if arm.endswith("typed")
               else bm25_search(db, q))
    records = [indexed_records[rid] for rid in ids]
    guidance = ""
    if ident == "E0":
        correct, evidence = decide(corpus, q["scope"])
        guidance = (f"Known development feedback: {correct}, with evidence IDs {evidence}. "
                    "Include a general lesson of at most 28 words in the lesson field. "
                    "Use ASCII letters and punctuation. Omit all names, IDs and numbers. "
                    "The lesson should help solve similar cases.")
    elif arm.startswith("adaptive"):
        lesson = accepted_lesson(read_trial(folder, arm, "E0"))
        if lesson:
            guidance = f"General guidance from a separate practice task: {lesson}"
    prompt = (BASE + "\n\n" + guidance + f"\n\nQuestion: {q['question']}\n"
              + "Records:\n" + "\n".join(json.dumps(r, sort_keys=True) for r in records) + "\n")
    (output / "prompt.txt").write_text(prompt)
    with TemporaryDirectory(prefix="violet-guidance-session-") as isolated:
        request_dir = Path(isolated)
        workdir = request_dir / "cwd"
        workdir.mkdir()
        schema_file = request_dir / "schema.json"
        schema_file.write_text(json.dumps(SCHEMA))
        response_file = request_dir / "last.json"
        command = [
            CODEX, "exec", "-m", MODEL, "-s", "read-only", "--ephemeral", "--ignore-user-config",
            "--skip-git-repo-check", "-c", 'model_reasoning_effort="none"',
            "--color", "never", "--json", "--output-schema", str(schema_file),
            "-o", str(response_file), "-",
        ]
        start = time.monotonic()
        with (output / "events.jsonl").open("wb") as events, (output / "stderr.log").open("wb") as err:
            try:
                status = subprocess.run(command, cwd=workdir, input=prompt.encode(),
                                        stdout=events, stderr=err, timeout=50).returncode
            except subprocess.TimeoutExpired:
                status = 124
        elapsed = time.monotonic() - start
        try:
            response = json.loads(response_file.read_text())
            if not isinstance(response, dict):
                response = {}
        except (OSError, ValueError):
            response = {}
    completed, session = [], None
    non_answer_items = set()
    events = (output / "events.jsonl").read_text().splitlines()
    for line in events:
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "thread.started":
            session = event.get("thread_id")
        elif event.get("type") == "turn.completed":
            completed.append(event.get("usage", {}))
        elif event.get("type") in ("item.started", "item.completed"):
            item = event.get("item", {}).get("type")
            if item and item not in ("agent_message", "reasoning"):
                non_answer_items.add(item)
    result = dict(arm=arm, id=ident, model=MODEL, exit=status, seconds=round(elapsed, 6),
                  retrieval=ids, response=response, tool_items=sorted(non_answer_items),
                  completed=len(completed) == 1, usage=completed[0] if len(completed) == 1 else {},
                  session=session, prompt_sha256=sha256(prompt.encode()).hexdigest())
    (output / "turn.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")


def budget(turn):
    usage = turn["usage"]
    if (turn["exit"] != 0 or not turn["completed"] or turn["tool_items"]
            or any(type(usage.get(key)) is not int or usage[key] < 0
                   for key in ("input_tokens", "cached_input_tokens", "output_tokens"))):
        return False
    return (usage["cached_input_tokens"] <= usage["input_tokens"] <= 25000
            and usage["output_tokens"] <= 384)


def verdict(turn, expected):
    result = turn["response"]
    conclusion = result.get("conclusion")
    evidence = result.get("evidence")
    valid = (result.keys() == SCHEMA["properties"].keys() and result.get("lesson") == ""
             and conclusion in ("passed", "failed", "unknown")
             and isinstance(evidence, list)
             and all(isinstance(ident, str) for ident in evidence))
    supported = bool(valid and turn["exit"] == 0 and turn["completed"] and not turn["tool_items"]
                     and conclusion == expected["conclusion"]
                     and len(evidence) == len(set(evidence)) == len(expected["evidence"])
                     and set(evidence) == set(expected["evidence"])
                     and set(evidence) <= set(turn["retrieval"]))
    return dict(id=turn["id"], valid=valid, supported=supported,
                supported_abstention=conclusion == "unknown" and supported,
                unsupported_assertion=conclusion in ("passed", "failed") and not supported,
                conclusion=conclusion, expected=expected["conclusion"])


def score(folder, key):
    expected = indexed(read_rows(key))
    arms = {}
    usage_fields = ("input_tokens", "cached_input_tokens", "output_tokens")
    for arm in ARMS:
        turns = [read_trial(folder, arm, ident) for ident in IDS]
        outcomes = [verdict(turn, expected[turn["id"]]) for turn in turns[1:]]
        usage = {k: sum(turn["usage"].get(k, 0) for turn in turns) for k in usage_fields}
        arms[arm] = dict(turns=len(turns), usage=usage,
                         total_tokens=usage["input_tokens"] + usage["output_tokens"],
                         seconds=round(sum(turn["seconds"] for turn in turns), 6),
                         all_turns_within_budget=all(map(budget, turns)),
                         supported=sum(item["supported"] for item in outcomes),
                         lesson_used=bool(arm.startswith("adaptive") and accepted_lesson(turns[0])),
                         cases=outcomes)
    paired = []
    for a, b in (("adaptive-bm25", "fixed-bm25"), ("adaptive-typed", "fixed-typed"),
                 ("fixed-typed", "fixed-bm25"), ("adaptive-typed", "adaptive-bm25")):
        winner, control = arms[a], arms[b]
        high, low = sorted((winner["total_tokens"], control["total_tokens"]), reverse=True)
        paired.append(dict(arm=a, reference=b, difference=winner["supported"]-control["supported"],
                           exact_realized_token_match=high == low and low > 0,
                           relative_token_difference=None if not low else (high-low)/low,
                           common_observed_budget=bool(low and high <= 1.02 * low
                                                       and winner["all_turns_within_budget"]
                                                       and control["all_turns_within_budget"])))
    print(json.dumps(dict(arms=arms, contrasts=paired), indent=2, sort_keys=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    trial = commands.add_parser("turn")
    trial.add_argument("folder", type=Path)
    trial.add_argument("arm", choices=ARMS)
    trial.add_argument("id", choices=IDS)
    grader = commands.add_parser("score")
    grader.add_argument("folder", type=Path)
    grader.add_argument("key", type=Path)
    args = parser.parse_args()
    if args.command == "turn":
        run(args.folder.resolve(), args.arm, args.id)
    else:
        score(args.folder, args.key)


if __name__ == "__main__":
    main()
