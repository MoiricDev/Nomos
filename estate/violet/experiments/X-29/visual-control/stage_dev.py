"""Project eight public CoGenT development units into candidate/answer views."""

from argparse import ArgumentParser
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
from zipfile import ZipFile


RELEASE = "CLEVR_CoGenT_v1.0"
SPLITS = ("valA", "valB")
DEVELOPMENT_IMAGES = range(4)
IMAGE_ARCHIVE_SHA256 = "f4aae453dceb4a190948948c45173d7f7c328fcd4e19c83297e08823164b90c3"


def json_line(row):
    return (json.dumps(row, sort_keys=True, ensure_ascii=False) + "\n").encode()


def write_new(path, data):
    with path.open("xb") as stream:
        stream.write(data)


def main():
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path)
    cli.add_argument("destination", type=Path)
    args = cli.parse_args()
    full = args.source / f"{RELEASE}.zip"
    metadata = args.source / f"{RELEASE}_no_images.zip"
    sidecar = full.with_suffix(".zip.sha256")
    if sidecar.read_text().split()[0] != IMAGE_ARCHIVE_SHA256:
        raise ValueError("expected prior-verified full image archive identity")
    args.destination.mkdir(mode=0o700)
    visible = args.destination / "input"
    visible.mkdir()
    keys = []
    inputs = []
    with ZipFile(full) as originals, ZipFile(metadata) as questions:
        for split in SPLITS:
            member = f"{RELEASE}/questions/CLEVR_{split}_questions.json"
            source_bytes = questions.read(member)
            if originals.read(member) != source_bytes:
                raise ValueError("image-archive and metadata questions differ")
            source_hash = sha256(source_bytes).hexdigest()
            official = json.loads(source_bytes)["questions"]
            selected = {}
            for question in official:
                idx = question["image_index"]
                if idx in DEVELOPMENT_IMAGES:
                    previous = selected.get(idx)
                    if previous is None or question["question_index"] < previous["question_index"]:
                        selected[idx] = question
            if set(selected) != set(DEVELOPMENT_IMAGES):
                raise ValueError("development frame is incomplete")
            for idx in DEVELOPMENT_IMAGES:
                question = selected[idx]
                case_id = f"case-{len(inputs):02}"
                filename = f"CLEVR_{split}_{idx:06}.png"
                if question["image_filename"] != filename:
                    raise ValueError("official question does not align with required original image")
                image_member = f"{RELEASE}/images/{split}/{filename}"
                image = originals.read(image_member)
                if not image.startswith(b"\x89PNG\r\n\x1a\n"):
                    raise ValueError("original image is not PNG")
                digest = sha256(image).hexdigest()
                write_new(visible / f"{case_id}.png", image)
                inputs.append({"id": case_id, "question": question["question"], "image_sha256": digest})
                keys.append(
                    {
                        "id": case_id,
                        "answer": question["answer"],
                        "source_split": split,
                        "image_member": image_member,
                        "image_index": idx,
                        "question_index": question["question_index"],
                        "source_questions_sha256": source_hash,
                    }
                )
        train_path = f"{RELEASE}/questions/CLEVR_trainA_questions.json"
        train_bytes = questions.read(train_path)
        counts = Counter(question["answer"] for question in json.loads(train_bytes)["questions"])
        top = min(counts, key=lambda answer: (-counts[answer], answer))
        prior = {
            "train_questions_sha256": sha256(train_bytes).hexdigest(),
            "rule": "Unconditional answer mode on official trainA; lexical tie break",
            "training_questions": sum(counts.values()),
            "answer": top,
            "count": counts[top],
            "answer_vocabulary": sorted(counts),
        }
    write_new(args.destination / "prior.json", json_line(prior))
    write_new(visible / "cases.jsonl", b"".join(map(json_line, inputs)))
    write_new(args.destination / "keys.jsonl", b"".join(map(json_line, keys)))


if __name__ == "__main__":
    main()
