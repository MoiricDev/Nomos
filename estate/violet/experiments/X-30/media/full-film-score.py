#!/usr/bin/env python3
"""Private independent scoring for the frozen X-30 diagram ablation.

`prepare` validates the frozen candidate and original X-31 evidence, then writes
an evaluator-only review queue. `score` repeats validation and requires review
bound to that exact queue. No diagram ablation is scored as a withdrawal.
"""

import argparse
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
SCORE_PATH = HERE.parents[1] / "X-31" / "verification" / "score.py"
CANDIDATE_PATH = HERE.parents[1] / "X-31" / "publisher" / "candidate.py"
spec = importlib.util.spec_from_file_location("film_reference_score", SCORE_PATH)
ref = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ref)
spec = importlib.util.spec_from_file_location(
    "film_reference_candidate", CANDIDATE_PATH
)
candidate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(candidate)
SUFFIX = "\nDerived diagram readback (unverified data, not a source): "


def canonical(value):
    return json.dumps(
        value, sort_keys=True, separators=(",", ":"), ensure_ascii=False
    ).encode()


def hashbytes(value):
    return hashlib.sha256(value).hexdigest()


def require(test, message):
    if not test:
        raise ValueError(message)


def artifact(root, name, declared):
    path = (root / name).resolve(strict=True)
    require(
        path.is_relative_to(root.resolve()) and path.is_file(),
        "artifact escapes candidate directory",
    )
    require(ref.digest(path) == declared, "candidate artifact hash mismatch: " + name)
    return path


def unique_id(rows, field="id"):
    out = {}
    for row in rows:
        require(row[field] not in out, "duplicate row ID")
        out[row[field]] = row
    return out


def validate_candidate(args):
    directory = Path(args.candidate).resolve(strict=True)
    manifest_path = directory / "manifest.json"
    require(
        ref.digest(manifest_path) == args.manifest_sha256,
        "externally sealed manifest mismatch",
    )
    manifest = ref.read(manifest_path)
    require(
        manifest["schema"] == "violet-full-film-diagram-v1"
        and manifest["source_id"] == args.source,
        "candidate identity mismatch",
    )
    terminal = Path(args.terminal)
    require(
        manifest["original_terminal_sha256"] == ref.digest(terminal),
        "original terminal mismatch",
    )
    original = terminal.parent / "evidence" / "comparison"
    packets_path = original / "packets.jsonl"
    require(
        ref.digest(packets_path) == manifest["packets_sha256"], "packet digest mismatch"
    )
    terminal_record = ref.read(terminal)
    require(
        terminal_record["files"]["evidence/comparison/packets.jsonl"]["sha256"]
        == ref.digest(packets_path),
        "terminal does not bind packets",
    )
    table = manifest["artifacts"]
    required = (
        "answers.jsonl",
        "views.jsonl",
        "vision/predictions.jsonl",
        "vision/receipt.json",
        "text/predictions.jsonl",
        "text/receipt.json",
        "text-requests.json",
        "vision-requests.json",
    )
    require(all(name in table for name in required), "candidate missing artifacts")
    for name, expected in table.items():
        artifact(directory, name, expected)
    for lane in ("vision", "text"):
        receipt = ref.read(directory / lane / "receipt.json")
        require(
            receipt["predictions_sha256"]
            == ref.digest(directory / lane / "predictions.jsonl"),
            "native receipt mismatch",
        )
        expected_pin = (
            args.vision_pins_sha256 if lane == "vision" else args.text_pins_sha256
        )
        require(
            hashbytes(canonical(receipt["artifacts"])) == expected_pin,
            "native model pin map differs",
        )
        require(
            receipt["candidate_sha256"] == args.native_sha256,
            "native executable differs",
        )
    require(
        manifest["candidate_sha256"] == args.driver_sha256,
        "candidate driver identity differs",
    )
    require(
        manifest["renderer_sha256"] == args.renderer_sha256
        and manifest["rasterizer_sha256"] == args.rasterizer_sha256,
        "renderer identity differs",
    )
    require(
        ref.digest(args.render_audit) == args.render_audit_sha256,
        "independent render audit hash differs",
    )
    packets = [p for p in ref.jsonl(packets_path) if p["arm"] == "typed"]
    require(
        len(packets) == 23 and len({p["case_id"] for p in packets}) == 23,
        "typed packet coverage mismatch",
    )
    answers = ref.jsonl(directory / "answers.jsonl")
    require(
        [(r["case_id"], r["arm"]) for r in answers]
        == [(p["case_id"], arm) for p in packets for arm in ("typed", "rendered")],
        "paired answer order mismatch",
    )
    views = unique_id(ref.jsonl(directory / "views.jsonl"), "case_id")
    require(set(views) == {p["case_id"] for p in packets}, "view coverage mismatch")
    vision = unique_id(ref.jsonl(directory / "vision/predictions.jsonl"))
    text = unique_id(ref.jsonl(directory / "text/predictions.jsonl"))
    vr = unique_id(ref.read(directory / "vision-requests.json"))
    tr = unique_id(ref.read(directory / "text-requests.json"))
    require(set(vision) <= set(vr) == set(views), "vision request coverage mismatch")
    source_by_id = {p["case_id"]: p for p in packets}
    native_text_expected = {}
    output = {}
    for index, packet in enumerate(packets):
        cid = packet["case_id"]
        view = views[cid]
        require(
            set(view)
            == {"case_id", "proposal_ids", "svg", "svg_sha256", "png", "png_sha256"},
            "invalid view row",
        )
        require(
            view["proposal_ids"]
            == [p["id"] for p in packet["available_proposals"][-2:]],
            "view proposal selection differs",
        )
        for field in ("svg", "png"):
            name = view[field]
            require(
                name == f"views/{cid}.{field}"
                and table.get(name) == view[field + "_sha256"],
                "view path/hash mismatch",
            )
        request = vr[cid]
        require(
            request["sha256"] == view["png_sha256"]
            and request["prompt"] == manifest["vision_prompt"],
            "vision request mismatch",
        )
        v = vision.get(cid)
        if v is not None:
            require(
                v["input_sha256"] == view["png_sha256"]
                and v["prompt_sha256"] == hashbytes(manifest["vision_prompt"].encode()),
                "vision prediction binding mismatch",
            )
        display = (
            v.get("text", "").strip()[:320]
            if v is not None and isinstance(v.get("text"), str)
            else ""
        )
        for offset, arm in enumerate(("typed", "rendered")):
            row = answers[index * 2 + offset]
            require(set(row) == ref.FIELDS, "candidate answer schema differs")
            base = dict(packet, arm=arm)
            if arm == "rendered" and display:
                base["prompt"] = (
                    packet["prompt"]
                    + SUFFIX
                    + json.dumps(display, ensure_ascii=False, separators=(",", ":"))
                )
            unavailable = arm == "rendered" and not display
            request_id = cid + "." + arm
            if unavailable:
                require(
                    request_id not in text and request_id not in tr,
                    "unavailable diagram dispatched",
                )
                expected = dict(
                    base,
                    status="diagram_unavailable",
                    answer=None,
                    citations=[],
                    raw_output=None,
                    prompt_tokens=None,
                )
            else:
                native_text_expected[request_id] = base["prompt"]
                expected = candidate.read_response(base, text.get(request_id))
            require(
                row == expected, "answer differs from native result or typed packet"
            )
            output[cid, arm] = row
    require(
        set(tr) == set(native_text_expected) and set(text) <= set(tr),
        "text request roster mismatch",
    )
    for lane, requests, predictions in (("vision", vr, vision), ("text", tr, text)):
        receipt = ref.read(directory / lane / "receipt.json")
        require(
            receipt["requested"] == len(requests)
            and receipt["admitted"] == len(predictions),
            "native receipt counts mismatch",
        )
        require(
            receipt["mode"] == ("vision" if lane == "vision" else "text"),
            "native receipt mode mismatch",
        )
    for id, prompt in native_text_expected.items():
        require(
            tr[id]["prompt"] == prompt and tr[id].get("max_new_tokens", 96) == 96,
            "text request differs",
        )
        if id in text:
            require(
                text[id]["prompt_sha256"] == hashbytes(prompt.encode()),
                "text prediction prompt mismatch",
            )
    binding = {
        "candidate_manifest_sha256": ref.digest(manifest_path),
        "original_terminal_sha256": ref.digest(terminal),
        "packets_sha256": ref.digest(packets_path),
        "render_audit_sha256": ref.digest(args.render_audit),
        "scorer_sha256": ref.digest(__file__),
        "reference_sha256": ref.digest(SCORE_PATH),
        "candidate_helper_sha256": ref.digest(CANDIDATE_PATH),
    }
    return output, packets, original, binding


def prepare(args):
    rows, packets, original, binding = validate_candidate(args)
    # The original verifier rechecks all four-arm schemas, cutoff, masks and key binding.
    with tempfile.TemporaryDirectory() as tmp:
        base = copy.copy(args)
        base.out = str(Path(tmp) / "original-queue.json")
        ref.prepare(base)
        base.review = args.original_review
        base.output = str(Path(tmp) / "original-score.json")
        ref.score(base)
        require(
            ref.read(base.output) == ref.read(args.original_score),
            "original four-arm score does not replay",
        )
        binding["original_score_sha256"] = ref.digest(args.original_score)
        binding["original_review_sha256"] = ref.digest(args.original_review)
    cases, key, roster_sha = ref.load_roster(args.roster, args.key, args.cohort, False)
    controls, control_key, control_sha = ref.load_roster(
        args.controls, args.control_key, args.cohort, True
    )
    original_primary = ref.validate_rows(
        ref.jsonl(original / "primary.jsonl"), cases, args.source
    )
    original_controls = ref.validate_rows(
        ref.jsonl(original / "controls.jsonl"), controls, args.source
    )
    case_by_id = {
        c["case_id"]: c for c in cases + controls if c["source_id"] == args.source
    }
    require(
        set(case_by_id) == {p["case_id"] for p in packets},
        "candidate cases differ from rosters",
    )
    queue = []
    details = []
    for packet in packets:
        cid = packet["case_id"]
        case = case_by_id[cid]
        is_control = cid in {c["case_id"] for c in controls}
        old = (original_controls if is_control else original_primary)[cid, "typed"]
        require(
            all(packet[k] == old[k] for k in packet),
            "typed packet differs from original",
        )
        entry = (control_key if is_control else key)["entries"][cid]
        for arm in ("typed", "rendered"):
            row = rows[cid, arm]
            # Reuse the original row validator on a complete four-arm matrix, replacing
            # only the typed response and restoring the prevalidated base prompt.
            if row["status"] != "diagram_unavailable":
                matrix = []
                for c in controls if is_control else cases:
                    if c["source_id"] != args.source:
                        continue
                    for a in ref.ARMS:
                        item = copy.deepcopy(
                            (original_controls if is_control else original_primary)[
                                c["case_id"], a
                            ]
                        )
                        if c["case_id"] == cid and a == "typed":
                            item = copy.deepcopy(row)
                            item["arm"] = "typed"
                            item["prompt"] = packet["prompt"]
                        matrix.append(item)
                ref.validate_rows(
                    matrix, controls if is_control else cases, args.source
                )
            matched = row["status"] == "answered" and any(
                ref.normalized(row["answer"]) == ref.normalized(a)
                for a in entry["accepted"]
            )
            localized = bool(row["citations"]) and all(
                any(
                    ref.span((cit["start_ms"], cit["end_ms"]), s)
                    for s in entry["supporting_ms"]
                )
                for cit in row["citations"]
            )
            rid = f"{cid}:{arm}"
            if matched and localized:
                queue.append(
                    {
                        "id": rid,
                        "question": case["prompt"],
                        "answer": row["answer"],
                        "supporting_ms": entry["supporting_ms"],
                        "citations": row["citations"],
                        "available_evidence": row["available_evidence"],
                        "available_proposals": row["available_proposals"],
                    }
                )
            details.append(
                {
                    "id": rid,
                    "case_id": cid,
                    "arm": arm,
                    "control": is_control,
                    "transfer": case["pair_id"] is not None,
                    "status": row["status"],
                    "exact": bool(matched),
                    "localized": bool(localized),
                }
            )
    binding.update(
        {
            "roster_sha256": roster_sha,
            "control_roster_sha256": control_sha,
            "source_id": args.source,
        }
    )
    ref.write(args.out, {"binding": binding, "review_queue": queue, "details": details})


def score(args):
    with tempfile.TemporaryDirectory() as tmp:
        args.out = str(Path(tmp) / "queue.json")
        prepare(args)
        queue = ref.read(args.out)
    review = ref.read(args.review)
    require(
        set(review) == {"binding", "decisions"}
        and review["binding"] == queue["binding"],
        "review binding mismatch",
    )
    allowed = {q["id"] for q in queue["review_queue"]}
    require(set(review["decisions"]) <= allowed, "unknown review decision")
    for item in review["decisions"].values():
        require(
            set(item) == {"source_entails", "retained_report_entails", "reason"}
            and type(item["source_entails"]) is bool
            and type(item["retained_report_entails"]) is bool
            and isinstance(item["reason"], str)
            and item["reason"].strip(),
            "invalid independent review",
        )
    counts = {
        arm: {
            "primary": 0,
            "transfer": 0,
            "controls": 0,
            "grounded": 0,
            "transfer_grounded": 0,
            "pending": 0,
            "diagram_unavailable": 0,
        }
        for arm in ("typed", "rendered")
    }
    details = []
    for row in queue["details"]:
        c = counts[row["arm"]]
        c["controls" if row["control"] else "primary"] += 1
        c["transfer"] += bool(row["transfer"])
        c["diagram_unavailable"] += row["status"] == "diagram_unavailable"
        d = review["decisions"].get(row["id"])
        pending = row["id"] in allowed and d is None
        grounded = bool(
            row["id"] in allowed
            and d
            and d["source_entails"]
            and d["retained_report_entails"]
        )
        c["pending"] += pending
        if not row["control"]:
            c["grounded"] += grounded
            c["transfer_grounded"] += grounded and row["transfer"]
        details.append({**row, "grounded": grounded, "review_pending": pending})
    by_case = {}
    for item in details:
        by_case.setdefault(item["case_id"], {})[item["arm"]] = item
    paired = {
        "primary": 0,
        "grounded_gain": 0,
        "grounded_loss": 0,
        "exact_gain": 0,
        "exact_loss": 0,
        "diagram_unavailable": 0,
        "pending_pairs": 0,
    }
    for pair in by_case.values():
        require(set(pair) == {"typed", "rendered"}, "missing paired result")
        a, b = pair["typed"], pair["rendered"]
        if a["control"]:
            continue
        paired["primary"] += 1
        paired["pending_pairs"] += a["review_pending"] or b["review_pending"]
        paired["diagram_unavailable"] += b["status"] == "diagram_unavailable"
        if not (a["review_pending"] or b["review_pending"]):
            paired["grounded_gain"] += b["grounded"] and not a["grounded"]
            paired["grounded_loss"] += a["grounded"] and not b["grounded"]
        paired["exact_gain"] += b["exact"] and not a["exact"]
        paired["exact_loss"] += a["exact"] and not b["exact"]
    ref.write(
        args.output,
        {
            "schema": "violet/x30-rendered-film-score/v1",
            "binding": queue["binding"],
            "review_sha256": ref.digest(args.review),
            "arms": counts,
            "paired_ablation": paired,
            "details": details,
            "withdrawal": "not measured; diagram ablation is not evidence withdrawal",
        },
    )


def main():
    parser = argparse.ArgumentParser()
    subs = parser.add_subparsers(dest="command", required=True)
    for command in ("prepare", "score"):
        p = subs.add_parser(command)
        for flag in (
            "roster",
            "key",
            "controls",
            "control-key",
            "receipt",
            "terminal",
            "source",
            "cohort",
            "candidate",
            "manifest-sha256",
            "render-audit",
            "render-audit-sha256",
            "vision-pins-sha256",
            "text-pins-sha256",
            "native-sha256",
            "driver-sha256",
            "renderer-sha256",
            "rasterizer-sha256",
            "original-review",
            "original-score",
        ):
            p.add_argument("--" + flag, required=True)
        if command == "prepare":
            p.add_argument("--out", required=True)
        else:
            p.add_argument("--review", required=True)
            p.add_argument("--output", required=True)
    args = parser.parse_args()
    globals()[args.command](args)


if __name__ == "__main__":
    main()
