"""Freeze the approved 16 answer-free flat public requests for a cold hosted pilot."""
import argparse
import json
from pathlib import Path

from run_lane import encode, file_hash, write_new

INSTRUCTIONS = {
    "conceptarc": (
        "Infer the grid rule from the training input-output examples. "
        "Apply it to all three test input grids. "
        "Return only a valid JSON array of the three output grids in test order."
    ),
    "cogs": (
        "Translate the sentence to the COGS indexed logical form. "
        "Use x _ i for the position of a variable's word, with zero-based indexing, "
        "and use proper names as constants. "
        "Use the released COGS predicate, argument role, definite noun, and conjunction notation. "
        "Return only the logical form."
    ),
    "cogent_raw_image": (
        "Answer the CLEVR question from the attached image. "
        "Return only the answer token, such as a number, yes, no, or an attribute value."
    ),
}


def read_rows(file):
    return [json.loads(line) for line in file.read_text().splitlines()]


def freeze(native, output, revision):
    requests = {
        (row["case"]["dataset"], row["id"]): row["case"]["evidence"]
        for row in read_rows(native / "requests.jsonl") if row["case"]["arm"] == "flat_off"
    }
    official = [row for row in read_rows(native / "keys.jsonl") if row["variant"] == "official_dev"]
    chosen = []
    for dataset in INSTRUCTIONS:
        candidates = [row for row in official if row["dataset"] == dataset]
        if dataset == "conceptarc":
            candidates.sort(key=lambda row: row["root"])
            chosen.extend(candidates[:4])
        elif dataset == "cogs":
            candidates.sort(key=lambda row: int(row["root"].split(":")[1]))
            chosen.extend(candidates[:4])
        else:
            for split in ("valA", "valB"):
                in_split = sorted((row for row in candidates if row["group"] == split), key=lambda row: row["root"])
                chosen.extend(in_split[:4])

    tasks = []
    for case in chosen:
        ident, dataset = case["id"], case["dataset"]
        evidence = requests[(dataset, ident)]
        visible = evidence if isinstance(evidence, str) else encode(evidence).decode().strip()
        prompt = f"{INSTRUCTIONS[dataset]}\n\n{visible}\n"
        if len(prompt.encode()) > 32768:
            raise ValueError("hosted request exceeds 32 KiB")
        result = {"id": ident, "dataset": dataset, "prompt": prompt}
        if dataset == "cogent_raw_image":
            image = native / "images" / f"{ident}.png"
            result["image_path"] = str(image)
            result["image_sha256"] = file_hash(image)
        tasks.append(result)

    if len(tasks) != 16 or len({task["id"] for task in tasks}) != 16:
        raise ValueError("approved public hosted stage requires 16 distinct roots")
    output.mkdir(mode=0o700)
    write_new(output / "requests.jsonl", b"".join(map(encode, tasks)))
    write_new(output / "identity.json", encode({
        "scope": "matched_public_native_flat_only",
        "source_revision": revision,
        "local_projection_sha256": file_hash(native / "requests.jsonl"),
        "manifest_sha256": file_hash(output / "requests.jsonl"),
        "calls": len(tasks),
        "request_byte_limit": 32768,
        "answer_byte_limit": 8192,
        "call_deadline_seconds": 120,
        "images_sha256": {task["id"]: task["image_sha256"] for task in tasks if "image_path" in task},
    }))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("native", type=lambda path: Path(path).resolve())
    parser.add_argument("output", type=Path)
    parser.add_argument("revision")
    args = parser.parse_args()
    freeze(args.native, args.output, args.revision)
