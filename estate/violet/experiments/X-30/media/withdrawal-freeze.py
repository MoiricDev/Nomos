#!/usr/bin/env python3
"""Freeze four matched withdrawal arms from independently reviewed support."""

import argparse
from collections import Counter
from hashlib import sha256
from itertools import combinations
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "X-31/verification"))
from score import digest, normalized, read, render_prompt, span

from media import seal, wire

FILMS = ("3blue1brown", "kurzgesagt", "veritasium")
ARMS = ("full", "target_removed", "unrelated_removed", "prior")
TOKENIZER_DIR = Path("/data/violet/x29-runs/h2/source/qwen-1.5b")
PINS = HERE.parents[1] / "X-29/h2/qwen-instruct-pins.json"
MAX_INPUT_TOKENS = 1536
MAX_OUTPUT_TOKENS = 96


def require(condition, message):
    if not condition:
        raise ValueError(message)


def context_without(base, removed):
    reports = [row for row in base["available_evidence"] if row["alias"] not in removed]
    visible = {row["alias"] for row in reports}
    proposals = [row for row in base["available_proposals"] if set(row["evidence"]) <= visible]
    return {"available_evidence": reports, "available_proposals": proposals}


def make_arms(packet, question, support, token_count):
    all_aliases = [row["alias"] for row in packet["available_evidence"]]
    require(len(all_aliases) == len(set(all_aliases)) and 0 < len(support) <= len(all_aliases)
            and set(support) <= set(all_aliases), "support aliases outside the retained packet")
    unrelated = [alias for alias in all_aliases if alias not in support]
    if len(unrelated) < len(support):
        return None, "no_equal_count_foil"
    case = {"prompt": question}

    def arm(removed):
        context = context_without(packet, removed)
        prompt = render_prompt(case, context)
        return dict(context, prompt=prompt, prompt_tokens=token_count(prompt),
                    removed_aliases=[alias for alias in all_aliases if alias in removed])

    full, target = arm(set()), arm(support)
    require(full["prompt"] == packet["prompt"], "full prompt changed from the reviewed selector result")
    choices = (arm(set(combo)) for combo in combinations(unrelated, len(support)))
    foil = min(choices, key=lambda row: abs(row["prompt_tokens"] - target["prompt_tokens"]))
    arms = dict(zip(ARMS, (full, target, foil, arm(set(all_aliases))), strict=True))
    if any(value["prompt_tokens"] > MAX_INPUT_TOKENS for value in arms.values()):
        return None, "context_limit"
    return arms, None


def masks(entry, source, retained, token_count):
    if entry["preflight_exclusion"]:
        return None, entry["preflight_exclusion"]
    if not source["accepted"]:
        return None, "source_evidence_rejected"
    if not retained["accepted"]:
        return None, "retained_evidence_rejected"
    packet = entry["full_packet"]
    cutoff = packet["cutoff_ms"]
    require(source["answer_aliases"] and retained["answer_aliases"]
            and source["supporting_ms"] and all(0 <= a < b <= cutoff for a, b in source["supporting_ms"]),
            "positive review has no answer or valid source time")
    support = set(retained["supporting_report_aliases"])
    require(support and len(support) == len(retained["supporting_report_aliases"]),
            "positive review has missing or duplicate support")
    if not {normalized(x) for x in source["answer_aliases"]}.intersection(
            normalized(y) for y in retained["answer_aliases"]):
        return None, "independent_answer_aliases_do_not_overlap"
    if not any(span((r["start_ms"], r["end_ms"]), times)
               for r in packet["available_evidence"] if r["alias"] in support
               for times in source["supporting_ms"]):
        return None, "no_retained_citation_overlaps_source_support"
    return make_arms(packet, entry["nomination"]["question"], support, token_count)


def tokenizer():
    from transformers import AutoTokenizer

    pins = read(PINS)
    for name in ("config.json", "tokenizer.json", "tokenizer_config.json"):
        require(digest(TOKENIZER_DIR / name) == pins["files"][name], "tokenizer input differs")
    model = AutoTokenizer.from_pretrained(TOKENIZER_DIR, local_files_only=True, trust_remote_code=False)

    def count(prompt):
        content = model.apply_chat_template([{"role": "user", "content": prompt}],
                                            add_generation_prompt=True, tokenize=False)
        return len(model(content, add_special_tokens=False)["input_ids"])

    return count, pins["revision"]


def freeze(review, output):
    queues = {film: review / f"{film}-review-queue.json" for film in FILMS}
    queue_pins = {film: digest(path) for film, path in queues.items()}
    files = {label: review / f"{label}-assessment.json" for label in ("source", "retained")}
    assessments = {label: read(path) for label, path in files.items()}
    roster = [entry for film, queue in queues.items() for entry in read(queue)["queue"]]
    identities = {entry["nomination"]["id"] for entry in roster}
    require(len(identities) == len(roster) <= 24, "invalid nominated roster")
    for label, assessment in assessments.items():
        require(assessment["schema"] == f"violet-film-withdrawal-{label}-assessment-v1"
                and assessment["queue_sha256"] == queue_pins and set(assessment["cases"]) == identities,
                "review was for a different roster")
    token_count, revision = tokenizer()
    key, dispositions, requests, retained_cases = {}, {}, [], []
    for entry in roster:
        identity = entry["nomination"]["id"]
        source, retained = (assessments[label]["cases"][identity] for label in ("source", "retained"))
        arms, reason = masks(entry, source, retained, token_count)
        dispositions[identity] = reason or "enrolled"
        if arms is None:
            continue
        packet = entry["full_packet"]
        bound_arms = {}
        for arm, arm_packet in arms.items():
            prompt = arm_packet["prompt"]
            request = {"id": f"{identity}.{arm}", "prompt": prompt, "max_new_tokens": MAX_OUTPUT_TOKENS}
            requests.append(request)
            bound_arms[arm] = dict(arm_packet, prompt_sha256=sha256(prompt.encode()).hexdigest())
        key[identity] = {"accepted": source["answer_aliases"], "supporting_ms": source["supporting_ms"],
                         "verified_report_aliases": retained["supporting_report_aliases"]}
        retained_cases.append({"case_id": identity, "source_id": packet["source_id"],
                               "cutoff_ms": packet["cutoff_ms"], "arms": bound_arms})
    output.mkdir(mode=0o700)
    candidate, evaluation = output / "candidate", output / "evaluation"
    candidate.mkdir(mode=0o700)
    evaluation.mkdir(mode=0o700)
    request_path = candidate / "requests.json"
    seal(request_path, wire(requests))
    request_pin = digest(request_path)
    seal(evaluation / "key.json", wire({"candidate_requests_sha256": request_pin, "cases": key}))
    seal(evaluation / "roster.json", wire({"candidate_requests_sha256": request_pin, "cases": retained_cases,
                                          "nominations": dispositions}))
    seal(output / "commitment.json", wire({"schema": "violet-film-withdrawal-inputs-v1",
                                          "source_sha256": digest(Path(__file__)),
                                          "review_queues_sha256": queue_pins,
                                          "assessments_sha256": {label: digest(path) for label, path in files.items()},
                                          "tokenizer_revision": revision,
                                          "tokenizer_pins_sha256": digest(PINS),
                                          "candidate_requests_sha256": request_pin,
                                          "evaluation_roster_sha256": digest(evaluation / "roster.json"),
                                          "evaluation_key_sha256": digest(evaluation / "key.json"),
                                          "nominations": len(roster), "dispositions": Counter(dispositions.values()),
                                          "enrolled_by_film": Counter(row["source_id"] for row in retained_cases),
                                          "requests": len(requests)}))
    return output / "commitment.json"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("review", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    committed = freeze(args.review, args.output)
    print(digest(committed))


if __name__ == "__main__":
    main()
