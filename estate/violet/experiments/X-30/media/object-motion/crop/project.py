"""Prepare matched crop views and restore frozen tracker boxes to the original frame."""
from argparse import ArgumentParser
from collections import Counter
from pathlib import Path
import os
import re
import subprocess
import sys
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "davis"))
from project import collect_tracker, digest, input_path, read_json, require, seal, valid_box, verify, wire

SCALE = 1_000_000
WIDTH, HEIGHT, FRAMES = 256, 144, 31
SOURCE_WIDTH, SOURCE_HEIGHT = WIDTH * 2, HEIGHT * 2
RGB_BYTES = WIDTH * HEIGHT * FRAMES * 3
LANES = ("full", "low_detail_crop", "native_detail_crop")
DIRECTIONS = {"up", "down", "no_event"}
KEY_NAMES = {"key.json", "key-v2.json"}


def key_rows(root, name, sha):
    require(name in KEY_NAMES, "unexpected annotation envelope path")
    path = root / "scorer" / name
    verify(path, sha)
    rows = read_json(path)
    require(isinstance(rows, list) and len(rows) in (9, 12), "unexpected crop study roster")
    classes = Counter(row["direction"] for row in rows)
    require(set(classes) == DIRECTIONS and set(classes.values()) == {len(rows) // 3},
            "expected a balanced motion enrollment")
    require(all(len({row[field] for row in rows}) == len(rows) for field in ("id", "source_id")),
            "repeated case or source")
    for row in rows:
        frames = row["frames"]
        require(re.fullmatch(r"case-[0-9]{3}", row["id"]) and re.fullmatch(r"video_[0-9]+", row["source_id"])
                and len(frames) == len(row["boxes_ppm"]) == 4 and all(type(n) is int for n in frames)
                and frames == list(range(frames[0], frames[0] + 91, 30)) and frames[0] >= 0
                and all(map(valid_box, row["boxes_ppm"])), "invalid reference row")
    return rows


def nearest(numerator, denominator):
    return (2 * numerator + denominator) // (2 * denominator)


def crop_origin(seed):
    return [min(axis // 2, max(0, nearest((a + b) * axis, 2 * SCALE) - axis // 4))
            for a, b, axis in zip(seed[:2], seed[2:], (WIDTH, HEIGHT), strict=True)]


def to_crop(box, origin):
    edges = zip(box, origin * 2, (WIDTH, HEIGHT) * 2, strict=True)
    return [nearest(2 * (edge * axis - cut * SCALE), axis) for edge, cut, axis in edges]


def to_full(box, origin):
    edges = zip(box, origin * 2, (WIDTH, HEIGHT) * 2, strict=True)
    return [nearest(edge * axis + 2 * cut * SCALE, 2 * axis) for edge, cut, axis in edges]


def decode(source, frames, output):
    first, last = frames[0], frames[-1]
    select = (f"select=between(n\\,{first}\\,{last})*not(mod(n-{first}\\,3)),"
              f"scale={SOURCE_WIDTH}:{SOURCE_HEIGHT}:flags=area")
    command = ["ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-filter_threads", "1",
               "-protocol_whitelist", "file,pipe", "-noautorotate", "-i", str(source), "-map", "0:v:0",
               "-vf", select, "-c:v", "rawvideo", "-pix_fmt", "rgb24", "-threads", "1",
               "-fps_mode", "passthrough", "-frames:v", str(FRAMES), "-f", "rawvideo", "pipe:1"]
    with output.open("xb") as stream:
        subprocess.run(command, check=True, stdout=stream, timeout=45)
    require(output.stat().st_size == 4 * RGB_BYTES, "wrong extent of sampled RGB")


def prepare(root, key_name, key_sha, binary, binary_sha):
    rows = key_rows(root, key_name, key_sha)
    verify(binary, binary_sha)
    output = root / "tracker-input"
    output.mkdir(mode=0o700)
    for lane in LANES:
        (output / lane).mkdir(mode=0o700)
    cases, bindings = {lane: [] for lane in LANES}, []
    for row in rows:
        ident = row["id"]
        name = row["source_id"] + ".mp4"
        require(row["media_file"] == "scorer/media/" + name, "unexpected source relative path")
        source = input_path(root / "scorer/media", name)
        verify(source, row["source_sha256"])
        require(source.stat().st_size <= 24 * 1024**2, "source exceeds replay member extent")
        seed = row["boxes_ppm"][0]
        origin = crop_origin(seed)
        crop_seed = to_crop(seed, origin)
        require(valid_box(crop_seed) and all(abs(a - b) <= 1 for a, b in zip(
                seed, to_full(crop_seed, origin), strict=True)), "the initial box does not round trip")
        paths = [output / lane / f"{ident}.rgb" for lane in LANES]
        with TemporaryDirectory(prefix=".sampled-", dir=root) as temp:
            raw = Path(temp) / "clip.rgb"
            decode(source, row["frames"], raw)
            subprocess.run([str(binary), str(raw), *map(str, origin), *map(str, paths)],
                           check=True, timeout=20)
            raw_sha = digest(raw)
        binding = {"id": ident, "crop_origin": origin, "source_sha256": row["source_sha256"],
                   "source_rgb_sha256": raw_sha, "source_ordinals": row["frames"], "rgb": {}}
        for lane, path in zip(LANES, paths, strict=True):
            require(path.stat().st_size == RGB_BYTES and not path.is_symlink(), "invalid projected bytes")
            path.chmod(0o400)
            pixel_sha = digest(path)
            cases[lane].append({"id": ident, "width": WIDTH, "height": HEIGHT, "frames": FRAMES,
                                "rgb_sha256": pixel_sha, "seed_ppm": seed if lane == "full" else crop_seed})
            binding["rgb"][lane] = pixel_sha
        bindings.append(binding)
    pins = {}
    for lane in LANES:
        manifest = output / lane / "clips.json"
        seal(manifest, wire({"schema": "violet-object-motion-input-v1", "cases": cases[lane]}))
        pins[lane] = digest(manifest)
    binding = output / "binding.json"
    seal(binding, wire({"schema": "violet-crop-tracking-binding-v1", "manifests": pins}))
    projection = root / "projection.json"
    seal(projection, wire({"schema": "violet-small-object-crop-projection-v1", "rows": bindings,
                           "key_sha256": key_sha, "binding_sha256": digest(binding), "projector_sha256": binary_sha,
                           "ffmpeg": subprocess.check_output(["ffmpeg", "-version"], text=True,
                                                             timeout=5).splitlines()[0]}))
    print(wire({"binding_sha256": digest(binding), "projection_sha256": digest(projection),
                "cases": len(rows)}).decode(), end="")


def compare(root, key_name, key_sha, projection_sha, tracker_sha):
    rows = key_rows(root, key_name, key_sha)
    projection = root / "projection.json"
    verify(projection, projection_sha)
    bound = read_json(projection)
    binding = root / "tracker-input/binding.json"
    verify(binding, bound["binding_sha256"])
    require(bound["schema"] == "violet-small-object-crop-projection-v1" and bound["key_sha256"] == key_sha
            and read_json(binding)["schema"] == "violet-crop-tracking-binding-v1", "misbound crop study")
    tracks = collect_tracker(root, tracker_sha, set(LANES), "full")
    roster = {row["id"] for row in rows}
    require(all(set(tracks[lane]) == roster for lane in LANES), "tracker did not return the full matched roster")
    results = []
    for row, projected in zip(rows, bound["rows"], strict=True):
        ident = row["id"]
        require(ident == projected["id"] and row["source_sha256"] == projected["source_sha256"]
                and row["frames"] == projected["source_ordinals"], "the projected source changed")
        seed, origin = row["boxes_ppm"][0], projected["crop_origin"]
        require(origin == crop_origin(seed), "crop origin differs from the first frame choice")
        arms = {"fixed": [seed] * 4}
        for lane in LANES:
            local = tracks[lane][ident]
            expected = seed if lane == "full" else to_crop(seed, origin)
            require(local[0] == expected, "unexpected lane seed")
            trace = local if lane == "full" else [to_full(box, origin) if box else None for box in local]
            require(all(box is None or valid_box(box) for box in trace), "invalid restored viewer box")
            arms[lane] = [seed, *trace[1:]]
        results.append({"id": ident, "crop_origin": origin, "crop_ppm": to_full([0, 0, SCALE, SCALE], origin),
                        "arms": arms})
    output = root / "comparison.json"
    seal(output, wire({"schema": "violet-small-object-crop-comparison-v1", "key_sha256": key_sha,
                       "projection_sha256": projection_sha, "tracker_receipt_sha256": tracker_sha, "cases": results}))
    print(digest(output))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("key_name", choices=sorted(KEY_NAMES))
    parser.add_argument("key_sha")
    actions = parser.add_subparsers(dest="action", required=True)
    preparing = actions.add_parser("prepare")
    preparing.add_argument("binary", type=Path)
    preparing.add_argument("binary_sha")
    joining = actions.add_parser("compare")
    joining.add_argument("projection_sha")
    joining.add_argument("tracker_sha")
    args = parser.parse_args()
    os.umask(0o077)
    if args.action == "prepare":
        prepare(args.root, args.key_name, args.key_sha, args.binary, args.binary_sha)
    else:
        compare(args.root, args.key_name, args.key_sha, args.projection_sha, args.tracker_sha)
