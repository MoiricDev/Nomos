#!/usr/bin/env python3
"""Freeze and score the matched NExT-GQA development answer arms."""

import argparse
from collections import Counter
from hashlib import sha256
from importlib import import_module
from pathlib import Path
import re
import sys

from inference import VISION_PROMPT, X29, check_prediction
from media import MAX_DURATION_MS, digest, input_path, seal, wire

split = import_module("nextgqa-split-answer")
require = split.require

HERE = Path(__file__).resolve().parent
GPU = HERE.parents[1] / "X-31/gpu"
TEXT_PINS = X29 / "h2/qwen-instruct-pins.json"
COHORT_SCHEMA = "violet-nextgqa-directed-cohort-v1"
PROJECTION_SCHEMA = "violet-nextgqa-directed-vision-v1"
GPU_SCHEMA = "x30-nextgqa-directed-vision-receipt-v1"
CANDIDATE_SCHEMA = "violet-nextgqa-directed-candidate-v1"
SCORE_SCHEMA = "violet-nextgqa-directed-score-v1"
REPORT_ARMS = ("generic", "targeted")
VISION_ARMS = (*REPORT_ARMS, "direct")
TEXT_ARMS = (*REPORT_ARMS, "question_only")
ARMS = (*VISION_ARMS, "question_only")
WINDOWS = 4
GPU_GROUP = 4
SOURCE_ID = re.compile(r"[0-9]{1,32}")
CONTACT_FIELDS = {"id", "mode", "source_id", "case_id", "window_id", "start_ms", "end_ms",
                  "sample_ms", "file", "sha256", "bytes", "prompt"}
FIXED_ARTIFACTS = {"cohort.json", "projection.json", "vision/receipt.json", "vision/predictions.jsonl",
                   "answer-requests.json", "citation-requests.json", "reports.json", "responses.json"}
MODEL_ARTIFACT = re.compile(
    r"(?:(?:answer|citation)/(?:receipt\.json|predictions\.jsonl)|"
    r"(?:answer|citation|vision)/batch-[0-9]{4}\.(?:stdout|stderr))"
)


def hash_bytes(raw):
    return sha256(raw).hexdigest()


def is_digest(value):
    return isinstance(value, str) and split.DIGEST.fullmatch(value) is not None


def read_verified(path, expected):
    require(is_digest(expected), f"invalid expected hash: {path.name}")
    return split.verified_bytes(path, expected)


def cohort_sources(raw):
    cohort = split.exact_object(raw)
    require(split.exact_fields(cohort, {"schema", "sources"}) and cohort["schema"] == COHORT_SCHEMA
            and isinstance(cohort["sources"], list) and len(cohort["sources"]) == 2,
            "invalid development cohort")
    seen_sources, seen_media, seen_cases = set(), set(), set()
    for source in cohort["sources"]:
        require(split.exact_fields(source, {"source_id", "clock_ms", "media_file", "media_sha256", "questions"})
                and isinstance(source["source_id"], str) and SOURCE_ID.fullmatch(source["source_id"])
                and source["source_id"] not in seen_sources
                and type(source["clock_ms"]) is int and WINDOWS <= source["clock_ms"] <= MAX_DURATION_MS
                and isinstance(source["media_file"], str)
                and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,120}", source["media_file"])
                and is_digest(source["media_sha256"]) and source["media_sha256"] not in seen_media,
                "invalid or repeated source identity")
        seen_sources.add(source["source_id"])
        seen_media.add(source["media_sha256"])
        cases = split.question_roster(wire(source["questions"]), {"eligible_rows": 3})
        require(seen_cases.isdisjoint(case["id"] for case in cases), "repeated case identity across sources")
        seen_cases.update(case["id"] for case in cases)
    return cohort["sources"]


def projected_roster(sources):
    for mode in VISION_ARMS:
        for source_idx, source in enumerate(sources):
            clock = source["clock_ms"]
            cases = [None] if mode == "generic" else [case["id"] for case in source["questions"]]
            for case_id in cases:
                for window in range(WINDOWS):
                    yield {"mode": mode, "source_id": source["source_id"], "case_id": case_id,
                           "window_id": f"c{window}", "start_ms": window * clock // WINDOWS,
                           "end_ms": (window + 1) * clock // WINDOWS,
                           "file": f"c{source_idx * WINDOWS + window:04d}.png"}


def projection_rows(raw, cohort_sha, sources, contacts=None):
    projection = split.exact_object(raw)
    require(split.exact_fields(projection, {"schema", "cohort_sha256", "rows"})
            and projection["schema"] == PROJECTION_SCHEMA
            and projection["cohort_sha256"] == cohort_sha, "vision projection cohort differs")
    rows = projection["rows"]
    roster = list(projected_roster(sources))
    require(isinstance(rows, list) and len(rows) == len(roster), "incomplete matched vision roster")
    assets = {}
    for i, (row, expected) in enumerate(zip(rows, roster, strict=True)):
        ident = f"w{i:04d}"
        require(split.exact_fields(row, CONTACT_FIELDS) and row["id"] == ident
                and all(row[key] == value for key, value in expected.items())
                and type(row["start_ms"]) is int and type(row["end_ms"]) is int
                and type(row["bytes"]) is int and row["bytes"] > 0 and is_digest(row["sha256"])
                and split.nonempty_text(row["prompt"])
                and (row["mode"] != "generic" or row["prompt"] == VISION_PROMPT),
                f"unexpected matched contact: {ident}")
        samples = row["sample_ms"]
        require(isinstance(samples, list) and len(samples) == 4
                and all(type(tick) is int and row["start_ms"] <= tick < row["end_ms"] for tick in samples)
                and samples == sorted(samples), f"invalid contact samples: {ident}")
        asset = (row["sha256"], row["bytes"], samples)
        name = row["file"]
        if name in assets:
            require(assets[name] == asset, f"visual evidence differs across modes: {name}")
        elif contacts is not None:
            path = input_path(contacts, name)
            require(path.stat().st_size == row["bytes"], f"contact size differs: {name}")
            read_verified(path, row["sha256"])
        assets[name] = asset
    return rows


def gpu_requests(rows):
    return [{"id": row["id"], "prompt": row["prompt"], "sha256": row["sha256"],
             "file": f"/inputs/{row['id']}.png"} for row in rows]


def vision_evidence(directory, receipt_sha, rows, projection_sha, cohort_sha):
    require(not directory.is_symlink() and directory.is_dir(), "expected a regular vision directory")
    receipt_raw = read_verified(directory / "receipt.json", receipt_sha)
    receipt = split.exact_object(receipt_raw)
    requests = gpu_requests(rows)
    require(receipt.get("schema") == GPU_SCHEMA and receipt["experiment"] == "x30-nextgqa-directed-v1"
            and receipt["projection_sha256"] == projection_sha and receipt["cohort_sha256"] == cohort_sha
            and is_digest(receipt["registration_sha256"])
            and receipt["ordered_ids"] == [row["id"] for row in rows]
            and receipt["request_sha256"] == hash_bytes(wire(requests))
            and receipt["requested"] == receipt["admitted"] == len(rows),
            "GPU vision receipt differs from the matched roster")
    profile_raw = (GPU / "pilot.json").read_bytes()
    profile = split.exact_object(profile_raw)["cuda"]
    require(receipt["checkpoint"] == profile["checkpoint"]
            and receipt["runtime_sha256"] == hash_bytes(wire(profile))
            and receipt["pilot_profile_sha256"] == hash_bytes(profile_raw)
            and receipt["candidate_sha256"] == digest(GPU / "vision.py")
            and receipt["film_program_sha256"] == digest(GPU / "film.py")
            and receipt["film_config_sha256"] == digest(GPU / "film.json")
            and receipt["method"] == "split_vision" and receipt["batch_size"] == 2
            and receipt["evaluation_passes_per_group"] == ["cold", "warm"], "GPU vision profile differs")
    predictions_raw = read_verified(directory / "predictions.jsonl", receipt["predictions_sha256"])
    artifacts = {"receipt.json": receipt_raw, "predictions.jsonl": predictions_raw}
    batches = receipt["batches"]
    offsets = list(range(0, len(rows), GPU_GROUP))
    require([batch["offset"] for batch in batches] == offsets, "GPU batch roster differs")
    predictions = []
    for batch in batches:
        offset = batch["offset"]
        name = f"batch-{offset:04d}"
        for stream in ("stdout", "stderr"):
            stream_name = f"{name}.{stream}"
            artifacts[stream_name] = read_verified(directory / stream_name, batch[f"{stream}_sha256"])
        group = [split.exact_object(line) for line in artifacts[f"{name}.stdout"].splitlines()]
        require(batch["rows"] == len(group) == min(GPU_GROUP, len(rows) - offset), "GPU batch coverage differs")
        predictions.extend(group)
    require(predictions_raw == b"".join(map(wire, predictions)), "GPU predictions differ from frozen stdout")
    check_prediction(requests, predictions, "vision")
    for row in predictions:
        require(isinstance(row["text"], str) and row["device"] == "cuda"
                and row["method"] == receipt["method"] and row["batch_size"] == receipt["batch_size"]
                and isinstance(row["generated_token_ids"], list) and 0 < len(row["generated_token_ids"]) <= 40
                and all(type(token) is int and token >= 0 for token in row["generated_token_ids"]),
                f"invalid GPU vision prediction: {row['id']}")
    return receipt, {row["id"]: row for row in predictions}, artifacts


def observation_groups(rows, predictions):
    groups = {}
    for row in rows:
        group = (row["source_id"], row["case_id"], row["mode"])
        groups.setdefault(group, []).append({
            "alias": f"V{int(row['window_id'][1:]) + 1}", "prediction_id": row["id"],
            "window_id": row["window_id"], "source_id": row["source_id"],
            "start_ms": row["start_ms"], "end_ms": row["end_ms"],
            "modality": "vision", "text": predictions[row["id"]]["text"].strip(),
        })
    return groups


def direct_result(case, windows):
    choices = case["choices"]
    decisions = []
    for window in windows:
        # The pinned vision worker emits unmetered text. Apply the split answer grammar.
        status, answer = split.decode_answer(
            split.request(window["prediction_id"], case, []),
            {"status": "delivered", "text": window["text"]}, choices,
        )
        decisions.append({"alias": window["alias"], "window_id": window["window_id"],
                          "prediction_id": window["prediction_id"], "status": status, "answer": answer})
    votes = Counter(row["answer"] for row in decisions if row["answer"] is not None)
    winners = [answer for answer, count in votes.items() if count == max(votes.values())]
    winner = winners[0] if len(winners) == 1 else None
    supporting = [row["alias"] for row in decisions if winner is not None and row["answer"] == winner]
    for row in decisions:
        row["supports_selected"] = row["alias"] in supporting
    return {
        "answer_status": "answered" if winner is not None else "abstained", "answer": winner,
        "citation_status": "cited" if supporting else "not_requested", "citation": supporting[0] if supporting else None,
        "aggregation": "plurality" if winner is not None else "tie" if votes else "no_answer",
        "admitted_predictions": len(decisions), "admitted_answers": sum(votes.values()),
        "support_count": len(supporting), "votes": dict(votes), "windows": decisions,
    }


def replay(sources, observations, predict):
    contexts = []
    reports, results = [], []
    for source in sources:
        sid = source["source_id"]
        for case in source["questions"]:
            cid = case["id"]
            for arm in ARMS:
                result = {"id": f"{cid}.{arm}", "source_id": sid, "case_id": cid, "arm": arm}
                results.append(result)
                if arm == "direct":
                    result.update(direct_result(case, observations[(sid, cid, arm)]))
                    continue
                evidence = observations.get((sid, None if arm == "generic" else cid, arm), [])
                usable = [row for row in evidence if row["text"] not in ("", "NONE")]
                if arm in REPORT_ARMS:
                    reports.append({"source_id": sid, "case_id": cid, "arm": arm,
                                    "observations": len(evidence), "reports": usable})
                contexts.append((result, case, usable, split.request(result["id"], case, usable)))
    answers = predict("answer", [request for _, _, _, request in contexts])
    locators = []
    for result, case, evidence, request in contexts:
        status, answer = split.decode_answer(request, answers.get(result["id"]), case["choices"])
        result.update(answer_status=status, answer=answer, citation_status="not_requested", citation=None)
        if result["arm"] in REPORT_ARMS and answer is not None and evidence:
            locators.append((result, evidence, split.request(result["id"], case, evidence, answer)))
    citations = predict("citation", [request for _, _, request in locators])
    for result, evidence, request in locators:
        status, alias = split.decode_citation(request, citations.get(result["id"]), evidence)
        result.update(citation_status=status, citation=alias)
    return reports, results


def program_digests():
    files = (Path(__file__).resolve(), HERE / "nextgqa-split-answer.py", HERE / "inference.py",
             HERE / "media.py", HERE / "native.py", TEXT_PINS)
    return {path.name: digest(path) for path in files}


def text_pass_digests(artifacts):
    return {phase: hash_bytes(wire({name: value for name, value in artifacts.items()
                                    if name == f"{phase}-requests.json" or name.startswith(f"{phase}/")}))
            for phase in ("answer", "citation")}


def text_stage(directory, phase, requests, artifacts, *, run):
    predictions = split.stage(directory, phase, requests, artifacts, run=run)
    receipt = split.exact_object((directory / phase / "receipt.json").read_bytes())
    if "predictions_sha256" in receipt:
        pins = split.exact_object(TEXT_PINS.read_bytes())
        require(receipt["artifacts"] == {"revision": pins["revision"], **pins["files"]}
                and receipt["candidate_sha256"] == digest(HERE / "native.py"),
                f"pinned text inference differs: {phase}")
    return predictions


def run(cohort_path, cohort_sha, projection_path, projection_sha, vision_dir, vision_receipt_sha, output):
    cohort_raw = read_verified(cohort_path, cohort_sha)
    sources = cohort_sources(cohort_raw)
    projection_raw = read_verified(projection_path, projection_sha)
    rows = projection_rows(projection_raw, cohort_sha, sources, projection_path.parent)
    _, predictions, vision_files = vision_evidence(vision_dir, vision_receipt_sha, rows, projection_sha, cohort_sha)
    observations = observation_groups(rows, predictions)
    output.mkdir(mode=0o700)
    (output / "vision").mkdir(mode=0o700)
    seal(output / "cohort.json", cohort_raw)
    seal(output / "projection.json", projection_raw)
    for name, raw in vision_files.items():
        seal(output / "vision" / name, raw)
    artifacts = FIXED_ARTIFACTS | {f"vision/{name}" for name in vision_files}

    def predict(phase, requests):
        return text_stage(output, phase, requests, artifacts, run=True)

    reports, responses = replay(sources, observations, predict)
    seal(output / "reports.json", wire(reports))
    seal(output / "responses.json", wire(responses))
    listed = {name: digest(output / name) for name in artifacts}
    terminal = {"schema": CANDIDATE_SCHEMA, "cohort_sha256": cohort_sha, "projection_sha256": projection_sha,
                "vision_receipt_sha256": vision_receipt_sha, "programs": program_digests(),
                "text_pass_sha256": text_pass_digests(listed), "artifacts": listed}
    seal(output / "terminal.json", wire(terminal))
    return {"terminal_sha256": digest(output / "terminal.json"), **terminal}


def scoring_key(raw, sources):
    truth = split.exact_object(raw)
    require(isinstance(truth, list), "invalid scorer key")
    enrollment = {case["id"]: (source["source_id"], source["clock_ms"])
                  for source in sources for case in source["questions"]}
    keys = {}
    for row in truth:
        require(split.exact_fields(row, {"id", "source_id", "correct_choice", "intervals_ms"})
                and is_digest(row["id"]) and row["id"] in enrollment and row["id"] not in keys
                and row["source_id"] == enrollment[row["id"]][0]
                and type(row["correct_choice"]) is int and 0 <= row["correct_choice"] < len(split.CHOICES)
                and isinstance(row["intervals_ms"], list) and row["intervals_ms"]
                and all(isinstance(pair, list) and len(pair) == 2
                        and split.interval(*pair, enrollment[row["id"]][1]) for pair in row["intervals_ms"]),
                "invalid scorer key row or source clock")
        keys[row["id"]] = row
    require(keys.keys() == enrollment.keys(), "incomplete scorer key coverage")
    return keys


def metrics(responses, observations, keys):
    counts = {arm: {"enrolled": 0, "decoded": 0, "abstained": 0, "answers": Counter(),
                    "citations": Counter(), "correct": 0, "cited": 0, "positive_overlap": 0,
                    "iop_at_0_5": 0, "iou_at_0_5": 0,
                    "joint_answer_iop_at_0_5": 0, "joint_answer_iou_at_0_5": 0}
              for arm in ARMS}
    cases = []
    for row in responses:
        arm, cid, sid = row["arm"], row["case_id"], row["source_id"]
        key = keys[cid]
        correct = row["answer"] == split.CHOICES[key["correct_choice"]]
        citation = row["citation"]
        windows = observations.get((sid, None if arm == "generic" else cid, arm), [])
        report = next((window for window in windows if window["alias"] == citation), None)
        require(citation is None or report is not None, "citation differs from source window roster")
        positive, iop, iou = split.temporal_hits(report, key["intervals_ms"]) if report else (False, False, False)
        facts = {"decoded": row["answer_status"] == "answered", "abstained": row["answer_status"] == "abstained",
                 "correct": correct, "cited": report is not None, "positive_overlap": positive,
                 "iop_at_0_5": iop, "iou_at_0_5": iou,
                 "joint_answer_iop_at_0_5": correct and iop, "joint_answer_iou_at_0_5": correct and iou}
        outcome = counts[arm]
        outcome["enrolled"] += 1
        outcome["answers"][row["answer_status"]] += 1
        outcome["citations"][row["citation_status"]] += 1
        for name, value in facts.items():
            outcome[name] += value
        cases.append({"case_id": cid, "source_id": sid, "arm": arm,
                      "citation_window_id": report["window_id"] if report else None, **facts})
    return counts, cases


def architecture(vision, rows, reports, text_requests):
    return {
        "vision_revision": vision["checkpoint"]["revision"],
        "vision_weights_sha256": vision["checkpoint"]["model.safetensors"],
        "vision_evaluation_passes_per_group": vision["evaluation_passes_per_group"],
        "text_revision": split.exact_object(TEXT_PINS.read_bytes())["revision"], "text_budget": split.BUDGET,
        "arms": {arm: {
            "vision_windows_per_case": WINDOWS if arm in VISION_ARMS else 0,
            "vision_requests": sum(row["mode"] == arm for row in rows),
            "usable_reports_per_case": [len(row["reports"]) for row in reports if row["arm"] == arm],
            "text_answer_requests": sum(row["id"].endswith(f".{arm}") for row in text_requests["answer"]),
            "text_citation_requests": sum(row["id"].endswith(f".{arm}") for row in text_requests["citation"]),
        } for arm in ARMS},
        "direct_aggregation": "Unique plurality of decoded window replies, citing the earliest winning window",
    }


def score(candidate, terminal_sha, key_path, key_sha, output):
    terminal = split.exact_object(read_verified(candidate / "terminal.json", terminal_sha))
    require(split.exact_fields(terminal, {"schema", "cohort_sha256", "projection_sha256", "vision_receipt_sha256",
                                         "programs", "text_pass_sha256", "artifacts"})
            and terminal["schema"] == CANDIDATE_SCHEMA
            and terminal["programs"] == program_digests(), "invalid candidate terminal or runner identity")
    listed = terminal["artifacts"]
    require(isinstance(listed, dict) and FIXED_ARTIFACTS <= listed.keys()
            and all(name in FIXED_ARTIFACTS or MODEL_ARTIFACT.fullmatch(name) for name in listed),
            "unexpected candidate artifact roster")
    require(terminal["text_pass_sha256"] == text_pass_digests(listed), "text pass digests differ")
    require(all(not (candidate / phase).is_symlink() for phase in ("vision", "answer", "citation")),
            "symlinked candidate model artifacts")
    frozen = {name: read_verified(candidate / name, expected) for name, expected in listed.items()}
    require(hash_bytes(frozen["cohort.json"]) == terminal["cohort_sha256"]
            and hash_bytes(frozen["projection.json"]) == terminal["projection_sha256"]
            and hash_bytes(frozen["vision/receipt.json"]) == terminal["vision_receipt_sha256"],
            "candidate inputs differ from terminal identity")
    sources = cohort_sources(frozen["cohort.json"])
    rows = projection_rows(frozen["projection.json"], terminal["cohort_sha256"], sources)
    vision, predictions, vision_files = vision_evidence(candidate / "vision", terminal["vision_receipt_sha256"],
                                                        rows, terminal["projection_sha256"], terminal["cohort_sha256"])
    observations = observation_groups(rows, predictions)
    artifacts = FIXED_ARTIFACTS | {f"vision/{name}" for name in vision_files}
    text_requests = {}

    def predict(phase, requests):
        text_requests[phase] = requests
        return text_stage(candidate, phase, requests, artifacts, run=False)

    reports, responses = replay(sources, observations, predict)
    require(artifacts == listed.keys(), "incomplete frozen artifact roster")
    require(frozen["reports.json"] == wire(reports) and frozen["responses.json"] == wire(responses),
            "candidate responses or report evidence differ on replay")
    keys = scoring_key(read_verified(key_path, key_sha), sources)
    counts, cases = metrics(responses, observations, keys)
    result = {"schema": SCORE_SCHEMA, "scope": "development", "terminal_sha256": terminal_sha,
              "scorer_key_sha256": key_sha, "scorer_sha256": digest(Path(__file__)),
              "arms": counts, "cases": cases, "architecture_comparison": architecture(vision, rows, reports, text_requests)}
    seal(output, wire(result))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    runner = commands.add_parser("run")
    runner.add_argument("cohort", type=Path)
    runner.add_argument("cohort_sha256")
    runner.add_argument("projection", type=Path, help="projection manifest.json next to its contact PNGs")
    runner.add_argument("projection_sha256")
    runner.add_argument("vision", type=Path, help="sealed GPU receipt, predictions, and batch streams directory")
    runner.add_argument("vision_receipt_sha256")
    runner.add_argument("output", type=Path)
    grader = commands.add_parser("score")
    grader.add_argument("candidate", type=Path)
    grader.add_argument("terminal_sha256")
    grader.add_argument("key", type=Path)
    grader.add_argument("key_sha256")
    grader.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.command == "run":
        result = run(args.cohort, args.cohort_sha256, args.projection, args.projection_sha256,
                     args.vision, args.vision_receipt_sha256, args.output)
    else:
        result = score(args.candidate, args.terminal_sha256, args.key, args.key_sha256, args.output)
    print(wire(result).decode(), end="")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, TypeError, ValueError) as error:
        sys.exit(str(error))
