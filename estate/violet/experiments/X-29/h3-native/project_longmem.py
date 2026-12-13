"""Extract the allowed development fields from pinned LongMemEval v1 cleaned S."""

from argparse import ArgumentParser
from hashlib import file_digest
import json
from pathlib import Path

SOURCE_BYTES = 277_383_467
SOURCE_SHA256 = "d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442"


def project_root(row):
    sessions = []
    for timestamp, turns in zip(row["haystack_dates"], row["haystack_sessions"], strict=True):
        sessions.append((timestamp, [
            {"role": turn["role"], "content": turn["content"]} for turn in turns
        ]))
    # The published timestamps use a fixed-width calendar/time prefix.
    # Python's stable sort preserves recorded source order for equal dates.
    if any(not isinstance(date, str) or not date for date, _ in sessions):
        raise ValueError("non-text or empty session timestamp")
    sessions.sort(key=lambda session: session[0])
    return {
        "question_id": row["question_id"],
        "question": row["question"],
        "haystack_dates": [date for date, _ in sessions],
        "haystack_sessions": [turns for _, turns in sessions],
    }


def load_source(args):
    ids = args.development_ids.read_text().splitlines()
    if not ids or "" in ids or len(ids) != len(set(ids)):
        raise ValueError("expected distinct custodian-provided source IDs")
    expected = set(ids)
    with args.source.open("rb") as stream:
        if (args.source.stat().st_size != SOURCE_BYTES
                or file_digest(stream, "sha256").hexdigest() != SOURCE_SHA256):
            raise ValueError("cleaned S source bytes do not match the published release")
        stream.seek(0)
        roots = {}
        for row in json.load(stream):
            root = row["question_id"]
            if root in expected:
                if root in roots:
                    raise ValueError("duplicate requested question ID in release")
                roots[root] = project_root(row)
    if set(roots) != expected:
        raise ValueError("development selection contains an unknown source ID")
    return [roots[root] for root in ids]


def load_custody(args):
    fields = {"id", "question", "question_date", "haystack_dates", "haystack_sessions"}
    projected = []
    with args.custody.open("rb") as stream:
        for line in stream:
            row = json.loads(line)
            if not isinstance(row, dict) or set(row) != fields:
                raise ValueError("unexpected field in the custody projection")
            for session in row["haystack_sessions"]:
                for turn in session:
                    if not isinstance(turn, dict) or set(turn) != {"role", "content"}:
                        raise ValueError("custody projection contains an unexpected turn field")
            projected.append(project_root({**row, "question_id": row["id"]}))
    return projected


def main():
    parser = ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    from_source = commands.add_parser("source")
    from_source.add_argument("source", type=Path)
    from_source.add_argument("development_ids", type=Path)
    from_source.add_argument("output", type=Path)
    from_source.set_defaults(load=load_source)
    from_custody = commands.add_parser("custody")
    from_custody.add_argument("custody", type=Path)
    from_custody.add_argument("output", type=Path)
    from_custody.set_defaults(load=load_custody)
    args = parser.parse_args()
    roots = args.load(args)
    with args.output.open("x", encoding="utf-8") as stream:
        json.dump(roots, stream, ensure_ascii=False, separators=(",", ":"))
        stream.write("\n")
    args.output.chmod(0o400)


if __name__ == "__main__":
    main()
