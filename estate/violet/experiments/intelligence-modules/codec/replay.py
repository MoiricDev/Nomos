"""Independently recompute expression behavior and collisions from frozen decoder output."""
import argparse
import hashlib
import itertools
import json
from pathlib import Path
import re

SOURCES = {
    "x>0": lambda x, y: x > 0, "0<x": lambda x, y: 0 < x, "x>=0": lambda x, y: x >= 0,
    "x+y": lambda x, y: x + y, "y+x": lambda x, y: y + x, "x-y": lambda x, y: x - y,
}
DOMAIN = list(itertools.product(range(-4, 5), repeat=2))


def behavior(text):
    fn = SOURCES.get(re.sub(r"\s+", "", text))
    if fn is None:
        return None
    # Retain the result type. A truth value can compare equal to a Python integer.
    result = [fn(x, y) for x, y in DOMAIN]
    return (type(result[0]), result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    a = parser.parse_args().directory
    raw = (a / "native-01/raw.json").read_bytes()
    data = json.loads(raw)
    reported = json.loads((a / "result.json").read_bytes())
    rows = {r["id"]: r for r in data["rows"]}
    assert len(rows) == len(SOURCES) == len(data["rows"])
    assert {re.sub(r"\s+", "", r["source"]) for r in rows.values()} == set(SOURCES)
    levels = list(zip(*(r["levels"] for r in rows.values()), strict=True))
    valid, exact = [], []
    for width, group in zip(data["level_widths"], levels, strict=True):
        assert all(len(level["codes"]) == level["width"] == width for level in group)
        pairs = list(zip(rows.values(), group, strict=True))
        valid.append(sum(behavior(level["decoded_text"]) == behavior(r["source"]) and
                         not level["decoded_unknown_ids"] for r, level in pairs))
        exact.append(sum(level["decoded_text"] == r["source"] for r, level in pairs))
    assert reported["per_level_reconstruction_counts"] == {"behavior_preserved": valid, "byte_exact": exact}
    observed_pairs = set()
    residual, decoder = [], []
    for reported_pair in reported["pairs"]:
        aid, bid = reported_pair["ids"]
        left, right = rows[aid], rows[bid]
        observed_pairs.add(frozenset((aid, bid)))
        assert reported_pair["behavior_equal"] == (behavior(left["source"]) == behavior(right["source"]))
        matches = []
        for alevel, blevel in zip(left["levels"], right["levels"], strict=True):
            matches.append(alevel["codes"] == blevel["codes"])
            if matches[-1]:
                residual.append([aid, bid, alevel["width"]])
            if alevel["decoded_ids"] == blevel["decoded_ids"]:
                decoder.append([aid, bid, alevel["width"]])
        assert matches == reported_pair["level_code_equal"]
        assert [all(matches[:i+1]) for i in range(len(matches))] == reported_pair["cumulative_code_equal"]
        assert all(matches) == reported_pair["full_codes_equal"]
    assert observed_pairs == {frozenset(p) for p in itertools.combinations(rows, 2)}
    print(json.dumps({"raw_sha256": hashlib.sha256(raw).hexdigest(), "cases": len(rows),
                      "pairs": len(observed_pairs), "domain_pairs": len(DOMAIN),
                      "behavior_preserved": valid, "byte_exact": exact, "residual_matches": residual,
                      "decoded_vector_matches": decoder}, indent=2))


if __name__ == "__main__":
    main()
