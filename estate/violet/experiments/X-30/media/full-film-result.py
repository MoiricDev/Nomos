#!/usr/bin/env python3
"""Summarize the closed, independently reviewed creator-film comparison."""

import argparse
from collections import Counter, defaultdict
from hashlib import file_digest
import json
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
BASELINES = ("prior", "transcript", "flat", "typed")
ARMS = ("typed", "rendered")
SOURCES = ("3blue1brown", "kurzgesagt", "veritasium")


def require(condition, description):
    if not condition:
        raise ValueError(description)


def read(path):
    return json.loads(path.read_bytes())


def rows(path):
    return [json.loads(line) for line in path.read_bytes().splitlines()]


def sha(path):
    with path.open("rb") as file:
        return file_digest(file, "sha256").hexdigest()


def keyed(results):
    table = {(row["case_id"], row["arm"]): row for row in results}
    require(len(table) == len(results), "duplicate case and arm")
    return table


def tally(cases, grade, arm):
    details = [grade[case["case_id"], arm] for case in cases]
    transfers = [(row, case["pair_id"]) for row, case in zip(details, cases, strict=True)
                 if case["pair_id"] is not None]
    pairs = defaultdict(list)
    for row, group in transfers:
        pairs[group].append(row["grounded"])
    require(len(details) == 20 and len(transfers) == 8
            and sorted(map(len, pairs.values())) == [2, 2, 2, 2], "incomplete primary comparison")
    return {"exact": sum(row.get("exact", row.get("answer_exact")) for row in details),
            "grounded": sum(row["grounded"] for row in details),
            "transfer_grounded": sum(row["grounded"] for row, _ in transfers),
            "transfer_pairs_grounded": sum(all(choices) for choices in pairs.values())}


def reader_reuse(candidate, receipt):
    reads = rows(candidate / "vision/predictions.jsonl")
    requests = read(candidate / "vision-requests.json")
    text = {row["id"]: row["prompt"] for row in read(candidate / "text-requests.json")}
    by_id = {row["id"]: row for row in reads}
    require(len(by_id) == len(reads) and len(requests) == receipt["requested"]
            and len(reads) == receipt["admitted"], "inconsistent vision delivery")
    group = defaultdict(list)
    keys = []
    for request in requests:
        key = request["sha256"], request["prompt"]
        keys.append(key)
        group[key].append(by_id.get(request["id"]))
    disagree = incomplete = 0
    fixed_reads = {}
    for key, outputs in group.items():
        delivered = {row["text"] for row in outputs if row is not None}
        disagree += len(delivered) > 1
        incomplete += any(row is None for row in outputs)
        if len(delivered) == 1 and all(row is not None for row in outputs):
            fixed_reads[key] = next(iter(delivered))

    exact = replayable = 0
    for request, key in zip(requests, keys, strict=True):
        if key not in fixed_reads:
            continue
        replayable += 1
        case = request["id"]
        readback = fixed_reads[key].strip()[:320]
        expected = (text[case + ".typed"] + "\nDerived diagram readback (unverified data, not a source): "
                    + json.dumps(readback, ensure_ascii=False, separators=(",", ":"))) if readback else None
        exact += expected == text.get(case + ".rendered")
    request_batches = [keys[batch["offset"]:batch["offset"] + batch["requested"]]
                       for batch in receipt["batches"]]
    require([key for batch in request_batches for key in batch] == keys, "vision batch coverage differs")
    return {"original_requests": len(requests), "distinct_inputs": len(group),
            "distinct_inputs_within_batches": sum(len(set(batch)) for batch in request_batches),
            "groups_with_different_readbacks": disagree, "groups_with_missing_delivery": incomplete,
            "replayable_requests": replayable, "exact_downstream_prompt_replays": exact}


def film_result(run, archive, film):
    candidate = run / film
    verification = run / "verification"
    old = archive / "verification" / f"{film}-score.json"
    new = verification / f"{film}-score.json"
    audit_path = verification / f"{film}-raster-audit.json"
    receipt_path = run / "attempts" / f"{film}.worker.json"
    original = archive / "attempts" / f"x31-creator-{film}-cases-01"
    comparison = original / "evidence/comparison"
    manifest = candidate / "manifest.json"
    audit, historical, score, worker = map(read, (audit_path, old, new, receipt_path))
    require(worker["status"] == "passed" and worker["worker_exit"] == worker["service_exit"] == 0
            and score["binding"]["candidate_manifest_sha256"] == sha(manifest)
            and score["binding"]["original_score_sha256"] == sha(old)
            and score["binding"]["render_audit_sha256"] == sha(audit_path)
            and score["binding"]["original_terminal_sha256"] == sha(original / "terminal.json")
            and audit["candidate_manifest_sha256"] == sha(manifest)
            and audit["diagram_count"] == 23 and audit["all_rasters_reproduced"],
            "film evidence does not bind to completed artifacts")
    fresh_details = keyed(score["details"])
    old_details = keyed(historical["details"])
    require(not any(row["review_pending"] for row in fresh_details.values()),
            "independent entailment review is pending")
    require(not historical["pending_review"], "reference score is incomplete")
    packets = [row for row in rows(comparison / "packets.jsonl") if row["arm"] == "typed"]
    require(len(packets) == 23, "incomplete original packet roster")
    primary, controls = packets[:20], packets[20:]

    fresh = keyed(rows(candidate / "answers.jsonl"))
    old_typed = {row["case_id"]: row for row in rows(comparison / "primary.jsonl")
                 + rows(comparison / "controls.jsonl") if row["arm"] == "typed"}
    require(len(fresh) == 46 and len(old_typed) == 23, "missing answer rows")
    match_fields = ("status", "answer", "citations", "raw_output", "prompt_tokens")
    replays = sum(all(fresh[cid, "typed"][field] == old_typed[cid][field] for field in match_fields)
                  for cid in old_typed)
    paired_extra = [fresh[cid, "rendered"]["prompt_tokens"] - fresh[cid, "typed"]["prompt_tokens"]
                    for cid in old_typed if all(fresh[cid, arm]["prompt_tokens"] is not None for arm in ARMS)]
    fresh_primary = {arm: tally(primary, fresh_details, arm) for arm in ARMS}
    historical_primary = {arm: tally(primary, old_details, arm) for arm in BASELINES}
    routes = {"vision": read(candidate / "vision/receipt.json"), "text": read(candidate / "text/receipt.json")}
    evidence_counts = {arm: dict(Counter(fresh[packet["case_id"], arm]["status"] for packet in primary))
                       for arm in ARMS}
    outcomes = {
        "manifest_sha256": sha(manifest), "audit_sha256": sha(audit_path), "score_sha256": sha(new),
        "worker_receipt_sha256": sha(receipt_path), "source_revision": worker["source_revision"],
        "fresh_primary": fresh_primary, "historical_primary": historical_primary,
        "fresh_primary_statuses": evidence_counts, "paired_primary": score["paired_ablation"],
        "controls": {packet["case_id"].rsplit("-", 1)[-1]:
                     {arm: {field: fresh_details[packet["case_id"], arm][field]
                            for field in ("status", "grounded", "exact")} for arm in ARMS}
                     for packet in controls},
        "historical_withdrawal_eligible": historical["withdrawal"]["eligible"], "same_typed_replays": replays,
        "matched_prompt_overhead_tokens_median": median(paired_extra) if paired_extra else None,
        "matched_prompt_overhead_tokens_count": len(paired_extra),
        "max_prompt_tokens": {arm: max((fresh[cid, arm]["prompt_tokens"] or 0 for cid in old_typed), default=0)
                              for arm in ARMS},
        "distinct_rendered_images": len({row["png_sha256"] for row in audit["diagrams"]}),
        "reader_reuse": reader_reuse(candidate, routes["vision"]),
        "worker_wall_seconds": worker["elapsed_seconds"],
        "reader_inference_seconds": sum(batch["seconds"] for batch in routes["vision"]["batches"]),
        "paired_text_inference_seconds": sum(batch["seconds"] for batch in routes["text"]["batches"]),
        "raster_audit_render_seconds": audit["replay_render_ns"] / 1e9,
        "raster_audit_conversion_seconds": audit["replay_raster_ns"] / 1e9,
    }
    return outcomes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    parser.add_argument("historical", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    films = {film: film_result(args.run, args.historical, film) for film in SOURCES}
    require(len({movie["source_revision"] for movie in films.values()}) == 1,
            "matched film workers used different source revisions")
    gains = {}
    for label, section, arm in (("fresh_typed", "fresh_primary", "typed"),
                                ("historical_flat", "historical_primary", "flat")):
        differences = {film: entry["fresh_primary"]["rendered"]["transfer_grounded"]
                       - entry[section][arm]["transfer_grounded"] for film, entry in films.items()}
        gains[label] = {"paired_film_deltas": differences, "net": sum(differences.values()),
                        "films_with_gain": sum(value > 0 for value in differences.values())}
    result = {"schema": "violet-creator-film-diagram-result-v1", "films": films,
              "primary_question_count": 60, "transfer_question_count": 24, "control_case_count": 9,
              "transfer_gain": gains,
              "confirm_on_fresh_sources": all(value["net"] >= 3 and value["films_with_gain"] >= 2
                                              for value in gains.values())}
    with args.output.open("x") as output:
        json.dump(result, output, indent=2, sort_keys=True)
        output.write("\n")


if __name__ == "__main__":
    main()
