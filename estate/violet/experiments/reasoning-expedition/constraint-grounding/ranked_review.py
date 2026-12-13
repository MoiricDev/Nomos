"""Replace only the two review points while preserving the sealed typed rule drafts."""
from argparse import ArgumentParser
import json
from pathlib import Path

from model_judge import POINTS_SHA, decide_review, validated_bits
from model_prompts import CONTROLS, RULES, digest, new, verify, wire

PRIOR = {
    "review.requests.jsonl": "142fe7f00d0bafa50721b62e7f6f1730160ab924f898938de6d83a9a13188d7c",
    "mapping.json": "28d7dd74e649ac3be7e5eda1a53e4b759393592412124ed791a9b549e0fae225",
    "ranked-witnesses.json": "60e3466ed0eb6e24a84617284776e881ffa127351e069cd93218413eb13c5f32",
    "decisions.json": "0df040c081e89c1c287db0dc84124e0fa2c2e8bff7b59139f1162433f0d432a8",
}
LABELS = ["0", "1", "?"]
ARMS = ("self", "independent")


def read_prior(root, name):
    return verify(root / name, PRIOR[name])


def read_points(path):
    points = {}
    for row in verify(path, POINTS_SHA).decode().splitlines():
        ident, offset, context = row.split("\t")
        signature = context.split(" ")
        offset = int(offset)
        if not 0 < offset < len(signature) or ident in points:
            raise ValueError("invalid or duplicate point")
        points[ident] = f"{' '.join(signature[:offset])} # {' '.join(signature[offset:])}"
    return points


def substitution(request, job, ranked, points):
    if (request["id"] != job["id"] or request["choices"] != LABELS
            or job["arm"] not in ARMS):
        raise ValueError("sealed paired request roster changed")
    if job["case"] in CONTROLS:
        return request, job
    if job["slot"] not in (0, 1):
        raise ValueError("unexpected native point slot")
    before = "\n" + points[job["point"]]
    selected = ranked[job["case"]][job["slot"]]
    after = "\n" + points[selected]
    if request["prompt"].count(before) != 1:
        raise ValueError("request has no uniquely identified point passage")
    prompt = request["prompt"].replace(before, after, 1)
    return {**request, "prompt": prompt}, {**job, "point": selected}


def prepare(prior, points, output):
    registered = json.loads(read_prior(prior, "ranked-witnesses.json"))
    if registered["points_sha256"] != POINTS_SHA:
        raise ValueError("ranked witness domain differs")
    ranked = {case["id"]: case["points"] for case in registered["cases"]}
    if (set(ranked) != set(RULES) or len(registered["cases"]) != len(RULES)
            or any(len(values) != 2 or len(set(values)) != 2 for values in ranked.values())):
        raise ValueError("ranked witness roster changed")
    original = list(map(json.loads, read_prior(prior, "review.requests.jsonl").splitlines()))
    mapping = json.loads(read_prior(prior, "mapping.json"))
    if len(original) != 68 or len({row["id"] for row in original}) != 68:
        raise ValueError("incomplete registered review panel")
    requests, jobs = zip(*(substitution(request, job, ranked, points)
                          for request, job in zip(original, mapping["jobs"], strict=True)), strict=True)
    new(output / "review.requests.jsonl", b"".join(map(wire, requests)))
    new(output / "mapping.json", wire({**mapping, "jobs": jobs}))


def load_review(output, mapping_sha, responses_sha):
    mapping = json.loads(verify(output / "mapping.json", mapping_sha))
    requests = list(map(json.loads, (output / "review.requests.jsonl").read_bytes().splitlines()))
    responses = list(map(json.loads, verify(output / "report.labels.jsonl", responses_sha).splitlines()))
    if len(responses) != 68:
        raise ValueError("incomplete response roster")
    reviews = {}
    for job, request, response in zip(mapping["jobs"], requests, responses, strict=True):
        if (job["id"] != request["id"] or job["id"] != response["id"]
                or digest(request["prompt"].encode()) != response["prompt_sha256"]
                or response["text"] not in LABELS):
            raise ValueError("response does not bind to the ranked request")
        reviews.setdefault((job["case"], job["arm"]), []).append((job["point"], response["text"]))
    return reviews


def seal(prior, points, output, mapping_sha, responses_sha):
    original = json.loads(read_prior(prior, "decisions.json"))
    reviews = load_review(output, mapping_sha, responses_sha)
    for case in original["cases"]:
        expected = case["id"] + ".bits"
        if case["prediction"] != expected:
            raise ValueError("expected the sealed compiled draft")
        bits = validated_bits(verify(prior / "cir" / expected, case["prediction_sha256"]))
        prediction = dict(zip(points, bits, strict=True))
        for route in ARMS:
            routed = reviews.pop((case["id"], route))
            if len(routed) != 2 or len({point for point, _ in routed}) != 2:
                raise ValueError("incomplete or duplicate review points")
            decision = "hold_profile" if any(label == "?" for _, label in routed) else None
            values = {} if decision else {point: int(label) for point, label in routed}
            case["arms"][route] = decide_review(decision, values, prediction)
    if reviews:
        raise ValueError("unexpected review case")
    original.update(prior_decisions_sha256=PRIOR["decisions.json"], review_sha256=responses_sha,
                    ranked_witnesses_sha256=PRIOR["ranked-witnesses.json"], mapping_sha256=mapping_sha)
    result = wire(original)
    new(output / "decisions.json", result)
    print(digest(result))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("phase", choices=("prepare", "seal"))
    parser.add_argument("prior", type=Path)
    parser.add_argument("points", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--mapping-sha")
    parser.add_argument("--responses-sha")
    args = parser.parse_args()
    points = read_points(args.points)
    if args.phase == "prepare":
        prepare(args.prior, points, args.output)
    else:
        seal(args.prior, points, args.output, args.mapping_sha, args.responses_sha)
