"""Apply two frozen unary rankings to the identical saved grammar proposal pools."""

import argparse
from hashlib import sha256
import json
from pathlib import Path


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n").encode()


def write_new(path, data):
    with path.open("xb") as stream:
        stream.write(data)
    path.chmod(0o400)


def load_results(result, arms):
    data = (result / "candidate.jsonl").read_bytes()
    identity = json.loads((result / "identity.json").read_bytes())
    digest = sha256(data).hexdigest()
    if digest != identity["candidate_sha256"]:
        raise ValueError("candidate stream changed")
    predictions = {}
    for row in map(json.loads, data.splitlines()):
        if row["arm"] not in arms:
            continue
        key = row["arm"], row["id"]
        if key in predictions or not row["pool"] or len(set(row["pool"])) != len(row["pool"]):
            raise ValueError("duplicate, empty or malformed frozen prediction")
        predictions[key] = row
    return predictions, digest, identity["inputs"]["cases_sha256"]


def reselect(output, inputs):
    predictions = []
    provenance = []
    ids = set()
    for fixed, original, diverse in inputs:
        baseline, baseline_hash, public_hash = load_results(fixed, ("grammar-8", "grammar-8-unary"))
        a, a_hash, original_public = load_results(original, ("unary-full",))
        b, b_hash, diverse_public = load_results(diverse, ("unary-full",))
        if len({public_hash, original_public, diverse_public}) != 1 or set(a) != set(b):
            raise ValueError("both fits must rank the same public block")
        block = {ident for arm, ident in baseline if arm == "grammar-8"}
        if not block or ids.intersection(block) or block != {ident for _, ident in a}:
            raise ValueError("comparison blocks must exactly cover distinct public IDs")
        for (arm, ident), row in baseline.items():
            if arm != "grammar-8":
                continue
            pool = set(row["pool"])
            if len(pool) != 8:
                raise ValueError("supplement requires the frozen eight grammar proposals")
            for name, ranks in (("original", a), ("diverse", b)):
                ranking = ranks["unary-full", ident]
                chosen = [mask for mask in ranking["pool"] if mask in pool]
                if set(chosen) != pool:
                    raise ValueError("selector omitted a frozen grammar proposal")
                if name == "original" and chosen != baseline["grammar-8-unary", ident]["pool"]:
                    raise ValueError("fresh original fit changed a frozen original prediction")
                predictions.append({"id": ident, "arm": f"grammar-8-unary-512-{name}",
                                    "pool": chosen, "elapsed_ms": ranking["elapsed_ms"]})
        ids.update(block)
        provenance.append({"public_sha256": public_hash, "frozen_proposals_sha256": baseline_hash,
                           "original_rankings_sha256": a_hash, "diverse_rankings_sha256": b_hash})
    if len(ids) != 32:
        raise ValueError("supplement requires both frozen 16-case development blocks")
    candidate = b"".join(map(encode, predictions))
    write_new(output / "candidate.jsonl", candidate)
    write_new(output / "candidate-identity.json", encode({
        "blocks": provenance, "cases": len(ids), "rows": len(predictions),
        "candidate_sha256": sha256(candidate).hexdigest(),
        "elapsed_ms_scope": "isolated warm full unary ranking, followed by fixed-pool filtering",
    }))


def tiny_inputs(output):
    ast = {"node": "binary", "op": {"fixed": "+"}, "left": {
        "node": "binary", "op": {"fixed": "*"}, "left": {"node": "value_slot", "slot": 0},
        "right": {"node": "x"},
    }, "right": {
        "node": "binary", "op": {"fixed": "-"}, "left": {"node": "value_slot", "slot": 1},
        "right": {"node": "value_slot", "slot": 2},
    }}
    case = {"ast": ast, "choices": [["0", "1"], ["1", "2"], ["0", "1"]],
            "template": "(({0} * x) + ({1} - {2}))",
            "public_examples": [{"x": 0, "y": y, "value": 2} for y in (-2, -1, 0, 1)]}
    projection = sha256(encode(case)[:-1]).digest()
    public_first, target = sorted(("010", "110"),
                                  key=lambda mask: sha256(projection + mask.encode()).digest())
    request = {"id": "composite-data-positive", "case": case}
    write_new(output / "public.jsonl", encode(request))
    write_new(output / "training.jsonl", encode({"request": request, "valid_bits": [target]}))
    write_new(output / "expected.json", encode({"public_first": public_first, "learned_first": target}))


def tiny_check(expected, result):
    ranks, digest, public_hash = load_results(result, ("public-full", "unary-full"))
    measured = {key: ranks[arm, "composite-data-positive"]["pool"][0] for key, arm in
                (("public_first", "public-full"), ("learned_first", "unary-full"))}
    if measured != json.loads(expected.read_bytes()) or measured["public_first"] == measured["learned_first"]:
        raise ValueError("tiny supervised fit did not resolve the intended public tie")
    print(encode({"passed": True, "first_masks": measured, "prediction_sha256": digest,
                  "public_sha256": public_hash}).decode(), end="")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="command", required=True)
    selection = modes.add_parser("reselect")
    selection.add_argument("output", type=Path)
    selection.add_argument("--block", type=Path, nargs=3, action="append", required=True)
    tiny = modes.add_parser("tiny-inputs")
    tiny.add_argument("output", type=Path)
    check = modes.add_parser("tiny-check")
    check.add_argument("expected", type=Path)
    check.add_argument("result", type=Path)
    args = parser.parse_args()
    if args.command == "reselect":
        reselect(args.output, args.block)
    elif args.command == "tiny-inputs":
        tiny_inputs(args.output)
    else:
        tiny_check(args.expected, args.result)


if __name__ == "__main__":
    main()
