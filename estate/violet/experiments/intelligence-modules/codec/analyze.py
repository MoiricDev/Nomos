"""Compare frozen Rust behavior and the observed representations."""

import argparse
from itertools import combinations, product
import json
from pathlib import Path
import re


DOMAIN = list(product(range(-4, 5), repeat=2))
EXPECTED = {
    ("positive", "reversed_positive"): 0,
    ("positive", "inclusive"): 9,
    ("reversed_positive", "inclusive"): 9,
    ("addition", "reversed_addition"): 0,
    ("addition", "subtraction"): 72,
    ("reversed_addition", "subtraction"): 72,
}
PATTERN = re.compile(r"\s*([xy0])\s*(>=|[<>+\-])\s*([xy0])\s*", re.ASCII)


def spelling(text):
    match = PATTERN.fullmatch(text)
    return match.groups() if match else None


def oracle_rows(path):
    result = {}
    for line in path.read_text().splitlines():
        case_id, result_type, values = line.split("\t")
        behavior = [int(value) for value in values.split(",")]
        assert len(behavior) == len(DOMAIN)
        assert result_type in {"bool", "i32"} and case_id not in result
        result[case_id] = (result_type, behavior)
    assert len(result) == 6
    return result



def behavior_pairs(oracle):
    pairs = []
    for (left, (lt, lvals)), (right, (rt, rvals)) in combinations(oracle.items(), 2):
        witnesses = [point for point, x, y in zip(DOMAIN, lvals, rvals, strict=True) if x != y]
        same_type = lt == rt
        if same_type:
            assert len(witnesses) == EXPECTED[(left, right)]
        pairs.append({
            "ids": [left, right],
            "same_result_type": same_type,
            "value_disagreements_after_bool_as_i32": len(witnesses),
            "first_value_disagreement": witnesses[0] if witnesses else None,
            "behavior_equal": same_type and not witnesses,
        })
    assert len(pairs) == 15
    return pairs

def compare(oracle, raw):
    rows = raw["rows"]
    assert [row["id"] for row in rows] == list(oracle)
    by_spelling = {spelling(row["source"]): row["id"] for row in rows}
    assert len(by_spelling) == len(rows) and None not in by_spelling
    for row in rows:
        expected = oracle[row["id"]]
        for level in row["levels"]:
            text = level["decoded_text"]
            match_id = None if level["decoded_unknown_ids"] else by_spelling.get(spelling(text))
            level["recognized_case_id"] = match_id
            level["behavior_preserved"] = match_id is not None and expected == oracle[match_id]
            level["byte_exact"] = text == row["source"]
    pairs = behavior_pairs(oracle)
    for pair, (a, b) in zip(pairs, combinations(rows, 2), strict=True):
        assert pair["ids"] == [a["id"], b["id"]]
        equal_by_level = [x["codes"] == y["codes"] for x, y in zip(a["levels"], b["levels"], strict=True)]
        af, bf = a["levels"][-1], b["levels"][-1]
        pair.update({
            "source_bytes_equal": a["source"] == b["source"],
            "pre_token_ids_equal": a["pre_token_ids"] == b["pre_token_ids"],
            "padded_token_ids_equal": a["padded_token_ids"] == b["padded_token_ids"],
            "level_code_equal": equal_by_level,
            "cumulative_code_equal": [all(equal_by_level[:i + 1]) for i in range(len(equal_by_level))],
            "full_codes_equal": all(equal_by_level),
            "finest_decoded_ids_equal": af["decoded_ids"] == bf["decoded_ids"],
            "finest_decoded_text_equal": af["decoded_text"] == bf["decoded_text"],
        })
    matched = [pair for pair in pairs if pair["same_result_type"]]
    widths = raw["level_widths"]
    per_level = {
        name: [sum(row["levels"][i][name] for row in rows) for i in range(len(widths))]
        for name in ["byte_exact", "behavior_preserved"]
    }
    return {
        "schema": "violet/x26-rust-ncm-codec/v1",
        "domain_pairs": len(DOMAIN),
        "cases": rows,
        "pairs": pairs,
        "matched_pairs": len(matched),
        "matched_equivalent": sum(p["behavior_equal"] for p in matched),
        "matched_distinct": sum(not p["behavior_equal"] for p in matched),
        "matched_distinct_full_code_collisions": sum(not p["behavior_equal"] and p["full_codes_equal"] for p in matched),
        "matched_distinct_finest_text_collisions": sum(not p["behavior_equal"] and p["finest_decoded_text_equal"] for p in matched),
        "per_level_reconstruction_counts": per_level,
        "level_widths": widths,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("oracle", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--raw", type=Path)
    args = parser.parse_args()
    oracle = oracle_rows(args.oracle)
    result = compare(oracle, json.loads(args.raw.read_bytes())) if args.raw else behavior_pairs(oracle)
    with args.output.open("x", encoding="utf-8") as stream:
        json.dump(result, stream, indent=2, sort_keys=True)
        stream.write("\n")


if __name__ == "__main__":
    main()
