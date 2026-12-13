"""Stage the first 16 rows in published split order before inference."""
import argparse
import json
from pathlib import Path


def write(path, items):
    with path.open("x") as output:
        for item in items:
            output.write(json.dumps(item, allow_nan=False) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=("prontoqa_boolean", "gsm8k_numeric"))
    parser.add_argument("source", type=Path)
    parser.add_argument("cases", type=Path)
    parser.add_argument("references", type=Path)
    args = parser.parse_args()
    if args.task == "prontoqa_boolean":
        rows = json.loads(args.source.read_text())[:16]
        answers = [{"True": True, "False": False}[row["answer"]] for row in rows]
    else:
        from pyarrow.parquet import ParquetFile

        rows = next(ParquetFile(args.source).iter_batches(batch_size=16)).to_pylist()
        answers = [float(row["answer"].rsplit("####", 1)[1].replace(",", "")) for row in rows]
    ids = [f"{args.task}-test-{index:03d}" for index in range(len(rows))]
    if len(ids) != 16:
        raise ValueError("published split has fewer than 16 rows")
    write(args.cases, ({"id": key, "case": {"kind": args.task, "question": row["question"]}} for key, row in zip(ids, rows)))
    write(args.references, ({"id": key, "answer": answer} for key, answer in zip(ids, answers)))


if __name__ == "__main__":
    main()
