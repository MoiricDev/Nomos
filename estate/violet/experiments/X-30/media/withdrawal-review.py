#!/usr/bin/env python3
"""Prepare a private review queue for prospectively nominated withdrawal cases."""

import argparse
from hashlib import file_digest
import json
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
CONTEXT_ATTEMPT = "x31-publisher-context-build-01"


def require(condition, description):
    if not condition:
        raise ValueError(description)


def sha(path):
    with path.open("rb") as file:
        return file_digest(file, "sha256").hexdigest()


def read(path):
    return json.loads(path.read_bytes())


def jsonl(path):
    return [json.loads(line) for line in path.read_bytes().splitlines()]


def bind_file(attempt, terminal, name):
    path = attempt / name
    record = terminal["files"][name]
    require(path.resolve(strict=True) == path and path.stat().st_size == record["bytes"]
            and sha(path) == record["sha256"], f"sealed artifact differs: {name}")
    return path


def sealed_tape(archive, film):
    source = film["source"]
    attempt = archive / "attempts" / f"x31-creator-{source}-observe-01"
    terminal_path = attempt / "terminal.json"
    require(sha(terminal_path) == film["observation_terminal_sha256"], "original observation terminal differs")
    terminal = read(terminal_path)
    require(terminal["attempt"] == attempt.name and terminal["command_exit"] == 0,
            "film observation did not finish")
    timeline = bind_file(attempt, terminal, "evidence/world/timeline.json")
    source_id = read(bind_file(attempt, terminal, "evidence/source.json"))
    require(source_id["id"] == film["source_identity"]
            and source_id["media_sha256"] == film["media_sha256"], "source identities disagree")
    data = read(timeline)
    require(data["episode"] == film["source_identity"], "timeline is from a different film")
    reports, proposals, aliases, cutoffs = [], [], {}, set()
    stop = 0
    for window in sorted(data["windows"].values(), key=lambda row: row["start_ms"]):
        require(window["start_ms"] == stop < window["end_ms"], "noncontiguous observation windows")
        stop = window["end_ms"]
        cutoffs.add(stop)
        for report in window["reports"]:
            if report["modality"] == "coverage":
                continue
            start, end = report["span"]
            require(window["start_ms"] <= start < end <= stop, "report outside its observation window")
            aliases[report["id"]] = report["alias"]
            reports.append({"alias": report["alias"], "source_id": source, "start_ms": start, "end_ms": end,
                            "modality": report["modality"], "text": report["text"]})
        for proposal in window["proposals"]:
            proposals.append({"id": proposal["id"], "status": proposal["status"], "claim": proposal["claim"],
                              "evidence": [aliases[identity] for identity in proposal["evidence"]]})
    require(stop == film["duration_ms"], "timeline does not cover the full running time")
    return {"source_id": source, "duration_ms": stop, "reports": reports, "proposals": proposals}, cutoffs, sha(timeline)


def question_key(question):
    return " ".join(question.casefold().rstrip("?").split())


def build(archive, nominations, film):
    source = film["source"]
    nomination_path = nominations / f"{source}.json"
    nomination = read(nomination_path)
    items = nomination["items"]
    require(nomination["schema"] == "violet-withdrawal-nominations-v1" and nomination["film"] == source
            and nomination["source_video_id"] == film["source_identity"] and len(items) <= 8,
            "unexpected nomination manifest")
    public = archive / "verification"
    old = {question_key(row["prompt"]) for name in ("creator-roster.jsonl", "creator-control-roster.jsonl")
           for row in jsonl(public / name) if row["source_id"] == source}
    keys = [question_key(row["question"]) for row in items]
    require(len(set(keys)) == len(keys) and not old.intersection(keys), "question reused")
    tape, cutoffs, timeline_hash = sealed_tape(archive, film)
    reports = {row["alias"]: row for row in tape["reports"]}
    case_clocks = [row["cutoff_ms"] for row in items]
    require(set(case_clocks) <= cutoffs and sorted(set(case_clocks)) == case_clocks,
            "questions must use distinct observation window ends in order")
    cases, excluded = [], {}
    for index, item in enumerate(items, start=1):
        identity = item["id"]
        require(identity == f"{source}-wd-{index:02}" and item["caption_intervals_ms"]
                and item["candidate_report_aliases"], "incomplete case nomination")
        cutoff = item["cutoff_ms"]
        if not all(0 <= lo < hi <= cutoff for lo, hi in item["caption_intervals_ms"]):
            excluded[identity] = "caption_outside_cutoff"
        if not all(reports[alias]["end_ms"] <= cutoff for alias in item["candidate_report_aliases"]):
            excluded[identity] = "report_outside_cutoff"
        cases.append({"case_id": identity, "source_id": source, "prompt": item["question"], "cutoff_ms": cutoff,
                      "withheld_ms": [], "pair_id": None})

    attempt = archive / "attempts" / CONTEXT_ATTEMPT
    terminal = read(attempt / "terminal.json")
    context = bind_file(attempt, terminal, "evidence/context")
    require(terminal["attempt"] == attempt.name and terminal["command_exit"] == 0,
            "reference context selector did not finish")
    call = subprocess.run([context], input=json.dumps(dict(tape, cases=cases)).encode(),
                          capture_output=True, check=True, timeout=30)
    typed = [row for row in json.loads(call.stdout) if row["arm"] == "typed"]
    require([row["case_id"] for row in typed] == [row["case_id"] for row in cases],
            "native selector changed case order or identities")
    queue = []
    for item, packet in zip(items, typed, strict=True):
        retained = {row["alias"] for row in packet["available_evidence"]}
        present = sorted(retained.intersection(item["candidate_report_aliases"]))
        cue = {field: item[field] for field in ("id", "question", "cutoff_ms",
                                              "caption_intervals_ms", "candidate_report_aliases")}
        queue.append({"nomination": cue, "full_packet": packet, "nominated_support_present": present,
                      "preflight_exclusion": excluded.get(item["id"])})
    captions = public / "creator-drafts" / f"{film['source_identity']}.en-orig.srt"
    binding = {"source_id": source, "source_video_id": film["source_identity"],
               "source_media_sha256": film["media_sha256"], "timeline_sha256": timeline_hash,
               "nomination_sha256": sha(nomination_path), "captions_sha256": sha(captions),
               "reference_context_sha256": sha(context),
               "reference_context_terminal_sha256": sha(attempt / "terminal.json")}
    return {"schema": "violet-film-withdrawal-review-queue-v1", "binding": binding,
            "queue": queue}, {"source_id": source, "nominations": len(items),
                              "excluded_by_cutoff_preflight": len(excluded),
                              "has_nominated_support_after_selection": sum(bool(item["nominated_support_present"])
                                                                          for item in queue)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("nominations", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    registrations = read(HERE / "full-film-evidence.json")["creator_films"]
    packets = [build(archive, args.nominations, film) for film in registrations]
    args.output.mkdir(mode=0o700)
    for queue, summary in packets:
        path = args.output / f"{summary['source_id']}-review-queue.json"
        with path.open("x") as file:
            json.dump(queue, file, indent=2, sort_keys=True)
            file.write("\n")
        path.chmod(0o400)
        summary["review_queue_sha256"] = sha(path)
        print(json.dumps(summary, sort_keys=True))


if __name__ == "__main__":
    main()
