"""Grade frozen public model outputs independently of inference."""

import json
import re
import sys
from pathlib import Path
from statistics import median


def main():
    keys = {row["id"]: row["answer"] for row in json.loads(Path(sys.argv[1]).read_text())}
    out = Path(sys.argv[2])
    outputs = out / "outputs.jsonl"
    rows = [json.loads(line) for line in outputs.read_text().splitlines()] if outputs.exists() else []
    if [row["id"] for row in rows] != list(keys)[:len(rows)]:
        raise ValueError("Unexpected IDs or order")
    matches = []
    for row in rows:
        text = row["text"].strip()
        answer = re.fullmatch(r"(?:\$\s*)?([-+]?[0-9]+(?:,[0-9]{3})*(?:\.0+)?)(?:\.)?", text)
        value = int(answer[1].replace(",", "").split(".")[0]) if answer else None
        expect = int(keys[row["id"]].replace(",", ""))
        matches.append({"id": row["id"], "valid_format": answer is not None, "correct": value == expect})
    warm = [row for row in rows if not row["first_request"]]
    print(json.dumps({
        "planned": len(keys), "completed": len(rows), "correct": sum(row["correct"] for row in matches),
        "valid_format": sum(row["valid_format"] for row in matches), "scores": matches,
        "cold_request_s": rows[0]["seconds"] if rows else None,
        "warm_request_s_median": median(row["seconds"] for row in warm) if warm else None,
        "warm_output_tokens_per_request_second": (
            sum(row["new_tokens"] for row in warm) / sum(row["seconds"] for row in warm)
            if warm and all(row["new_tokens"] is not None for row in warm) else None
        ),
    }, indent=2))


if __name__ == "__main__":
    main()
