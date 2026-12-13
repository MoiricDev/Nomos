"""Bind creator checkpoint JPEGs, tracker inputs, and the independent score projection."""
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
import json
import os
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "davis"))
from project import (CHECKPOINTS, FRAMES, choices_by_clip, collect_tracker, digest,
                     input_path, read_json, require, seal, valid_box, verify, wire)

WIDTH, HEIGHT = 1280, 720
STRIDE = WIDTH * HEIGHT * 3
KEY_SCHEMA = "violet-creator-dot-qualified-key-v2"
CHOICE_SCHEMA = "violet-creator-frame-choices-v1"
PHRASES = ("dot", "the red dot", "small red circle")
CASES = ("case-000", "case-001")


def documents(root, windows_sha, key_sha):
    windows, key = root / "intake/windows.json", root / "scorer/qualified-key.json"
    verify(windows, windows_sha)
    verify(key, key_sha)
    source, truth = read_json(windows), read_json(key)
    require(source["schema"] == "violet-creator-window-source-v1" and truth["schema"] == KEY_SCHEMA
            and truth["windows_sha256"] == windows_sha and source["checkpoints"] == list(CHECKPOINTS)
            and (source["width"], source["height"]) == (WIDTH, HEIGHT), "unbound creator input")
    require(tuple(row["id"] for row in source["cases"]) == CASES
            and {row["id"] for row in truth["cases"]} == set(CASES), "invalid creator case roster")
    return source["cases"], {row["id"]: row for row in truth["cases"]}


def read_frames(root, clip):
    path = input_path(root / "intake", clip["id"] + ".rgb")
    with path.open("rb") as stream:
        raw = stream.read(STRIDE * FRAMES + 1)
    require(sha256(raw).hexdigest() == clip["rgb_sha256"] and len(raw) == STRIDE * FRAMES,
            "creator native RGB differs from the projection")
    views = memoryview(raw)
    frames = [views[i * STRIDE:(i + 1) * STRIDE] for i in range(FRAMES)]
    for i, (source, frame) in enumerate(zip(clip["frames"], frames, strict=True)):
        require(source["ordinal"] == i and sha256(frame).hexdigest() == source["sha256"], "mismatched source frame")
    return raw, frames


def detector_project(root, windows_sha, key_sha):
    from PIL import Image, __version__ as pillow_version

    clips, _ = documents(root, windows_sha, key_sha)
    output = root / "detector-input"
    output.mkdir(mode=0o700)
    images, bindings = [], []
    for clip in clips:
        _, frames = read_frames(root, clip)
        for ordinal in CHECKPOINTS:
            name = f"case-{len(images):03}"
            image = output / (name + ".jpg")
            require(not image.exists(), "duplicate JPEG output")
            Image.frombytes("RGB", (WIDTH, HEIGHT), bytes(frames[ordinal])).save(
                image, "JPEG", quality=95, subsampling=0)
            image.chmod(0o400)
            prompts = [{"id": sha256(f"{name}/{i}".encode()).hexdigest()[:16], "text": text}
                       for i, text in enumerate(PHRASES)]
            images.append({"id": name, "image_sha256": digest(image), "width": WIDTH, "height": HEIGHT, "prompts": prompts})
            bindings.append({"clip": clip["id"], "slot": ordinal, "query": name})
    manifest = output / "manifest.json"
    seal(manifest, wire({"schema": "violet-creator-frame-queries-input-v1", "cases": images}))
    pin = digest(manifest)
    seal(root / "frame-binding.json", wire({"key_sha256": key_sha, "windows_sha256": windows_sha,
          "manifest_sha256": pin, "rows": bindings, "jpeg": {"pillow": pillow_version, "quality": 95, "subsampling": 0}}))
    print(pin)


def tracker_project(root, windows_sha, key_sha, choices_sha):
    clips, truth = documents(root, windows_sha, key_sha)
    choices = choices_by_clip(root, key_sha, choices_sha, CHOICE_SCHEMA)
    base = root / "tracker-input"
    base.mkdir(mode=0o700)
    lanes = {"reference": [], "mapped": []}
    for clip in clips:
        ident = clip["id"]
        raw, _ = read_frames(root, clip)
        frames = subprocess.run(
            ["ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-filter_threads", "1",
             "-protocol_whitelist", "file,pipe", "-f", "rawvideo", "-pix_fmt", "rgb24",
             "-video_size", f"{WIDTH}x{HEIGHT}", "-i", "pipe:0", "-vf", "scale=256:144:flags=area",
             "-pix_fmt", "rgb24", "-threads", "1", "-frames:v", str(FRAMES), "-f", "rawvideo", "pipe:1"],
            input=raw, check=True, stdout=subprocess.PIPE, timeout=25).stdout
        require(len(frames) == 256 * 144 * 3 * FRAMES, "unexpected tracker RGB extent")
        seeds = {"reference": truth[ident]["boxes_ppm"][0], "mapped": choices[ident][0]["descriptions"][0]["mapped"]}
        require(valid_box(seeds["reference"]), "missing reference starting box")
        for lane, seed in seeds.items():
            if seed is None:
                continue
            projection = base / lane
            projection.mkdir(mode=0o700, exist_ok=True)
            if lane == "reference":
                seal(projection / f"{ident}.rgb", frames)
            else:
                os.link(base / "reference" / f"{ident}.rgb", projection / f"{ident}.rgb", follow_symlinks=False)
            lanes[lane].append({"id": ident, "width": 256, "height": 144, "frames": FRAMES,
                                "rgb_sha256": sha256(frames).hexdigest(), "seed_ppm": seed})
    manifests = {}
    for lane, cases in lanes.items():
        if cases:
            path = base / lane / "clips.json"
            seal(path, wire({"schema": "violet-object-motion-input-v1", "cases": cases}))
            manifests[lane] = digest(path)
    binding = base / "binding.json"
    seal(binding, wire({"schema": "violet-creator-tracking-binding-v1", "manifests": manifests}))
    print(digest(binding))


def pixel_box_to_ppm(box):
    return [round(edge * 1_000_000 / extent) for edge, extent in zip(box, (WIDTH, HEIGHT, WIDTH, HEIGHT), strict=True)]


def compare(root, windows_sha, key_sha, choices_sha, tracker_sha, geometry_sha):
    clips, truth = documents(root, windows_sha, key_sha)
    choices = choices_by_clip(root, key_sha, choices_sha, CHOICE_SCHEMA)
    tracks = collect_tracker(root, tracker_sha)
    geometry = root / "geometry"
    manifest = geometry / "manifest.json"
    verify(manifest, geometry_sha)
    proof = read_json(manifest)
    require(proof["projection_index_sha256"] == windows_sha, "geometry used different native frames")
    pins = {row["case_id"]: row for row in proof["cases"]}
    require(set(pins) == set(CASES), "wrong geometry roster")
    rows = []
    for clip in clips:
        ident = clip["id"]
        path = input_path(geometry, ident + ".jsonl")
        require(pins[ident]["input_sha256"] == clip["rgb_sha256"] and pins[ident]["rows"] == FRAMES,
                "unbound native geometry trace")
        verify(path, pins[ident]["output_sha256"])
        records = [json.loads(line) for line in path.read_bytes().splitlines()]
        require([row["frame_index"] for row in records] == list(range(FRAMES)),
                "the geometry output omitted or rearranged frames")
        native = [records[i]["candidate"] for i in CHECKPOINTS]
        det = [row["descriptions"][0]["mapped"] for row in choices[ident]]
        tracked = tracks["mapped"].get(ident, [None] * 4)
        ref = tracks["reference"][ident]
        require(tracked[0] == det[0] and ref[0] == truth[ident]["boxes_ppm"][0],
                "one or more first-frame seeds changed")
        arms = {
            "detector_mapped": det, "fixed_mapped": [det[0]] * 4, "tracker_mapped": tracked,
            "fixed_reference": [ref[0]] * 4, "tracker_reference": ref,
            "native_geometry": [pixel_box_to_ppm(box["bbox"]) if box else None for box in native],
        }
        require(all(box is None or valid_box(box) for boxes in arms.values() for box in boxes),
                "invalid candidate or reference box")
        rows.append({"id": ident, "arms": arms,
                     "native_centers_mpx": [box["centroid_mpx"] if box else None for box in native]})
    output = root / "comparison.json"
    seal(output, wire({"schema": "violet-creator-dot-comparison-v1", "windows_sha256": windows_sha,
                       "key_sha256": key_sha, "choices_sha256": choices_sha, "tracker_receipt_sha256": tracker_sha,
                       "geometry_sha256": geometry_sha, "cases": rows}))
    print(digest(output))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="stage", required=True)
    for stage, pins in ((detector_project, ()), (tracker_project, ("choices_sha",)),
                        (compare, ("choices_sha", "tracker_sha", "geometry_sha"))):
        command = subparsers.add_parser(stage.__name__)
        command.add_argument("root", type=Path)
        command.add_argument("windows_sha")
        command.add_argument("key_sha")
        for pin in pins:
            command.add_argument(pin)
    args = vars(parser.parse_args())
    function = args.pop("stage")
    os.umask(0o077)
    globals()[function](**args)
