"""Check exact lexical restoration against references after output freeze."""

import json
from pathlib import Path
import sys


def main():
    predictions, keys = [json.loads(Path(path).read_text()) for path in sys.argv[1:]]
    arms = ("direct", "one_step", "ddim")
    assert predictions.keys() == set(arms) and len(keys) == 8
    rows = []
    for index, key in enumerate(keys):
        tokens = key["tokens"]
        matches = {}
        for arm in arms:
            values = predictions[arm][index]
            assert len(values) == 64 and all(type(token) is int and 0 <= token < 821 for token in values)
            matches[arm] = sum(got == want for got, want in zip(values[1:len(tokens) + 1], tokens, strict=True))
        rows.append({"source_row": key["row"], "length": len(tokens), "token_matches": matches})
    result = {"units": len(rows), "lexical_tokens": sum(row["length"] for row in rows), "cases": rows}
    result["whole_exact"] = {arm: sum(row["token_matches"][arm] == row["length"] for row in rows)
                             for arm in arms}
    result["token_exact"] = {arm: sum(row["token_matches"][arm] for row in rows) for arm in arms}
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
