#!/usr/bin/env python3
"""Bind publisher observations to a Rust replay, then run matched text comparisons."""

import argparse
from collections import Counter
from html import escape
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
X30 = HERE.parents[1] / "X-30"
sys.path.insert(0, str(X30 / "media"))

from inference import inference
from media import digest, read_json, seal, wire
from reason import generated_json, rows_by_time, semantic_reports, strict_decode

ARMS = ("prior", "transcript", "flat", "typed")
CASE_FIELDS = {"case_id", "source_id", "prompt", "cutoff_ms", "withheld_ms", "pair_id"}
COHORTS = {
    "publisher": (frozenset({"noaa", "nasa", "mit"}),
                  "3bc5c844fb5b050b942d8c2091f7088626f5d14a059bfdedbb9be9c28583d9f5",
                  "20cd5954a6b1f05bdfc68ab0f0f56a1b1211c5fed0845483b1565ce857d7869e"),
    "creator": (frozenset({"veritasium", "kurzgesagt", "3blue1brown"}),
                "0d5c28285b764adb44be4e985ab3f522a603ca78826e9ff6aaaae2a71cea15b7",
                "1e814483307d58ea1372250dd746235fcd0bd86be376a34ec60464c6da25d7ee"),
}
UNSURE = {"unknown", "insufficient evidence", "not enough information", "cannot determine"}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def load_cases(path, expected, source_id, control=False):
    require(digest(path) == expected, "case roster differs from the independent commitment")
    rows = [strict_decode(line) for line in path.read_bytes().splitlines()]
    require(len(rows) == (9 if control else 60) and all(set(row) == CASE_FIELDS for row in rows)
            and len({row["case_id"] for row in rows}) == len(rows), "unexpected cohort shape")
    selected = [row for row in rows if row["source_id"] == source_id]
    require(len(selected) == (3 if control else 20), "unexpected film case count")
    if not control:
        pairs = Counter(row["pair_id"] for row in selected)
        require(pairs.pop(None, 0) == 12 and sorted(pairs.values()) == [2, 2, 2, 2],
                "unexpected film transfer pairs")
    else:
        early, late, masked = sorted(selected, key=lambda row: row["case_id"])
        require(len({row["prompt"] for row in selected}) == 1 and early["cutoff_ms"] < late["cutoff_ms"]
                == masked["cutoff_ms"] and not early["withheld_ms"] and not late["withheld_ms"]
                and masked["withheld_ms"], "controls must isolate cutoff and masking")
    return selected


def bind_tape(source_id, config, earlier, world):
    launch = read_json(earlier / "terminal.json")
    require(launch["attempt"] == earlier.name and launch["command_exit"] == 0,
            "observation attempt did not complete successfully")
    artifacts = earlier / "evidence"
    manifest = read_json(artifacts / "source.json")
    projection_path = artifacts / "projection.json"
    observations_path = artifacts / "native/observations.json"
    timeline_path = artifacts / "world/timeline.json"
    projection = read_json(projection_path)
    observations = read_json(observations_path)
    timeline = read_json(timeline_path)
    require((manifest["id"], manifest["media_sha256"]) == (config["video_id"], config["sha256"])
            and (projection["episode"], projection["media_sha256"], projection["duration_ms"])
            == (config["video_id"], config["sha256"], config["duration_ms"]), "different source file")
    require(observations["projection_sha256"] == digest(projection_path)
            and timeline["observations_sha256"] == digest(observations_path), "broken projection chain")
    for item in (projection, observations, timeline):
        require(item.get("intake_only") is True and not item.get("synthetic")
                and item["episode"] == config["video_id"], "publisher intake identity mismatch")
    rows = rows_by_time(observations)
    require(len(rows) == len(projection["windows"]) == len(timeline["windows"])
            and rows[-1]["end_ms"] == config["duration_ms"], "incomplete chronological timeline")
    # A WAL reader can touch SQLite sidecars. Replay a copy of the sealed archive.
    with tempfile.TemporaryDirectory(prefix="publisher-replay-") as temporary:
        destination = Path(temporary)
        for name in ("world.sqlite", "world.sqlite-wal"):
            original = artifacts / name
            if name == "world.sqlite" or original.is_file():
                shutil.copyfile(original, destination / name)
        shutil.copytree(artifacts / "world.sqlite.objects", destination / "world.sqlite.objects")
        replay = subprocess.check_output([sys.executable, "-B", str(X30 / "state/journal.py"), "export",
                                          str(destination / "world.sqlite"), str(world)], timeout=90)
    require(replay == (artifacts / "world-events.jsonl").read_bytes(), "fresh replay changed the event stream")
    events = [strict_decode(line) for line in replay.splitlines()]
    seen = {}
    reports, proposals = [], []
    for row, projected in zip(rows, projection["windows"], strict=True):
        name, lo, hi = (row[key] for key in ("source_window", "start_ms", "end_ms"))
        require((name, lo, hi, row["projection_status"])
                == (projected["id"], projected["start_ms"], projected["end_ms"], projected["status"]),
                "observation and projection window differ")
        state = timeline["windows"][name]
        require((state["start_ms"], state["end_ms"]) == (lo, hi), "journal used different window clocks")
        expected, spans = semantic_reports(row)
        refs = {}
        for index, (stored, report, (start, end)) in enumerate(zip(state["reports"], expected, spans, strict=True)):
            alias, journal_id = f"{name}.{index}", stored["id"]
            require(stored == {"id": journal_id, "alias": alias, "span": [start, end], **report}
                    and lo <= start < end <= hi and journal_id not in seen, "journal report binding differs")
            seen[journal_id] = (hi, {"kind": "observe", **report})
            if report["modality"] != "coverage":
                refs[journal_id] = alias
                reports.append({"alias": alias, "source_id": source_id, "start_ms": start,
                                "end_ms": end, **report})
        for proposed in state["proposals"]:
            journal_id = proposed["id"]
            require(proposed["status"] == "proposed" and proposed["kind"] == "propose"
                    and proposed["claim"]["effective_ms"] == hi and proposed["evidence"]
                    and set(proposed["evidence"]) <= refs.keys() and journal_id not in seen,
                    "proposal lacks source-bound evidence")
            seen[journal_id] = (hi, {key: proposed[key] for key in ("kind", "claim", "evidence")})
            proposals.append({"id": journal_id, "status": "proposed", "claim": proposed["claim"],
                              "evidence": [refs[ref] for ref in proposed["evidence"]]})
    require(len(events) == len(seen) and [event["id"] for event in events] == list(seen),
            "fresh replay did not preserve every event and its order")
    for event in events:
        data = event["data"]
        time, expected = seen[event["id"]]
        if data["kind"] == "observe":
            span = data["span"]
            require(span["source"] == config["video_id"] and span["end_ms"] == time,
                    "replayed source identity or clock changed")
        require(event["observed_ms"] == time and all(data.get(key) == value for key, value in expected.items()),
                "fresh replay observation or proposal differs")
    tape = {"source_id": source_id, "duration_ms": config["duration_ms"],
            "reports": reports, "proposals": proposals}
    artifacts_bound = {"projection_sha256": digest(projection_path), "observations_sha256": digest(observations_path),
                       "timeline_sha256": digest(timeline_path), "replay_sha256": digest(artifacts / "world-events.jsonl"),
                       "world_binary_sha256": digest(world), "observation_attempt": earlier.name,
                       "observation_terminal_sha256": digest(earlier / "terminal.json"),
                       "observation_counts": observations["counts"], "replay_events": len(events),
                       "replay_observations": len(events) - len(proposals), "replay_proposals": len(proposals),
                       "extraction_status_counts": timeline["status_counts"]}
    return tape, artifacts_bound, manifest, projection, observations, timeline


def time_label(ms):
    minutes, seconds = divmod(ms // 1000, 60)
    return f"{minutes}:{seconds:02}.{ms % 1000:03}"


def mobile_timeline(config, manifest, projection, observations, timeline):
    title = escape(config["title"])
    media_link = escape(manifest["source_url"], quote=True)
    window_count = len(projection["windows"])
    parts = ["<!doctype html><html lang='en'><meta charset='utf-8'>",
             "<meta name='viewport' content='width=device-width, initial-scale=1'>",
             f"<title>{title}</title>", """<style>
:root{color-scheme:light dark;font:16px/1.5 system-ui,sans-serif}
body{max-width:46rem;margin:0 auto;padding:1rem;color:CanvasText;background:Canvas}
h1{line-height:1.15}h2{font-size:1.12rem;margin:.2rem 0}
article{border-top:1px solid GrayText;padding:.85rem 0}
summary{cursor:pointer;padding:.4rem 0}p{overflow-wrap:anywhere}ul{padding-left:1.5rem}
.status{color:GrayText;font-size:.94rem}.stamp{font-variant-numeric:tabular-nums}
</style>""", f"<main><h1>{title}</h1>",
             f"<p><a href='{media_link}'>Publisher source</a> · {time_label(config['duration_ms'])} · {window_count} windows</p>",
             "<p>Speech and vision reports are model outputs. The journal stores their linked claims as proposals.</p>"]
    for window in projection["windows"]:
        name = window["id"]
        row = observations["windows"][name]
        state = timeline["windows"][name]
        lo, hi = (window[key] for key in ("start_ms", "end_ms"))
        href = f"https://www.youtube.com/watch?v={config['video_id']}&amp;t={lo // 1000}s"
        parts.append(f"<article><h2 class='stamp'>{time_label(lo)}–{time_label(hi)}</h2>"
                     f"<a href='{href}'>Open video at this window</a>")
        parts.append(f"<p class='status'>Projection {escape(window['status'])} · "
                     f"{len(row['speech_segments'])}/{len(window.get('audio', []))} speech reports · "
                     f"{int(row['vision'] is not None)}/1 visual report</p>")
        if window["status"] != "ready":
            parts.append(f"<p>{escape(window.get('reason', 'Unavailable'))}</p>")
        aliases = {report["id"]: report["alias"] for report in state["reports"]}
        for report, status in zip(state["reports"], state["report_extraction_status"], strict=True):
            start, end = report["span"]
            parts.append(f"<p><strong>{escape(report['modality'].title())}</strong> "
                         f"<span class='stamp'>{time_label(start)}–{time_label(end)}</span> "
                         f"<code>{escape(report['alias'])}</code> {escape(report['text'])} "
                         f"<span class='status'>({escape(status.replace('_', ' '))})</span></p>")
        if temporal := row.get("temporal"):
            cosine = temporal["mean_embedding_cosine"]
            if cosine is not None:
                parts.append(f"<p>Ordered versus reversed sampled frames · feature cosine {cosine:.6f}</p>")
        if proposals := state["proposals"]:
            parts.append(f"<details><summary>{len(proposals)} journal proposals</summary><ul>")
            for proposal in proposals:
                claim = proposal["claim"]
                description = " · ".join(claim[key] for key in ("entity", "predicate", "value", "scope"))
                links = ", ".join(aliases[ref] for ref in proposal["evidence"])
                parts.append(f"<li>{escape(description)} · <code>{escape(links)}</code></li>")
            parts.append("</ul></details>")
        parts.append("</article>")
    parts.append("</main></html>\n")
    return "\n".join(parts).encode()


def write_rows(path, rows):
    seal(path, b"".join(map(wire, rows)))


def read_response(packet, response):
    result = dict(packet, status="missing", answer=None, citations=[], raw_output=None, prompt_tokens=None)
    if response is None:
        return result
    result["prompt_tokens"] = response.get("prompt_tokens")
    if response["status"] != "delivered":
        return dict(result, status=response["status"])
    raw = response.get("text")
    result["raw_output"] = raw
    try:
        parsed = generated_json(raw)
        if not isinstance(parsed, dict) or set(parsed) != {"answer", "citations"}:
            raise ValueError("model response does not have the expected keys")
        answer, ids = (parsed[key] for key in ("answer", "citations"))
        if (answer is not None and (not isinstance(answer, str) or not 1 <= len(answer.strip()) <= 500)
                or not isinstance(ids, list) or len(ids) > 8 or any(not isinstance(ref, str) for ref in ids)
                or len(set(ids)) != len(ids)):
            raise ValueError("model response does not have the expected field types")
    except (AttributeError, TypeError, ValueError):
        return dict(result, status="malformed")
    evidence = {row["alias"]: row for row in packet["available_evidence"]}
    if any(ref not in evidence for ref in ids):
        return dict(result, status="invalid_citation")
    if answer is None or answer.strip().lower().rstrip(".") in UNSURE:
        return dict(result, status="invalid_citation" if ids else "abstained")
    citations = [{"id": ref, **{field: evidence[ref][field] for field in ("source_id", "start_ms", "end_ms")}}
                 for ref in ids]
    return dict(result, status="answered", answer=answer.strip(), citations=citations)


def compare(args):
    sources, roster_sha, control_sha = COHORTS[args.cohort]
    require(args.source_id in sources, "film is outside the requested cohort")
    roster = load_cases(args.roster, roster_sha, args.source_id)
    controls = load_cases(args.controls, control_sha, args.source_id, control=True)
    context_terminal = read_json(args.context.parents[1] / "terminal.json")
    require(context_terminal["command_exit"] == 0
            and context_terminal["files"][f"evidence/{args.context.name}"]["sha256"] == digest(args.context),
            "context binary differs from its terminal build receipt")
    source_config = HERE / "sources.json"
    config = read_json(source_config)[args.source_id]
    tape, binding, manifest, projection, observations, timeline = bind_tape(
        args.source_id, config, args.earlier, args.world)
    args.output.mkdir(mode=0o700)
    seal(args.output / "timeline.html", mobile_timeline(config, manifest, projection, observations, timeline))
    prepared = subprocess.run([str(args.context)], input=wire(dict(tape, cases=roster + controls)),
                              capture_output=True, check=True, timeout=30)
    packets = strict_decode(prepared.stdout)
    require([(row["case_id"], row["arm"]) for row in packets]
            == [(case["case_id"], arm) for case in roster + controls for arm in ARMS], "packet order differs")
    write_rows(args.output / "packets.jsonl", packets)
    transfer = [packet for packet in packets[:len(roster) * len(ARMS)]
                if packet["pair_id"] is not None and packet["arm"] == "typed"]
    require(len(transfer) == 8, "unexpected hosted transfer packet count")
    write_rows(args.output / "transfer-packets.jsonl", transfer)
    write_rows(args.output / "luna.jsonl", [{"id": row["case_id"], "source_id": row["source_id"],
                                             "prompt": row["prompt"]} for row in transfer])
    requests = [{"id": f"{packet['case_id']}.{packet['arm']}", "prompt": packet["prompt"],
                 "max_new_tokens": packet["max_new_tokens"]} for packet in packets]
    seal(args.output / "model-requests.json", wire(requests))
    responses = {row["id"]: row for row in inference("text", requests, args.output / "responses")}
    rows = [read_response(packet, responses.get(request["id"]))
            for packet, request in zip(packets, requests, strict=True)]
    primary_count = len(roster) * len(ARMS)
    groups = {"primary": rows[:primary_count], "controls": rows[primary_count:]}
    for name, group in groups.items():
        write_rows(args.output / f"{name}.jsonl", group)
    files = ("primary.jsonl", "controls.jsonl", "packets.jsonl", "transfer-packets.jsonl",
             "luna.jsonl", "model-requests.json", "responses/receipt.json", "timeline.html")
    receipt = {**binding, "source_id": args.source_id, "publisher_video_id": config["video_id"],
               "source_sha256": config["sha256"], "source_config_sha256": digest(source_config),
               "context_binary_sha256": digest(args.context), "candidate_sha256": digest(Path(__file__)),
               "cohort": args.cohort, "roster_sha256": roster_sha, "control_roster_sha256": control_sha,
               "model_pins_sha256": digest(HERE.parents[1] / "X-29/h2/qwen-instruct-pins.json"),
               "selection": "rarity-weighted query overlap with recent tie-break, then chronological output; "
                            "one shared report set per cutoff; masks subtract from that set without refilling; "
                            "typed proposals need visible evidence and effective time at or before cutoff",
               "budgets": {"native_input_tokens": 1536, "max_output_tokens": 96,
                           "report_serialized_bytes": 2600, "report_rows": 10,
                           "claim_serialized_bytes": 750, "claim_rows": 8},
               "status_counts": {name: {arm: Counter(row["status"] for row in group if row["arm"] == arm)
                                        for arm in ARMS} for name, group in groups.items()},
               "counts": {"primary_rows": primary_count, "control_rows": len(rows) - primary_count,
                          "typed_transfer_packets": len(transfer), "replayed_reports": len(tape["reports"]),
                          "valid_citations": sum(len(row["citations"]) for row in rows),
                          "visible_proposals": sum(len(row["available_proposals"]) for row in rows)},
               "artifacts": {name: digest(args.output / name) for name in files}}
    seal(args.output / "receipt.json", wire(receipt))
    print(wire(receipt).decode(), end="")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cohort", choices=COHORTS)
    parser.add_argument("source_id", choices=read_json(HERE / "sources.json"))
    parser.add_argument("earlier", type=Path)
    parser.add_argument("roster", type=Path)
    parser.add_argument("controls", type=Path)
    parser.add_argument("context", type=Path)
    parser.add_argument("world", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    compare(args)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        sys.exit(f"publisher comparison: {error}")
