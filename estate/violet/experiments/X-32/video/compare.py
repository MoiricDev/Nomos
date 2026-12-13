#!/usr/bin/env python3
"""Run the matched X-32 answer comparison from frozen video inputs."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
EXPERIMENTS = HERE.parents[1]
sys.path[:0] = [str(HERE.parent), str(EXPERIMENTS / "X-30/media")]

from inference import inference
from media import digest, seal, verify, wire
from reason import generated_json, rows_by_time, semantic_reports, strict_decode

FILMS = strict_decode((HERE / "sources.json").read_bytes())["films"]
SPAN_FIELDS = ("source_id", "media_sha256", "start_ms", "end_ms", "modality", "text")
ROSTER_FIELDS = {"case_id", "source_id", "prompt", "cutoff_ms", "withheld_ms", "pair_id"}
ARMS = ("flat", "checked")
PROPOSER = "qwen_video_claim"
VERIFIER = "video_source_card"
RESULT_FILES = ("claim-checks.jsonl", "comparison.jsonl", "luna.jsonl", "packets.jsonl", "snapshot.json", "requests.json")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_frozen(path, expected):
    raw = path.read_bytes()
    require(sha256(raw).hexdigest() == expected, f"frozen input digest differs for {path.name}")
    return raw


def jsonl(raw):
    return [strict_decode(line) for line in raw.splitlines()]


def write_rows(path, rows):
    seal(path, b"".join(wire(row) for row in rows))


def span(row):
    return {key: row[key] for key in SPAN_FIELDS}


def overlap(left, right):
    return left[0] < right[1] and right[0] < left[1]


def interval(row):
    return row["start_ms"], row["end_ms"]


def available(row, case):
    return (row["source_id"] == case["source_id"] and row["end_ms"] <= case["cutoff_ms"]
            and not any(overlap(interval(row), held) for held in case["withheld_ms"]))


def identifier(text):
    return isinstance(text, str) and re.fullmatch(r"[a-zA-Z0-9_.-]{1,80}", text) is not None


def load_roster(raw, source_id):
    cases = jsonl(raw)
    require(len(cases) == 24 and all(set(case) == ROSTER_FIELDS for case in cases), "invalid transfer roster size or fields")
    require(all(identifier(case["case_id"]) and identifier(case["pair_id"]) and
                isinstance(case["prompt"], str) and 1 <= len(case["prompt"].encode()) <= 800
                and case["source_id"] in FILMS and type(case["cutoff_ms"]) is int
                and 0 < case["cutoff_ms"] <= FILMS[case["source_id"]]["duration_ms"]
                and isinstance(case["withheld_ms"], list) and len(case["withheld_ms"]) <= 8
                and all(isinstance(x, list) and len(x) == 2 and all(type(y) is int for y in x)
                        and 0 <= x[0] < x[1] <= case["cutoff_ms"] for x in case["withheld_ms"])
                for case in cases), "invalid time, identifier or question in roster")
    require(len({case["case_id"] for case in cases}) == 24, "duplicate transfer case")
    for film in FILMS:
        pairs = Counter(case["pair_id"] for case in cases if case["source_id"] == film)
        require(sorted(pairs.values()) == [2, 2, 2, 2], f"expected four pairs for {film}")
    return [case for case in cases if case["source_id"] == source_id]


def load_cards(raw, source_id):
    cards = jsonl(raw)
    require(1 <= len(cards) <= 30 and all(set(card) == {*SPAN_FIELDS, "id", "claims"} for card in cards),
            "invalid trusted card count or fields")
    require(all(identifier(card["id"]) for card in cards)
            and len({card["id"] for card in cards}) == len(cards), "invalid or duplicate trusted card ID")
    for card in cards:
        config = FILMS.get(card["source_id"])
        require(config and card["media_sha256"] == config["media_sha256"]
                and type(card["start_ms"]) is int and type(card["end_ms"]) is int
                and 0 <= card["start_ms"] < card["end_ms"] <= config["duration_ms"]
                and card["modality"] in {"speech", "vision"} and isinstance(card["text"], str)
                and 1 <= len(card["text"].encode()) <= 520 and isinstance(card["claims"], list)
                and 1 <= len(card["claims"]) <= 6, "invalid trusted card source or span")
    selected = [card for card in cards if card["source_id"] == source_id]
    require(selected, "no trusted source cards enrolled for film")
    return selected


def validate_captions(cards, source_dir):
    source_id = cards[0]["source_id"]
    raw = read_frozen(source_dir / "captions.en.vtt", FILMS[source_id]["captions_sha256"])
    stamp = r"(\d{2}:\d{2}:\d{2}\.\d{3})"

    def clock(value):
        hours, minutes, seconds, millis = map(int, re.split(r"[:.]", value))
        return ((hours * 60 + minutes) * 60 + seconds) * 1000 + millis

    cues = []
    for block in raw.decode().split("\n\n"):
        match = re.fullmatch(stamp + " --> " + stamp + r"[^\n]*\n(.+)", block.strip(), flags=re.DOTALL)
        if match:
            cues.append((clock(match[1]), clock(match[2]), " ".join(match[3].split())))
    for card in cards:
        if card["modality"] == "speech":
            selected = [(lo, hi, text) for lo, hi, text in cues if card["start_ms"] <= lo < hi <= card["end_ms"]]
            require(selected and (selected[0][0], selected[-1][1]) == interval(card)
                    and " ".join(card["text"].split()) in " ".join(text for _, _, text in selected),
                    f'{card["id"]} does not match the pinned timed caption excerpt')


def native_reports(root, source_id, expected_observation, cutoff_ms):
    config = FILMS[source_id]
    source = strict_decode((root / "source.json").read_bytes())
    projected_path = root / "projection.json"
    projection = strict_decode(projected_path.read_bytes())
    full = strict_decode((root / "full-projection.json").read_bytes())
    coverage = strict_decode((root / "coverage.json").read_bytes())
    observations = strict_decode(read_frozen(root / "native/observations.json", expected_observation))
    require((source["id"], source["media_sha256"], source["source_url"]) ==
            (source_id, config["media_sha256"], config["source_url"]), "unexpected source manifest")
    require((full["episode"], full["media_sha256"], full["duration_ms"]) ==
            (source_id, config["media_sha256"], config["duration_ms"])
            and full == {**projection, "duration_ms": full["duration_ms"], "windows": full["windows"]}
            and projection["windows"] == full["windows"][:len(projection["windows"])]
            and cutoff_ms <= projection["duration_ms"]
            and coverage["semantically_observed_until_ms"] == projection["duration_ms"]
            and coverage["complete_for_prefix"] and coverage["counts"] == observations["counts"]
            and observations["projection_sha256"] == digest(projected_path), "unexpected projection or coverage binding")
    require(all(item["intake_only"] and not item["synthetic"] and item["episode"] == source_id
                for item in (projection, observations)), "unexpected observation source")
    reports = []
    rows = rows_by_time(observations)
    require(rows and rows[-1]["end_ms"] == projection["duration_ms"], "incomplete observation timeline")
    for row, projected in zip(rows, projection["windows"], strict=True):
        require((row["start_ms"], row["end_ms"], row["source_window"], row["projection_status"]) ==
                (projected["start_ms"], projected["end_ms"], projected["id"], projected["status"]),
                "observation window differs from projection")
        observations_at_time, clocks = semantic_reports(row)
        for index, (report, (lo, hi)) in enumerate(zip(observations_at_time, clocks, strict=True)):
            require(row["start_ms"] <= lo < hi <= row["end_ms"], "invalid observation clock")
            if report["modality"] != "coverage":
                reports.append({"alias": f'{row["source_window"]}.{index}', "source_id": source_id,
                                "media_sha256": config["media_sha256"], "start_ms": lo, "end_ms": hi, **report})
    return reports


def proposals_plan(cases, cards, reports):
    plans = {}
    for card in cards:
        # Use perception that was admissible for at least one roster case with this card.
        # At answer time every report in the bundle must also survive that case's cutoff and mask.
        supporting = [report for report in reports if report["modality"] == card["modality"]
                      and overlap(interval(report), interval(card))
                      and any(available(card, case) and available(report, case) for case in cases)]
        require(len(supporting) <= 4, "trusted card overlaps too many model reports")
        for index, claim in enumerate(card["claims"]):
            identifier = f'video-{card["id"]}-{index}'
            plans[identifier] = {"card": card, "subject": claim["subject"], "reports": [span(r) for r in supporting]}
    return plans


def proposal_prompt(plan):
    display = [f'{r["start_ms"]}-{r["end_ms"]} ms: {r["text"]}' for r in plan["reports"]]
    return (
        'Read the video reports as evidence for one typed claim about the named subject. If unsupported output null.\n'
        'Return just JSON in one of these forms: ["q", "decimal value", "unit", ["conditions"]] or '
        '["r", "operation", {"parameter":"decimal value"}, "input unit", "output unit", ["conditions"]].\n'
        'Use decimal digits without commas, preserve units, and normalize large numbers (million = 1000000). '
        'For rules use affine with multiplier and offset, divide with divisor, scale with factor, add with constant, '
        'power with base, or reciprocal with numerator. Use integer for an integer unit. '
        'Record parity as odd or even. Include stated limits and approximation in conditions.\n'
        f'Subject: {plan["subject"]}\nReports:\n' + "\n".join(display)
    )


def parse_claim(generated, subject):
    try:
        decoded = generated_json(generated)
        if decoded is None:
            return None, False
        if isinstance(decoded, list) and len(decoded) == 4 and decoded[0] == "q":
            if type(decoded[1]) is int:
                decoded[1] = str(decoded[1])
            return {"kind": "quantity", "subject": subject, **dict(zip(("value", "unit", "conditions"), decoded[1:]))}, False
        if isinstance(decoded, list) and len(decoded) == 6 and decoded[0] == "r":
            fields = ("operation", "parameters", "input_unit", "output_unit", "conditions")
            if isinstance(decoded[2], dict):
                decoded[2] = {key: str(value) if type(value) is int else value for key, value in decoded[2].items()}
            return {"kind": "rule", "subject": subject, **dict(zip(fields, decoded[1:]))}, False
    except ValueError:
        pass
    return None, True


def check_claim(verifier, card, reports, proposal, malformed=False):
    request = {"card": {"id": card["id"], "span": span(card), "claims": card["claims"]},
               "reports": reports, "proposal": proposal, "malformed": malformed}
    response = subprocess.run([str(verifier)], input=wire(request), stdout=subprocess.PIPE, check=True, timeout=10)
    return strict_decode(response.stdout)


def model_request(identifier, prompt):
    require(len(prompt.encode()) <= 8192, "prompt exceeds the offline runner's byte budget")
    return {"id": identifier, "prompt": prompt, "max_new_tokens": 96}


def run_claims(store, plans, verifier, output):
    for identifier, plan in plans.items():
        input_sha = store.put(wire({"subject": plan["subject"], "reports": plan["reports"]}))
        card_sha = store.put(wire(plan["card"]))
        existing = store.snapshot()["cases"].get(identifier)
        if existing is None:
            store.admit(identifier, "video", input_sha, proposers=[PROPOSER], verifier=VERIFIER, dependencies=[card_sha])
        else:
            require(existing["input_sha256"] == input_sha and existing["dependencies"] == [card_sha],
                    "existing journal belongs to different video inputs")

    model_root = output / "proposal-model"
    model_root.mkdir(mode=0o700)
    model_effects = []

    def callback(effect):
        plan = plans[effect["case_id"]]
        if effect["role"] == "propose":
            row = None
            if plan["reports"]:
                effect_id = effect["id"]
                request = model_request(effect_id, proposal_prompt(plan))
                directory = model_root / sha256(effect_id.encode()).hexdigest()
                model_rows = inference("text", [request], directory)
                model_effects.append({"effect_id": effect_id, "run": directory.name,
                                      "receipt_sha256": digest(directory / "receipt.json")})
                row = model_rows[0] if model_rows else None
            if plan["reports"] and (row is None or row["status"] != "delivered"):
                return {"status": "unavailable", "reason": "qwen_proposal_unavailable", "output_sha256": None}
            claim, malformed = parse_claim(row["text"], plan["subject"]) if row else (None, False)
            proposal = {"claim": claim, "malformed": malformed, "model": row}
            return {"status": "delivered", "output_sha256": store.put(wire(proposal))}
        proposal = strict_decode(store.get(effect["input_sha256"]))
        try:
            receipt = check_claim(verifier, plan["card"], plan["reports"], proposal["claim"], proposal["malformed"])
        except (OSError, ValueError, subprocess.SubprocessError):
            return {"status": "unavailable", "verdict": "unknown", "reason": "video_source_checker_unavailable",
                    "output_sha256": None}
        return {"status": "delivered", "verdict": receipt["verdict"], "output_sha256": store.put(wire(receipt))}

    while True:
        pending = [effect for effect in store.pending() if effect["case_id"] in plans]
        if not pending:
            break
        for effect in pending:
            store.run(effect["id"], callback)

    snapshot = store.snapshot()
    require(not any(effect["case_id"] in plans for effect in snapshot["running"]), "video journal has a running effect")
    seal(model_root / "receipt.json", wire({"effects": model_effects}))
    checks = []
    for identifier, plan in plans.items():
        case = snapshot["cases"][identifier]
        status = case["resolution"]["status"]
        slot = case["slots"][0]
        proposal = ((slot["propose"] or {}).get("completion") or {}).get("output_sha256")
        verification = ((slot["verify"] or {}).get("completion") or {}).get("output_sha256")
        checks.append({"case_id": identifier, "card_id": plan["card"]["id"], "status": status,
                       "proposal": strict_decode(store.get(proposal)) if proposal else None,
                       "verification": strict_decode(store.get(verification)) if verification else None})
    return snapshot, checks


def words(text):
    return set(re.findall(r"[a-z0-9]+", text.lower()))


def answer_packet(case, cards, reports, checks):
    shared_cards = [{"alias": card["id"], **span(card)} for card in cards if available(card, case)]
    shared = [report for report in reports if available(report, case)]
    query = words(case["prompt"])

    def rank(report):
        card_support = any(report["modality"] == card["modality"] and overlap(interval(report), interval(card))
                           for card in shared_cards)
        return (not card_support, -len(query & words(report["text"])), -report["end_ms"], report["alias"])

    shared.sort(key=rank)
    used, size = [], 0
    for row in shared:
        candidate_size = len(row["text"].encode())
        if len(used) < 8 and size + candidate_size <= 2000:
            size += candidate_size
            used.append(row)
    shown = sorted(shared_cards + used, key=lambda row: (*interval(row), row["alias"]))
    source_aliases = {row["alias"] for row in shared_cards}
    shown_reports = [span(row) for row in used]
    checked = []
    for check in checks:
        verification = check["verification"]
        if check["status"] == "accepted" and verification is not None:
            accepted = verification["accepted"]
            if accepted["card_id"] in source_aliases and all(r in shown_reports for r in accepted["reports"]):
                checked.append({"cite": accepted["card_id"], **accepted["claim"]})
    return shown, checked


def answer_prompt(case, reports, checked):
    evidence = "\n".join(f'[{r["alias"]}] {r["modality"]} {r["start_ms"]}-{r["end_ms"]} ms: {r["text"]}' for r in reports)
    prefix = (
        'Answer using the video evidence below. Compute any requested transfer from the stated premises. '
        'Give a numeric string with no unit or explanation. List all evidence aliases you used. '
        'Return only JSON like {"answer":"17","evidence":["w0000.0"]}. '
        'If evidence is insufficient use {"answer":null,"evidence":[]}.\n'
        f'Question: {case["prompt"]}\nEvidence:\n{evidence}'
    )
    if checked:
        prefix += "\nChecked claims (cite the given evidence aliases):\n" + wire(checked).decode().rstrip()
    return prefix


def parse_answer(row, prompt, shown):
    result = {"status": "unavailable", "answer": None, "citations": [],
              "prompt_sha256": sha256(prompt.encode()).hexdigest(), "raw_response": None}
    if row is None or row["status"] != "delivered":
        return result
    result.update(status="invalid", raw_response=row["text"])
    try:
        response = generated_json(row["text"])
        require(isinstance(response, dict) and set(response) == {"answer", "evidence"}, "invalid answer shape")
        answer, aliases = response["answer"], response["evidence"]
        if type(answer) is int:
            answer = str(answer)
        indexed = {r["alias"]: r for r in shown}
        require(isinstance(aliases, list) and len(aliases) <= 6 and all(isinstance(a, str) and a in indexed for a in aliases)
                and len(set(aliases)) == len(aliases), "unknown or repeated evidence alias")
        if answer is None and not aliases:
            return result | {"status": "abstained"}
        require(isinstance(answer, str) and 1 <= len(answer.strip()) <= 128 and aliases, "invalid grounded answer")
        citations = [{key: indexed[alias][key] for key in ("alias", "source_id", "start_ms", "end_ms", "text")}
                     for alias in aliases]
        return result | {"status": "answered", "answer": answer.strip(), "citations": citations}
    except (TypeError, ValueError):
        return result


def compare(args):
    from host import Store

    cases = load_roster(read_frozen(args.roster, args.roster_sha256), args.source_id)
    cards = load_cards(read_frozen(args.cards, args.cards_sha256), args.source_id)
    validate_captions(cards, args.source_dir)
    reports = native_reports(args.observations, args.source_id, args.observations_sha256,
                             max(case["cutoff_ms"] for case in cases))
    args.output.mkdir(mode=0o700)
    store = Store(args.journal, args.core)
    initial = store.recover(confirmed_stopped=args.recover_stopped)
    require(not initial["running"], "recover the previous video worker before producing compared answers")
    plans = proposals_plan(cases, cards, reports)
    snapshot, checks = run_claims(store, plans, args.verifier, args.output)
    write_rows(args.output / "claim-checks.jsonl", checks)
    seal(args.output / "snapshot.json", wire(snapshot))
    requests, packets = [], {}
    for case in cases:
        shown, checked = answer_packet(case, cards, reports, checks)
        packets[case["case_id"]] = shown, {}
        for arm in ARMS:
            prompt = answer_prompt(case, shown, checked if arm == "checked" else [])
            request_id = f'{case["case_id"]}.{arm}'
            packets[case["case_id"]][1][arm] = prompt
            requests.append(model_request(request_id, prompt))
    seal(args.output / "requests.json", wire(requests))
    write_rows(args.output / "luna.jsonl", [{"id": case["case_id"], "source_id": case["source_id"],
                                            "prompt": packets[case["case_id"]][1]["checked"]} for case in cases])
    write_rows(args.output / "packets.jsonl", [{"case_id": case["case_id"], "shown": packets[case["case_id"]][0]}
                                               for case in cases])
    answers = {row["id"]: row for row in inference("text", requests, args.output / "answer-model")}
    results = []
    for case in cases:
        case_id = case["case_id"]
        shown, prompts = packets[case_id]
        arms = {arm: parse_answer(answers.get(f"{case_id}.{arm}"), prompts[arm], shown) for arm in ARMS}
        results.append({key: value for key, value in case.items() if key != "prompt"} | {"arms": arms})
    write_rows(args.output / "comparison.jsonl", results)
    paths = [args.output / name for name in RESULT_FILES]
    paths.extend(args.output.glob("*-model/receipt.json"))
    receipt = {"schema": 1, "source_id": args.source_id, "cases": len(cases),
               "roster_sha256": args.roster_sha256, "cards_sha256": args.cards_sha256,
               "observations_sha256": args.observations_sha256, "core_sha256": digest(args.core),
               "adapter_sha256": digest(Path(__file__)),
               "verifier_sha256": digest(args.verifier), "media_sha256": FILMS[args.source_id]["media_sha256"],
               "files": {str(path.relative_to(args.output)): digest(path) for path in paths}}
    seal(args.output / "result.json", wire(receipt))


def load_result(path, expected):
    receipt = strict_decode(read_frozen(path / "result.json", expected))
    require(receipt["schema"] == 1 and receipt["cases"] == 8 and receipt["source_id"] in FILMS, "invalid result seal")
    required = {*RESULT_FILES, "proposal-model/receipt.json", "answer-model/receipt.json"}
    require(set(receipt["files"]) == required, "incomplete or unexpected sealed result files")
    for name, expected_hash in receipt["files"].items():
        verify(path / name, expected_hash)
    proposals = strict_decode((path / "proposal-model/receipt.json").read_bytes())["effects"]
    for effect in proposals:
        require(effect["run"] == sha256(effect["effect_id"].encode()).hexdigest(), "invalid sealed model path")
        verify(path / "proposal-model" / effect["run"] / "receipt.json", effect["receipt_sha256"])
    rows = jsonl((path / "comparison.jsonl").read_bytes())
    require(len(rows) == 8 and all(row["source_id"] == receipt["source_id"] and set(row["arms"]) == set(ARMS)
                                   for row in rows), "invalid matched result")
    packets = jsonl((path / "packets.jsonl").read_bytes())
    hosted = jsonl((path / "luna.jsonl").read_bytes())
    requests = strict_decode((path / "requests.json").read_bytes())
    case_ids = [row["case_id"] for row in rows]
    require(len(set(case_ids)) == 8 and [packet["case_id"] for packet in packets] == case_ids
            and [item["id"] for item in hosted] == case_ids
            and all(item["source_id"] == receipt["source_id"] for item in hosted)
            and [request["id"] for request in requests] == [f"{case_id}.{arm}" for case_id in case_ids for arm in ARMS]
            and [item["prompt"] for item in hosted] == [request["prompt"] for request in requests[1::2]],
            "sealed prompts or packets differ from the comparison order")
    prompts = {request["id"]: request["prompt"] for request in requests}
    for row, packet in zip(rows, packets, strict=True):
        for arm in ARMS:
            answer = row["arms"][arm]
            output = {"status": "delivered", "text": answer["raw_response"]} if answer["raw_response"] is not None else None
            prompt = prompts[f'{row["case_id"]}.{arm}']
            require(parse_answer(output, prompt, packet["shown"]) == answer, "sealed answer differs from replay")
    return receipt, rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    run = commands.add_parser("run")
    run.add_argument("source_id", choices=FILMS)
    for name in ("roster", "cards", "source_dir", "observations", "core", "verifier", "journal", "output"):
        run.add_argument(name, type=Path)
    for name in ("roster", "cards", "observations"):
        run.add_argument(f"--{name}-sha256", required=True)
    run.add_argument("--recover-stopped", action="store_true",
                     help="reconcile orphaned effects after the earlier worker has stopped")
    replay = commands.add_parser("verify-result")
    replay.add_argument("result", type=Path)
    replay.add_argument("sha256")
    args = parser.parse_args()
    if args.command == "run":
        compare(args)
    else:
        receipt, _ = load_result(args.result, args.sha256)
        print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
