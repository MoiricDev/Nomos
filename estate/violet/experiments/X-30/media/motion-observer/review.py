"""Create a masked citation packet and bind its independently reviewed verdicts."""
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

from media import HEIGHT, WIDTH, contact_sheet, digest, read_json, seal, verify, wire

ORDERS = {"ordered": list(range(8)), "interior_reversed": [0, 6, 5, 4, 3, 2, 1, 7]}


def require(valid, message):
    if not valid:
        raise ValueError(message)


def prepare(selection, frozen, cohort, cohort_sha, projection, target):
    verify(selection, frozen)
    data = read_json(selection)
    visual = [row for row in data["rows"] if row["mode"] in ORDERS]
    require(len(visual) == 12 and len({(row["case_id"], row["mode"]) for row in visual}) == 12,
            "citation review needs all twelve outcomes")
    packet(visual, cohort, cohort_sha, projection, data["projection_sha256"], target,
           {"selection_sha256": frozen})


def headroom(cohort, cohort_sha, projection, plan, plan_sha, geometry, geometry_sha, target):
    verify(plan, plan_sha)
    verify(geometry, geometry_sha)
    plan_data = read_json(plan)
    witnesses = read_json(geometry)["enrolled_witnesses"]
    require(len(witnesses) == 6, "headroom review must bind all six cases")
    clips = {(row["source_id"], row["quarter"]): row for row in plan_data["clips"]}
    rows = []
    for case, row in witnesses.items():
        require(len(row["witnesses"]) == 1, "this roster needs one settled admissible quarter per case")
        witness = row["witnesses"][0]
        quarter = witness["quarter_index"]
        clip = clips[row["source_id"], quarter]
        lo, hi = clip["interval_ms"]
        require([lo, hi] == row["windows_ms"][quarter] and hi - lo == witness["window_ms"],
                "witness interval mismatches projected clip")
        rows.append({"case_id": case, "mode": "ordered", "clip": clip["id"]})
    packet(rows, cohort, cohort_sha, projection, plan_data["candidate_sha256"], target,
           {"plan_sha256": plan_sha, "geometry_sha256": geometry_sha})


def packet(rows, cohort, cohort_sha, projection, projection_sha, target, provenance):
    verify(cohort, cohort_sha)
    request_file = projection / "requests.json"
    verify(request_file, projection_sha)
    allowed = {row["id"]: row for row in read_json(request_file)["clips"]}
    questions = {row["id"]: row for source in read_json(cohort)["sources"] for row in source["questions"]}
    orders = sorted(rows, key=lambda row: sha256(
        b"violet-motion-blind-review-v1\0" + wire([row["case_id"], row["mode"]])).digest())
    public = target / "packet"
    public.mkdir(mode=0o700, parents=True)
    mapping, assignments = [], []
    stride = WIDTH * HEIGHT * 3
    for i, row in enumerate(orders):
        clip_id = row["clip"]
        clip = allowed[clip_id]
        pixels = projection / f"{clip_id}.rgb"
        verify(pixels, clip["sha256"])
        raw = pixels.read_bytes()
        require((clip["width"], clip["height"], clip["frames"]) == (WIDTH, HEIGHT, 8)
                and len(raw) == 8 * stride, "unexpected review view extent")
        frames = [raw[n * stride:(n + 1) * stride] for n in ORDERS[row["mode"]]]
        name = f"item-{i:02}"
        images = []
        for panel in range(2):
            file = public / f"{name}-{panel + 1}.png"
            seal(file, contact_sheet(frames[4 * panel:4 * (panel + 1)]))
            images.append({"file": file.name, "sha256": digest(file)})
        question = questions[row["case_id"]]
        assignments.append({"id": name, "question": question["question"],
                            "options": dict(zip("ABCDE", question["choices"], strict=True)), "panels": images})
        mapping.append({"id": name, "case_id": row["case_id"], "mode": row["mode"]})
    seal(public / "questions.json", wire(assignments))
    seal(target / "mapping.json", wire({**provenance, "cohort_sha256": cohort_sha,
                                      "questions_sha256": digest(public / "questions.json"), "assignments": mapping}))


def assign(mapping, expected, verdicts, verdicts_sha, output):
    verify(mapping, expected)
    verify(verdicts, verdicts_sha)
    roster = {row["id"]: row for row in read_json(mapping)["assignments"]}
    review = read_json(verdicts)
    require(len(review) == len(roster) and set(roster) == {row["id"] for row in review}, "incomplete blind review")
    result = []
    for row in review:
        require(set(row) == {"id", "answer", "directly_visible", "observation", "frame_positions"}
                and (row["answer"] is None or row["answer"] in tuple("ABCDE"))
                and type(row["directly_visible"]) is bool and isinstance(row["observation"], str)
                and isinstance(row["frame_positions"], list)
                and all(type(x) is int and 1 <= x <= 8 for x in row["frame_positions"]),
                "invalid blind verdict")
        if row["directly_visible"]:
            require(row["answer"] is not None and row["observation"].strip() and row["frame_positions"],
                    "a sufficient verdict must identify visible supporting frames")
        result.append({"case_id": roster[row["id"]]["case_id"], "mode": roster[row["id"]]["mode"],
                       "answer": row["answer"], "directly_visible": row["directly_visible"]})
    seal(output, wire(result))


def main():
    parser = ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    prep = commands.add_parser("prepare")
    for name in ("selection", "selection_sha", "cohort", "cohort_sha", "projection", "target"):
        prep.add_argument(name)
    head = commands.add_parser("headroom")
    for name in ("cohort", "cohort_sha", "projection", "plan", "plan_sha", "geometry", "geometry_sha", "target"):
        head.add_argument(name)
    bind = commands.add_parser("assign")
    for name in ("mapping", "mapping_sha", "verdicts", "verdicts_sha", "output"):
        bind.add_argument(name)
    a = parser.parse_args()
    if a.command == "prepare":
        prepare(Path(a.selection), a.selection_sha, Path(a.cohort), a.cohort_sha, Path(a.projection), Path(a.target))
    elif a.command == "headroom":
        headroom(Path(a.cohort), a.cohort_sha, Path(a.projection), Path(a.plan), a.plan_sha,
                 Path(a.geometry), a.geometry_sha, Path(a.target))
    else:
        assign(Path(a.mapping), a.mapping_sha, Path(a.verdicts), a.verdicts_sha, Path(a.output))


if __name__ == "__main__":
    main()
