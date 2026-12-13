"""Reserve and run only the previously approved native H3 development flows."""

from argparse import ArgumentParser
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import subprocess
from time import monotonic

import codex_transport as transport
from run_manifest import run_one

from longmem_run import DEVELOPMENT_ADMISSION_SHA256
from probe import HERE, ROOT, packed
from science_grounded import CASES, disk_hash
from native_descriptive import SCIENCE_INVENTORY, SCIENCE_JAR, native_outcome

LIMIT = 32768
STATE = 4096
OUTPUT = 8192
ACTION_DEADLINE = 120
EPISODE_DEADLINE = 1200
LONGMEM = (("root-000", 23), ("root-001", 21))
TRANSPORT_REVISION = "77586e06ce1901720af2a511b98b036fe20cc6d4"
INGEST = (
    "This is one chronological page from a conversation history. "
    "Retain durable facts, their dates and evidence IDs, and preserve updates or uncertainty. "
    "The next call only receives your proposed state and the next page. "
    'Return exactly {"state":<JSON object>} without markdown. '
    "The compact UTF-8 JSON object must be at most 4096 bytes. No tools."
)
QUERY = (
    "Use the supplied saved conversation memory to answer the question. "
    "Distinguish corrections, dates, and uncertainty. If the memory is insufficient say so. "
    'Return exactly {"answer":"...", "evidence_ids":["..."]} without markdown, '
    "using only evidence IDs carried in memory. No tools."
)
SCIENCE = (
    "Act in ScienceWorld using the goal and latest real observation. The view is "
    "[step, task, observation, previous_action, reward]. Submit one simulator command and "
    "a compact JSON object of up to 4096 UTF-8 bytes as the only memory carried to the next call. "
    'Return exactly {"action":"...","state":<JSON object>} without markdown. '
    "Use public observation text only. No tools."
)


class IncompleteFlow(Exception):
    pass


class SubscriptionStopped(Exception):
    pass


def now():
    return datetime.now(timezone.utc).isoformat()


def verify(path, hash_value):
    if disk_hash(path) != hash_value:
        raise ValueError(f"wrong native source bytes: {path.name}")


def pin(path, root, revision):
    expected = subprocess.check_output(["git", "show", f"{revision}:{path.relative_to(root)}"],
                                       cwd=root)
    if path.read_bytes() != expected:
        raise ValueError(f"source changed from the pinned revision: {path.name}")


def calls_for(args):
    admitted = args.pages / "admission.json"
    verify(admitted, DEVELOPMENT_ADMISSION_SHA256)
    verify(args.jar, SCIENCE_JAR)
    verify(args.inventory, SCIENCE_INVENTORY)
    runtime = {data["task"]: data for data in json.loads(args.inventory.read_bytes())["tasks"]}
    if any(var not in runtime[task]["dev"] or var in runtime[task]["test"] for task, var in CASES):
        raise ValueError("a hosted development variation is outside the public split")
    admission = {item["root"]: item for item in json.loads(admitted.read_bytes())["roots"]}
    calls = []
    for root, count in LONGMEM:
        filenames = sorted((args.pages / root / "flat").glob("page-*.json"))
        if len(filenames) != count or count != admission[root]["pages"]:
            raise ValueError("full native LongMemEval page chain does not match admission")
        for index, path in enumerate(filenames):
            calls.append({"id": f"lm-{root}-page-{index:03}", "input": root,
                          "role": "ingest", "source_sha256": disk_hash(path)})
        calls.append({"id": f"lm-{root}-query", "input": root, "role": "query",
                      "source_sha256": disk_hash(args.pages / root / "query.json")})
    for task, var in CASES:
        for step in range(1, 51):
            calls.append({"id": f"sw-{task}-{var}-step-{step:02}", "input": f"{task}/{var}",
                          "role": "action", "step": step})
    if len(calls) != 146:
        raise ValueError("native H3 hosted call ceiling must equal the original 146 reservations")
    return calls


def manifest(args):
    return {
        "study": "Violet X-29 H3 public native development", "model": transport.MODEL,
        "reasoning_effort": transport.EFFORT, "request_byte_limit": LIMIT,
        "response_byte_limit": OUTPUT, "call_deadline_seconds": ACTION_DEADLINE,
        "state_limit_bytes": STATE, "maximum_requests": 146,
        "source_revision": args.revision, "transport_revision": TRANSPORT_REVISION,
        "projection_sha256": DEVELOPMENT_ADMISSION_SHA256,
        "source_inventory_sha256": SCIENCE_INVENTORY, "native_jar_sha256": SCIENCE_JAR,
        "calls": calls_for(args),
    }


def reserve(archive, spec):
    archive.mkdir(mode=0o700)
    (archive / "calls").mkdir(mode=0o700)
    body = transport.canonical(spec)
    transport.write_private(archive / "manifest-copy.json", body)
    journal = archive / "reservations.jsonl"
    for item in spec["calls"]:
        transport.append_jsonl(journal, {"event": "reserved", "at_utc": now(),
                                         "call_id": item["id"], "manifest_sha256": transport.digest(body)})
    print(f"Reserved {len(spec['calls'])} maximum native development calls without dispatch")


def restore_state(result, required):
    payload = json.loads(result, object_pairs_hook=unique_keys)
    if not isinstance(payload, dict) or set(payload) != required:
        raise ValueError("hosted answer has the wrong keys")
    if "state" in payload and (
            not isinstance(payload["state"], dict) or len(packed(payload["state"])) > STATE):
        raise ValueError("hosted answer exceeded its serialized memory boundary")
    return payload


def unique_keys(pairs):
    result = {}
    for name, item in pairs:
        if name in result:
            raise ValueError("hosted answer contains a repeated JSON key")
        result[name] = item
    return result


class Dispatch:
    def __init__(self, args, spec):
        self.args = args
        self.spec = spec
        self.archive = args.archive
        self.journal = self.archive / "reservations.jsonl"
        body = transport.canonical(spec)
        if (self.archive / "manifest-copy.json").read_bytes() != body:
            raise ValueError("archive manifest differs from the frozen sources")
        rows = list(map(json.loads, self.journal.read_bytes().splitlines()))
        reserved = [row for row in rows if row["event"] == "reserved"]
        if ([row["call_id"] for row in reserved] != [item["id"] for item in spec["calls"]]
                or any(row["manifest_sha256"] != transport.digest(body) for row in reserved)):
            raise ValueError("reservation journal is incomplete")
        attempts = [row["call_id"] for row in rows if row["event"] == "attempt_started"]
        if len(set(attempts)) != len(attempts) or not set(attempts).issubset(
                item["id"] for item in spec["calls"]):
            raise ValueError("a started call ID appears more than once")
        self.attempted = set(attempts)
        self.items = {item["id"]: item for item in spec["calls"]}
        self.provider = transport.preflight(transport.MODEL, transport.EFFORT)
        transport.write_private(self.archive / "provider-model-report.json",
                                transport.canonical(self.provider))

    def request(self, call_id, instructions, state, field, source, keys, deadline=ACTION_DEADLINE):
        item = self.items[call_id]
        source_hash = transport.digest(source)
        if item.get("source_sha256", source_hash) != source_hash:
            raise RuntimeError("page or query bytes changed after reservation")
        context = packed(state)
        if len(context) > STATE:
            raise RuntimeError("controller prepared an over-cap state")
        message = (instructions.encode() + b'\n{"state":' + context + b',"' + field.encode() +
                   b'":' + source + b'}\n')
        if len(message) > LIMIT:
            raise IncompleteFlow("recorded public prompt exceeds the 32 KiB request cap")
        prompt_hash = transport.digest(message)
        path = self.archive / "calls" / call_id / "result.json"
        replay = call_id in self.attempted
        if replay:
            if not path.exists():
                raise IncompleteFlow("prior attempted call has no completed receipt")
            receipt = json.loads(path.read_bytes())
            if receipt["prompt_sha256"] != prompt_hash or receipt["input_sha256"] != source_hash:
                raise RuntimeError("replayed native input differs from the recorded attempt")
        else:
            self.attempted.add(call_id)
            receipt = run_one(
                {**self.spec, "call_deadline_seconds": deadline},
                {"call_id": call_id, "input_id": item["input"], "image_path": None,
                 "prompt": message.decode(), "prompt_sha256": prompt_hash,
                 "projection_row_sha256": source_hash, "image_sha256": None},
                self.archive, self.journal, self.provider, self.args.revision, None, None,
            )
        if receipt["events"].get("quota_response_detected") and (
                not replay or not self.args.subscription_window_available):
            raise SubscriptionStopped("subscription quota response, retain all unattempted reservations")
        if receipt["status"] != "delivered":
            raise IncompleteFlow("hosted call was invalid or indeterminate")
        try:
            answer = restore_state(receipt["delivered_raw_text"], keys)
        except (TypeError, ValueError) as exc:
            raise IncompleteFlow("hosted output violated the frozen schema") from exc
        return answer, receipt

    def record(self, name, data):
        data = transport.canonical(data)
        path = self.archive / name
        if path.exists() and path.read_bytes() != data:
            raise RuntimeError("a completed native flow record changed on replay")
        if not path.exists():
            transport.write_private(path, data)


def run_longmem(dispatch):
    for root, count in LONGMEM:
        record_name = f"longmem-{root}.json"
        if (dispatch.archive / record_name).exists():
            continue
        root_path = dispatch.args.pages / root
        state = {}
        ingested = 0
        result = {"root": root, "expected_pages": count}
        try:
            for index, path in enumerate(sorted((root_path / "flat").glob("page-*.json"))):
                response, _ = dispatch.request(
                    f"lm-{root}-page-{index:03}", INGEST, state, "records", path.read_bytes(), {"state"}
                )
                state = response["state"]
                ingested += 1
            query = (root_path / "query.json").read_bytes()
            if set(json.loads(query)) != {"question"}:
                raise RuntimeError("query includes unapproved input")
            answer, _ = dispatch.request(
                f"lm-{root}-query", QUERY, state, "question_only", query, {"answer", "evidence_ids"}
            )
            if (not isinstance(answer["answer"], str) or not isinstance(answer["evidence_ids"], list)
                    or any(not isinstance(value, str) for value in answer["evidence_ids"])):
                raise IncompleteFlow("native query answer has invalid types")
            result.update(result=answer, status="query_delivered")
        except IncompleteFlow as exc:
            result.update(status="incomplete", terminal_reason=str(exc))
        state_bytes = packed(state)
        result.update(ingested=ingested, final_serialized_state_bytes=len(state_bytes),
                      final_serialized_state_sha256=transport.digest(state_bytes))
        dispatch.record(record_name, result)


def run_science(dispatch):
    from scienceworld import ScienceWorldEnv

    world = ScienceWorldEnv(serverPath=str(dispatch.args.jar), envStepLimit=51)
    try:
        for task, variation in CASES:
            record_name = f"scienceworld-{task}-{variation}.json"
            if (dispatch.archive / record_name).exists():
                continue
            start = monotonic()
            world.load(task, variation, "", generateGoldPath=False)
            state = {}
            observation, initial_info = world.reset()
            goal = world.get_task_description()
            previous = None
            reward = 0
            score = initial_info["score"]
            done = False
            moves = []
            failure = None
            prior_runtime = 0.0
            try:
                for step in range(1, 51):
                    call_id = f"sw-{task}-{variation}-step-{step:02}"
                    remaining = EPISODE_DEADLINE - (monotonic() - start + prior_runtime)
                    if remaining <= 1:
                        raise IncompleteFlow("episode wall time reached")
                    view = packed([step, goal, observation, previous, reward])
                    was_attempted = call_id in dispatch.attempted
                    reply, receipt = dispatch.request(call_id, SCIENCE, state, "view", view,
                                                      {"action", "state"},
                                                      deadline=min(ACTION_DEADLINE, int(remaining)))
                    if was_attempted:
                        prior_runtime += receipt["elapsed_seconds"]
                    state = reply["state"]
                    action = reply["action"]
                    if not isinstance(action, str) or not action.strip():
                        raise IncompleteFlow("candidate did not submit a native action")
                    observation, reward, done, info = world.step(action)
                    score = info["score"]
                    moves.append({"step": step, "action": action, "observation": observation,
                                  "score": score, "reward": reward, "done": done,
                                  "native_input_sha256": transport.digest(view)})
                    previous = action
                    if done:
                        break
            except IncompleteFlow as exc:
                failure = str(exc)
            goal_flag = bool(world.server.getCompleted())
            progress, completed, terminal_reason = native_outcome(score, done, goal_flag, failure)
            dispatch.record(record_name, {
                "task": task, "variation": variation, "moves": moves,
                "raw_native_final": score, "normalized_progress": progress,
                "native_completion_flag": goal_flag, "completed": completed,
                "terminal_reason": terminal_reason,
            })
    finally:
        world.close()


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("reserve", "run"))
    parser.add_argument("revision")
    parser.add_argument("pages", type=Path)
    parser.add_argument("jar", type=Path)
    parser.add_argument("inventory", type=Path)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--subscription-window-available", action="store_true")
    args = parser.parse_args()
    if args.archive.resolve().parent != transport.ARCHIVE_ROOT:
        raise ValueError("native hosted artifacts must stay in the private subscription archive")
    for path in (Path(__file__), HERE / "native_descriptive.py", HERE / "longmem_run.py",
                 HERE / "science_grounded.py", HERE / "probe.py"):
        pin(path, ROOT, args.revision)
    transport_path = Path(transport.__file__)
    for path in (transport_path, transport_path.with_name("run_manifest.py")):
        pin(path, transport_path.parents[3], TRANSPORT_REVISION)
    spec = manifest(args)
    if args.phase == "reserve":
        reserve(args.archive, spec)
        return
    lock = transport.acquire_dispatch_lock()
    try:
        dispatch = Dispatch(args, spec)
        run_longmem(dispatch)
        run_science(dispatch)
    except SubscriptionStopped as exc:
        raise SystemExit(str(exc)) from exc
    finally:
        os.close(lock)


if __name__ == "__main__":
    main()
