"""Freeze two source-disjoint public CoGenT image-only controls."""

from argparse import ArgumentParser
from hashlib import sha256
import importlib.util
import json
from pathlib import Path
from zipfile import ZipFile

from stage_dev import IMAGE_ARCHIVE_SHA256, RELEASE, json_line, write_new


ENGINE_SHA256 = "b4b4d4e38d5c57470271b095cb5087af41b234efc8fb6103d898724b9081b4c2"


def load_engine(path):
    if sha256(path.read_bytes()).hexdigest() != ENGINE_SHA256:
        raise ValueError("official CLEVR engine differs from Terra’s verified revision")
    spec = importlib.util.spec_from_file_location("official_clevr_engine", path)
    engine = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(engine)
    return engine


def answer(engine, program, scene):
    nodes = [dict(type=node["function"], inputs=node["inputs"], side_inputs=node["value_inputs"]) for node in program]
    result = engine.answer_question({"nodes": nodes}, None, dict(scene), cache_outputs=False)
    if result == "__INVALID__":
        return None
    if type(result) is bool:
        return "yes" if result else "no"
    return str(result) if type(result) in (int, str) else None


def crossed_pairs(engine, questions, scenes, legal_answers):
    eligible = [(tuple(step["function"] for step in q["program"]), q["question"], q["question_index"], q)
                for q in questions if q["image_index"] in scenes]
    used_images = set()
    used_templates = set()
    selected = []
    for template, text, _question_index, q in sorted(eligible):
        source_id = q["image_index"]
        if template in used_templates or source_id in used_images:
            continue
        source_answer = answer(engine, q["program"], scenes[source_id])
        if source_answer != q["answer"] or source_answer not in legal_answers:
            continue
        for target_id in sorted(set(scenes) - used_images - {source_id}):
            target_answer = answer(engine, q["program"], scenes[target_id])
            if target_answer == source_answer or target_answer not in legal_answers:
                continue
            source = q | {"answer_origin": "official_question"}
            target = q | {"image_index": target_id, "image_filename": scenes[target_id]["image_filename"],
                          "answer": target_answer, "answer_origin": "official_engine_on_crossed_scene"}
            selected.append((template, text, (source, target)))
            used_images.update((source_id, target_id))
            used_templates.add(template)
            break
        if len(selected) == 2:
            return selected
    raise ValueError("retired public range did not yield both valid crossed-image pairs")


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("start", type=int)
    parser.add_argument("end", type=int)
    parser.add_argument("prior", type=Path)
    args = parser.parse_args()
    if args.start < 8 or args.end < args.start or (args.end - args.start) > 31:
        raise ValueError("retired public root range must contain 1–32 scenes after first-panel roots")
    archive = args.source / f"{RELEASE}.zip"
    sidecar = archive.with_suffix(".zip.sha256")
    if sidecar.read_text().split()[0] != IMAGE_ARCHIVE_SHA256:
        raise ValueError("expected prior-verified full image archive identity")
    engine = load_engine(args.source / "grader-upstream/question_engine.py")
    legal_answers = set(json.loads(args.prior.read_bytes())["answer_vocabulary"])
    full_output = args.output
    inputs = []
    keys = []
    public = []
    with ZipFile(archive) as original:
        question_bytes = original.read(f"{RELEASE}/questions/CLEVR_valA_questions.json")
        scene_bytes = original.read(f"{RELEASE}/scenes/CLEVR_valA_scenes.json")
        scenes = {s["image_index"]: s for s in json.loads(scene_bytes)["scenes"]
                  if args.start <= s["image_index"] <= args.end}
        if set(scenes) != set(range(args.start, args.end + 1)):
            raise ValueError("public retirement range scene coverage is incomplete")
        chosen = crossed_pairs(engine, json.loads(question_bytes)["questions"], scenes, legal_answers)
        full_output.mkdir(mode=0o700)
        candidate = full_output / "input"
        candidate.mkdir()
        for index, (template, text, matched) in enumerate(chosen):
            images = []
            roots = []
            for q in matched:
                case_id = f"case-{len(inputs):02}"
                image = original.read(f"{RELEASE}/images/valA/{q['image_filename']}")
                if not image.startswith(b"\x89PNG\r\n\x1a\n"):
                    raise ValueError("original CoGenT image was expected")
                digest = sha256(image).hexdigest()
                write_new(candidate / f"{case_id}.png", image)
                inputs.append({"id": case_id, "question": text, "image_sha256": digest})
                keys.append({"id": case_id, "pair": index, "answer": q["answer"], "source_split": "valA"})
                images.append(digest)
                roots.append({"image_index": q["image_index"], "source_question_index": q["question_index"],
                              "answer_origin": q["answer_origin"]})
            if len(set(images)) != 2:
                raise ValueError("control pair must use distinct original images")
            public.append({"pair": index, "template_functions": template, "roots": roots,
                           "question_sha256": sha256(text.encode()).hexdigest(), "image_sha256s": images})
    write_new(candidate / "cases.jsonl", b"".join(map(json_line, inputs)))
    write_new(full_output / "keys.jsonl", b"".join(map(json_line, keys)))
    write_new(full_output / "retire.json", json_line({
        "source_split": "valA",
        "retired_root_range": [args.start, args.end],
        "question_source_sha256": sha256(question_bytes).hexdigest(),
        "scene_source_sha256": sha256(scene_bytes).hexdigest(),
        "official_question_engine_sha256": ENGINE_SHA256,
        "design": "original question crossed with an original image on which its official program has a different valid answer",
        "image_archive_sha256": IMAGE_ARCHIVE_SHA256,
        "pairs": public,
    }))


if __name__ == "__main__":
    main()
