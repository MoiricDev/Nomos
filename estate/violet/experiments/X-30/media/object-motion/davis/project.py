"""Project frozen Ref-DAVIS inputs and bind detector-to-tracker evidence."""
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
import json
import os
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from media import digest, input_path, read_json, seal, verify, wire

CHECKPOINTS = (0, 10, 20, 30)
WIDTH, HEIGHT, FRAMES = 256, 144, 31
RGB_BYTES = WIDTH * HEIGHT * FRAMES * 3
CASE = re.compile(r"case-[0-9]{3}")
TEXT = re.compile(r"[a-z0-9]+(?: [a-z0-9]+){0,23}")
LANES = {"free", "mapped", "reference"}


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def valid_box(box):
    return (isinstance(box, list) and len(box) == 4 and all(type(x) is int for x in box)
            and 0 <= box[0] < box[2] <= 1_000_000 and 0 <= box[1] < box[3] <= 1_000_000)


def checked_key(root, key_sha):
    path = root / "scorer/key.json"
    verify(path, key_sha)
    key = read_json(path)
    rows = key["cases"]
    require(key["schema"] == "violet-davis-handoff-key-v1" and 12 <= len(rows) <= 18,
            "invalid DAVIS key envelope")
    for field in ("id", "source_id"):
        require(len({row[field] for row in rows}) == len(rows), f"duplicate {field}")
    for row in rows:
        require(CASE.fullmatch(row["id"]) and row["frames"] and len(row["frames"]) == FRAMES
                and [f["ordinal"] for f in row["frames"]] == list(range(FRAMES)),
                "unexpected clip ID or source frame sequence")
        require(len(row["boxes_ppm"]) == 4 and all(map(valid_box, row["boxes_ppm"])),
                "invalid checkpoint annotation boxes")
        text = [row[field] for field in ("category", "description", "alternate_description")]
        require(len(set(text)) == 3 and all(TEXT.fullmatch(value) for value in text), "invalid prompts")
    return sorted(rows, key=lambda row: row["id"])


def project_detector(root, key_sha):
    rows = checked_key(root, key_sha)
    output = root / "detector-input"
    output.mkdir(mode=0o700)
    queries, bindings = [], []
    for row in rows:
        ident = row["id"]
        source = root / "scorer/frames" / ident
        for ordinal in CHECKPOINTS:
            query_id = f"case-{len(queries):03}"
            frame = row["frames"][ordinal]
            content_sha = frame["sha256"]
            image = input_path(source, f"{ordinal:05}.jpg")
            verify(image, content_sha)
            os.link(image, output / f"{query_id}.jpg", follow_symlinks=False)
            prompts = []
            for field in ("category", "description", "alternate_description"):
                prompt_id = sha256(f"{query_id}/{field}".encode()).hexdigest()[:16]
                prompts.append({"id": prompt_id, "text": row[field]})
            queries.append({"id": query_id, "image_sha256": content_sha,
                            "width": row["width"], "height": row["height"], "prompts": prompts})
            bindings.append({"clip": ident, "slot": ordinal, "query": query_id})
    manifest = output / "manifest.json"
    seal(manifest, wire({"schema": "violet-davis-frame-queries-input-v1", "cases": queries}))
    pin = digest(manifest)
    seal(root / "frame-binding.json", wire({"key_sha256": key_sha, "manifest_sha256": pin, "rows": bindings}))
    print(wire({"manifest_sha256": pin, "binding_sha256": digest(root / "frame-binding.json"),
                "image_count": len(queries)}).decode(), end="")


def choices_by_clip(root, key_sha, choice_sha, schema="violet-davis-frame-choices-v1"):
    path = root / "choices.json"
    verify(path, choice_sha)
    choices = read_json(path)
    binding = read_json(root / "frame-binding.json")
    manifest = root / "detector-input/manifest.json"
    verify(manifest, binding["manifest_sha256"])
    inputs = read_json(manifest)["cases"]
    require(choices["schema"] == schema
            and choices["manifest_sha256"] == binding["manifest_sha256"]
            and binding["key_sha256"] == key_sha, "unbound frame choices")
    by_clip = {}
    for row, movie, image in zip(choices["cases"], binding["rows"], inputs, strict=True):
        require(row["id"] == movie["query"] == image["id"]
                and row["image_sha256"] == image["image_sha256"], "frame choice reordered or mismatched")
        cat, descriptions = row["category_shortlist"], row["descriptions"]
        require(len(cat) <= 5 and all(map(valid_box, cat)) and len(descriptions) == 2,
                "invalid frame choices")
        for description, prompt in zip(descriptions, image["prompts"][1:], strict=True):
            free, mapped = description["free"], description["mapped"]
            require(description["id"] == prompt["id"]
                    and (free is None or valid_box(free)) and (mapped is None or mapped in cat),
                    "invalid ranked description")
        current = by_clip.setdefault(movie["clip"], [])
        require(movie["slot"] == CHECKPOINTS[len(current)], "out-of-order checkpoint choices")
        current.append(row)
    require(all(len(rows) == len(CHECKPOINTS) for rows in by_clip.values()), "missing checkpoint choices")
    return by_clip


def video_rgb(root, row):
    source = root / "scorer/frames" / row["id"]
    for frame in row["frames"]:
        verify(input_path(source, f"{frame['ordinal']:05}.jpg"), frame["sha256"])
    raw = subprocess.check_output(
        ["ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-filter_threads", "1",
         "-protocol_whitelist", "file,pipe", "-noautorotate", "-framerate", "24", "-start_number", "0",
         "-i", str(source / "%05d.jpg"), "-map", "0:V:0", "-vf", f"scale={WIDTH}:{HEIGHT}:flags=area",
         "-c:v", "rawvideo", "-pix_fmt", "rgb24", "-threads", "1", "-frames:v", str(FRAMES), "-f", "rawvideo", "-"],
        timeout=25,
    )
    require(len(raw) == RGB_BYTES, "unexpected decoded frame count or size")
    return raw


def project_tracker(root, key_sha, choice_sha):
    cases = checked_key(root, key_sha)
    by_clip = choices_by_clip(root, key_sha, choice_sha)
    require(set(by_clip) == {row["id"] for row in cases}, "frame-choice roster disagrees with the key")
    output = root / "tracker-input"
    output.mkdir(mode=0o700)
    projected = {lane: [] for lane in sorted(LANES)}
    for case in cases:
        ident = case["id"]
        raw = video_rgb(root, case)
        pixel_hash = sha256(raw).hexdigest()
        seeds = {key: by_clip[ident][0]["descriptions"][0][key] for key in ("free", "mapped")}
        seeds["reference"] = case["boxes_ppm"][0]
        seed_artifact = output / "reference" / f"{ident}.rgb"
        for lane in ("reference", "free", "mapped"):
            seed = seeds[lane]
            if seed is None:
                continue
            destination = output / lane
            destination.mkdir(mode=0o700, exist_ok=True)
            projected[lane].append({"id": ident, "width": WIDTH, "height": HEIGHT, "frames": FRAMES,
                                    "rgb_sha256": pixel_hash, "seed_ppm": seed})
            if lane == "reference":
                seal(seed_artifact, raw)
            else:
                os.link(seed_artifact, destination / seed_artifact.name, follow_symlinks=False)
    pins = {}
    for lane, rows in projected.items():
        if rows:
            manifest = output / lane / "clips.json"
            seal(manifest, wire({"schema": "violet-object-motion-input-v1", "cases": rows}))
            pins[lane] = digest(manifest)
    binding = output / "binding.json"
    seal(binding, wire({"schema": "violet-davis-tracking-binding-v1", "manifests": pins}))
    print(wire({"binding_sha256": digest(binding), "clip_counts": {lane: len(rows)
               for lane, rows in projected.items()}, "ffmpeg_version": subprocess.check_output(
                   ["ffmpeg", "-version"], text=True, timeout=5).splitlines()[0]}).decode(), end="")


def collect_tracker(root, tracker_sha, lanes=LANES, reference="reference"):
    path = root / "tracker-gpu/receipt.json"
    verify(path, tracker_sha)
    receipt = read_json(path)
    binding_path = root / "tracker-input/binding.json"
    verify(binding_path, receipt["binding_sha256"])
    manifests = read_json(binding_path)["manifests"]
    require(receipt["status"] == "passed" and set(manifests) == set(receipt["orientations"])
            and reference in manifests and set(manifests) <= lanes, "failed or misbound tracker")
    tracks = {lane: {} for lane in lanes}
    for lane, manifest_sha in manifests.items():
        manifest = root / "tracker-input" / lane / "clips.json"
        out = root / "tracker-gpu" / f"{lane}.jsonl"
        details = receipt["orientations"][lane]
        require(details["manifest_sha256"] == manifest_sha, "mismatched tracker lane")
        verify(manifest, manifest_sha)
        verify(out, details["prediction_sha256"])
        outputs = [json.loads(line) for line in out.read_bytes().splitlines()]
        for case, row in zip(read_json(manifest)["cases"], outputs, strict=True):
            track = row["arms"]["learned"]
            ident = case["id"]
            require(ident == row["id"] and case["rgb_sha256"] == row["rgb_sha256"]
                    and ident not in tracks[lane] and len(track) == 4 and track[0] == case["seed_ppm"]
                    and all(box is None or valid_box(box) for box in track), "invalid tracked handoff")
            tracks[lane][ident] = track
    return tracks


def compare(root, key_sha, choice_sha, tracker_sha):
    by_clip = choices_by_clip(root, key_sha, choice_sha)
    tracks = collect_tracker(root, tracker_sha)
    require(set(by_clip) == set(tracks["reference"]), "reference tracker did not cover the entire cohort")
    results = []
    for ident, frames in by_clip.items():
        arms = {"tracker_reference": tracks["reference"][ident]}
        for lane in ("free", "mapped"):
            detections = [frame["descriptions"][0][lane] for frame in frames]
            track = tracks[lane].get(ident)
            require((track is None and detections[0] is None)
                    or (track is not None and track[0] == detections[0]), "tracked seed differs from detector")
            arms[f"detector_{lane}"] = detections
            arms[f"tracker_{lane}"] = track if track is not None else [None] * 4
        alternate = frames[0]["descriptions"][1]
        results.append({"id": ident, "frame_ordinals": CHECKPOINTS,
                        "category_shortlists": [frame["category_shortlist"] for frame in frames],
                        "alternate_first": {lane: alternate[lane] for lane in ("free", "mapped")}, "arms": arms})
    output = root / "comparison.json"
    seal(output, wire({"schema": "violet-davis-handoff-comparison-v1", "key_sha256": key_sha,
                       "choices_sha256": choice_sha, "tracker_receipt_sha256": tracker_sha, "cases": results}))
    print(digest(output))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    stages = parser.add_subparsers(dest="stage", required=True)
    for action, pins in (("detector", ()), ("tracker", ("choices_sha",)),
                         ("compare", ("choices_sha", "tracker_sha"))):
        stage = stages.add_parser(action)
        stage.add_argument("root", type=Path)
        stage.add_argument("key_sha")
        for pin in pins:
            stage.add_argument(pin)
    args = parser.parse_args()
    os.umask(0o077)
    if args.stage == "detector":
        project_detector(args.root, args.key_sha)
    elif args.stage == "tracker":
        project_tracker(args.root, args.key_sha, args.choices_sha)
    else:
        compare(args.root, args.key_sha, args.choices_sha, args.tracker_sha)
