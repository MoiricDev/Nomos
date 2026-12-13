"""Project the disjoint official H1 development roots; keep targets in a separate file."""
import argparse
import csv
from hashlib import sha256
import json
from pathlib import Path
import zipfile

from run_lane import ARMS, encode, write_new

ARCHIVE = "CLEVR_CoGenT_v1.0"
ATTRS = ["size", "color", "material", "shape"]
DIRECTIONS = ["left", "right", "front", "behind"]
PALETTE = [0, 4, 6, 1, 9, 3, 2, 8, 5, 7]


def make_frame(stage, output, n_cogs, variants):
    requests, key = [], []
    images = output / "images"
    output.mkdir(mode=0o700)
    images.mkdir(mode=0o700)

    def add(dataset, group, root, variant, flat, structured, target):
        ident = sha256(f"{dataset}:{root}:{variant}".encode()).hexdigest()[:24]
        key.append(dict(dataset=dataset, group=group, root=root, variant=variant, id=ident, gold=target))
        start = (len(key) - 1) % len(ARMS)
        for arm in ARMS[start:] + ARMS[:start]:
            requests.append(dict(id=ident, case=dict(
                dataset=dataset, arm=arm, evidence=structured if arm.startswith("structured") else flat)))
        return ident

    def arc(group, root, variant, train, queries, gold):
        def typed(grid):
            return {"rows": grid}
        add("conceptarc", group, root, variant, dict(train=train, test=queries), dict(
            demonstrations=[{k: typed(v) for k, v in pair.items()} for pair in train],
            queries=list(map(typed, queries))), gold)

    for relative in (stage / "arc-development-roots.txt").read_text().splitlines():
        file = stage / relative
        task = json.loads(file.read_text())
        queries = [q["input"] for q in task["test"]]
        gold = [q["output"] for q in task["test"]]
        arc(file.parent.name, relative, "official_dev", task["train"], queries, gold)
        if variants:
            def rename(grid):
                return [[PALETTE[p] for p in row] for row in grid]

            def reverse(grid):
                return [row[::-1] for row in grid]

            for name, transform in (("palette", rename), ("reverse", reverse)):
                examples = [{k: transform(v) for k, v in pair.items()} for pair in task["train"]]
                arc(file.parent.name, relative, name, examples, list(map(transform, queries)), list(map(transform, gold)))
    if variants:
        baseline_in = [[0, 2, 0], [0, 0, 2]]
        baseline_tests = [[[2, 0]], [[0], [2]], [[0, 2], [0, 2]]]
        arc("generated", "arc:shift", "noop", [dict(input=baseline_in, output=baseline_in)], baseline_tests, baseline_tests)
        recode = lambda grid: [[7 if pixel == 2 else pixel for pixel in row] for row in grid]
        arc("generated", "arc:shift", "changed_rule", [dict(input=baseline_in, output=recode(baseline_in))],
            baseline_tests, list(map(recode, baseline_tests)))

    def cogs(root, variant, sentence, gold, group="in_distribution"):
        add("cogs", group, root, variant, sentence, {"tokens": sentence.split()}, gold)

    with (stage / "COGS/data/dev.tsv").open(newline="") as stream:
        for index, (sentence, answer, group) in enumerate(csv.reader(stream, delimiter="\t")):
            if index >= n_cogs:
                break
            cogs(f"dev:{index}", "official_dev", sentence, answer, group)
            if variants:
                cogs(f"dev:{index}", "whitespace", sentence.replace(" ", "  "), answer, group)
    if variants:
        cogs("generated:cogs:touch", "noop", "Emma touched Liam .", "touch . agent ( x _ 1 , Emma ) AND touch . theme ( x _ 1 , Liam )", "generated")
        cogs("generated:cogs:touch", "passive", "Liam was touched by Emma .", "touch . theme ( x _ 2 , Liam ) AND touch . agent ( x _ 2 , Emma )", "generated")
        cogs("generated:cogs:touch", "role_swap", "Liam touched Emma .", "touch . agent ( x _ 1 , Liam ) AND touch . theme ( x _ 1 , Emma )", "generated")

    def cogent(scene, text, root, variant, target, split, png):
        relationships = {direction: scene["relationships"][direction] for direction in DIRECTIONS}
        objects = [{a: obj[a] for a in ATTRS} for obj in scene["objects"]]
        flat = {"question": text, "objects": [[obj[a] for a in ATTRS] for obj in objects],
                "relationships": relationships}
        typed = {"question": {"tokens": text.split()}, "objects": objects, "relationships": relationships}
        add("cogent_oracle_scene", split, root, variant, flat, typed, target)
        ident = add("cogent_raw_image", split, root, variant, text, {"tokens": text.split()}, target)
        write_new(images / f"{ident}.png", png)

    with (zipfile.ZipFile(stage / f"{ARCHIVE}_no_images.zip") as metadata,
          zipfile.ZipFile(stage / f"{ARCHIVE}.zip") as pixels):
        for split in ["valA", "valB"]:
            scenes = {s["image_index"]: s for s in json.loads(metadata.read(
                f"{ARCHIVE}/scenes/CLEVR_{split}_scenes.json"))["scenes"] if s["image_index"] < 8}
            questions = {}
            for item in json.loads(metadata.read(f"{ARCHIVE}/questions/CLEVR_{split}_questions.json"))["questions"]:
                index = item["image_index"]
                if index in scenes and (index not in questions or questions[index]["question_index"] > item["question_index"]):
                    questions[index] = item
            for index, question in sorted(questions.items()):
                scene = scenes[index]
                if scene["image_filename"] != question["image_filename"]:
                    raise ValueError("official image and question identities differ")
                name = scene["image_filename"]
                png = pixels.read(f"{ARCHIVE}/images/{split}/{name}")
                root = f"{name}:{question['question_index']}"
                cogent(scene, question["question"], root, "official_dev", question["answer"], split, png)
                if variants:
                    text = question["question"]
                    swaps = {"tiny": "small", "big": "large", "matte": "rubber", "shiny": "metallic",
                             "blocks": "cubes", "balls": "spheres", "thing": "object"}
                    import re
                    synonym = re.sub(r"[A-Za-z]+", lambda match: swaps.get(match[0], match[0]), text)
                    cogent(scene, synonym, root, "synonym", question["answer"], split, png)
                    counts = {color: sum(obj["color"] == color for obj in scene["objects"])
                              for color in ["red", "green", "blue", "yellow", "purple", "brown", "cyan", "gray"]}
                    colors = sorted(counts, key=counts.get)
                    if counts[colors[0]] < counts[colors[-1]]:
                        for variant, color in (("count_absent", colors[0]), ("count_present", colors[-1])):
                            cogent(scene, f"How many {color} objects are there?", root, variant, str(counts[color]), split, png)

    for path, rows in (("requests.jsonl", requests), ("keys.jsonl", key)):
        write_new(output / path, b"".join(map(encode, rows)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cogs-count", type=int, default=84)
    parser.add_argument("--variants", action="store_true")
    args = parser.parse_args()
    if not 1 <= args.cogs_count <= 3000:
        parser.error("COGS count must fit the official dev split")
    make_frame(args.stage, args.output, args.cogs_count, args.variants)
