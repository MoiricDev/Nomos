"""Create two isolated RGB projections and bind the public source checkpoints."""
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import sys
from time import monotonic

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from media import digest, input_path, read_json, seal, verify, wire

WIDTH, HEIGHT, FRAMES = 256, 144, 31
STRIDE = WIDTH * HEIGHT * 3
CHECKPOINTS = (0, 10, 20, 30)
ORIENTATIONS = ("forward", "reverse")
HEX = re.compile(r"[0-9a-f]{64}")
VIDEO = re.compile(r"video_[0-9]+")
CASE = re.compile(r"case-[0-9]{3}")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def decode(source, first, last):
    select = f"select=between(n\\,{first}\\,{last})*not(mod(n-{first}\\,3)),scale={WIDTH}:{HEIGHT}:flags=area"
    command = ["ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-filter_threads", "1",
               "-protocol_whitelist", "file,pipe", "-noautorotate", "-i", str(source), "-map", "0:V:0",
               "-vf", select, "-c:v", "rawvideo", "-pix_fmt", "rgb24", "-threads", "1",
               "-fps_mode", "passthrough", "-frames:v", str(FRAMES), "-f", "rawvideo", "-"]
    packed = subprocess.check_output(command, timeout=45)
    require(len(packed) == FRAMES * STRIDE, "source did not deliver all 31 ordinal samples")
    return tuple(packed[i * STRIDE:(i+1) * STRIDE] for i in range(FRAMES))


def key_rows(key, expected):
    verify(key, expected)
    rows = read_json(key)
    require(isinstance(rows, list) and len(rows) in (12, 15, 18), "expected a balanced permitted roster")
    ids = {row["id"] for row in rows}
    sources = {row["source_id"] for row in rows}
    require(len(ids) == len(sources) == len(rows), "duplicate case or source")
    return rows


def validate_row(row):
    require(set(row) == {"id", "source_id", "track_id", "source_sha256", "media_file", "frames",
                         "timestamps_us", "boxes_ppm", "direction", "interval"}, "unexpected key shape")
    require(CASE.fullmatch(row["id"]) and VIDEO.fullmatch(row["source_id"])
            and HEX.fullmatch(row["source_sha256"]) and type(row["track_id"]) is int
            and row["media_file"] == f"scorer/media/{row['source_id']}.mp4", "invalid source identity")
    f, t, box = row["frames"], row["timestamps_us"], row["boxes_ppm"]
    require(len(f) == len(t) == len(box) == 4 and all(type(i) is int for i in f+t)
            and f[0] >= 0 and all(b-a == 30 for a,b in zip(f, f[1:]))
            and t[0] >= 0 and all(a < b for a,b in zip(t, t[1:])), "invalid checkpoint schedule")
    require(all(len(b) == 4 and all(type(i) is int for i in b)
                and 0 <= b[0] < b[2] <= 1_000_000 and 0 <= b[1] < b[3] <= 1_000_000 for b in box),
            "invalid seeded box")


def project(key, expected, output, *, member_limit=24 * 1024 * 1024):
    started = monotonic()
    rows = key_rows(key, expected)
    for row in rows:
        validate_row(row)
    output.mkdir(mode=0o700)
    for mode in ORIENTATIONS:
        (output / mode).mkdir(mode=0o700)
    cases = {mode: [] for mode in ORIENTATIONS}
    bindings = []
    for row in rows:
        ident = row["id"]
        source = input_path(key.parent / "media", Path(row["media_file"]).name)
        verify(source, row["source_sha256"])
        if source.stat().st_size > member_limit:
            raise ValueError("source data exceeds the frozen member limit")
        sampled = decode(source, row["frames"][0], row["frames"][-1])
        verify(source, row["source_sha256"])
        for mode in ORIENTATIONS:
            direction = slice(None) if mode == "forward" else slice(None, None, -1)
            presented = sampled[direction]
            raw = b"".join(presented)
            hashed = sha256(raw).hexdigest()
            seal(output / mode / f"{ident}.rgb", raw)
            cases[mode].append({"id": ident, "width": WIDTH, "height": HEIGHT, "frames": FRAMES,
                                "rgb_sha256": hashed, "seed_ppm": row["boxes_ppm"][direction][0]})
            bindings.append({"id": ident, "mode": mode, "source_id": row["source_id"],
                             "source_sha256": row["source_sha256"], "rgb_sha256": hashed,
                             "source_frames": row["frames"][direction],
                             "source_times_us": row["timestamps_us"][direction],
                             "frame_sha256": [sha256(presented[i]).hexdigest() for i in CHECKPOINTS]})
    commitments = {}
    for mode, roster in cases.items():
        path = output / mode / "clips.json"
        seal(path, wire({"schema": "violet-object-motion-input-v1", "cases": roster}))
        commitments[mode] = digest(path)
    binding = output / "binding.json"
    seal(binding, wire({"schema": "violet-object-motion-binding-v1", "manifests": commitments,
                        "key_sha256": expected, "rows": bindings}))
    result = {"binding_sha256": digest(binding), "manifests": commitments, "source_count": len(rows),
              "packed_bytes": 2 * len(rows) * FRAMES * STRIDE, "elapsed_seconds": monotonic() - started,
              "ffmpeg": subprocess.check_output(["ffmpeg", "-version"], text=True).splitlines()[0]}
    seal(output / "projection.json", wire(result))
    print(wire(result).decode(), end="")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("cohort", type=Path)
    parser.add_argument("cohort_sha")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    project(args.cohort, args.cohort_sha, args.output)
