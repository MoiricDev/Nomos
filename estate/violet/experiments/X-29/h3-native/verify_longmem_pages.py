"""Verify candidate page boundaries and exact public history against custody JSONL."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path

FIELDS = ("session", "turn", "timestamp", "role", "source_id", "content")
PAGE_CAP = 32 * 1024 - 4 * 1024 - 1024


def packed(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


def verify_root(source, root, summary):
    flat_pages = sorted((root / "flat").glob("page-*.json"))
    structured_pages = sorted((root / "structured").glob("page-*.json"))
    if len(flat_pages) != summary["pages"] or len(structured_pages) != summary["pages"]:
        raise ValueError("page count differs from the receipt")
    events = []
    max_page = 0
    for index, (flat, structured) in enumerate(zip(flat_pages, structured_pages, strict=True)):
        if flat.name != f"page-{index:03}.json" or structured.name != flat.name:
            raise ValueError("paired page indices are not contiguous")
        flat_bytes, structured_bytes = flat.read_bytes(), structured.read_bytes()
        max_page = max(max_page, len(flat_bytes), len(structured_bytes))
        flat_rows, structured_rows = json.loads(flat_bytes), json.loads(structured_bytes)
        if not flat_rows or len(flat_rows) != len(structured_rows):
            raise ValueError("page membership differs between representations")
        for row, obj in zip(flat_rows, structured_rows, strict=True):
            if set(obj) != set(FIELDS) or row != [obj[key] for key in FIELDS]:
                raise ValueError("flat and structured evidence differ")
            events.append(row)
    if max_page > PAGE_CAP or max_page != summary["max_page_bytes"]:
        raise ValueError("observed page size differs from the checked allowance")

    sessions = sorted(enumerate(zip(source["haystack_dates"], source["haystack_sessions"], strict=True)),
                      key=lambda record: (record[1][0], record[0]))
    expected = []
    for session, (_, (date, turns)) in enumerate(sessions):
        for ordinal, turn in enumerate(turns):
            identifier = sha256(packed([source["id"], session, ordinal])).hexdigest()
            expected.append([session, ordinal, date, turn["role"], identifier, turn["content"]])
    if events != expected or len(events) != summary["turns"]:
        raise ValueError("candidate pages do not reconstruct the full chronological history")
    if json.loads((root / "query.json").read_bytes()) != {"question": source["question"]}:
        raise ValueError("candidate query differs from the question-only contract")
    canonical = sha256(b"".join(packed(row) + b"\n" for row in events)).hexdigest()
    if canonical != summary["ordered_records_sha256"]:
        raise ValueError("canonical evidence digest differs")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("custody", type=Path)
    parser.add_argument("pages", type=Path)
    args = parser.parse_args()
    source = args.custody.read_bytes()
    manifest = (args.pages / "admission.json").read_bytes()
    expected = [json.loads(line) for line in source.splitlines()]
    summaries = json.loads(manifest)["roots"]
    for index, (row, summary) in enumerate(zip(expected, summaries, strict=True)):
        root = f"root-{index:03}"
        if summary["root"] != root:
            raise ValueError("root order differs from custody projection")
        verify_root(row, args.pages / root, summary)
    print(json.dumps({
        "status": "passed", "roots": len(expected), "custody_sha256": sha256(source).hexdigest(),
        "admission_sha256": sha256(manifest).hexdigest(),
    }))


if __name__ == "__main__":
    main()
