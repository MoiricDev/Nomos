#!/usr/bin/env python3
"""Apply the X-31 half-open frame contract explicitly at the FFmpeg output."""

import argparse
from decimal import Decimal
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "X-30/media"))
import media

POSITIONS = re.compile(rb"\bn:\s*\d+\s+pts:\s*-?\d+\s+pts_time:(-?\d+(?:\.\d+)?)")


def decode_window(source, lo, hi, scratch, trim):
    duration = media.seconds(hi - lo)
    filters = [f"fps={media.FPS}", f"scale={media.WIDTH}:{media.HEIGHT}:force_original_aspect_ratio=decrease",
               f"pad={media.WIDTH}:{media.HEIGHT}:(ow-iw)/2:(oh-ih)/2:color=black"]
    if trim:
        filters.append(f"trim=start=0:end={duration}")
    filters.append("showinfo")
    args = ["ffmpeg", "-nostdin", "-hide_banner", "-threads", "1", "-filter_threads", "1",
            "-ss", media.seconds(lo), "-t", duration, "-protocol_whitelist", "file,pipe", "-i", str(source),
            "-map", "0:V:0", "-vf", ",".join(filters), "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    with tempfile.TemporaryFile(dir=scratch) as errors:
        result = subprocess.run(args, stdout=subprocess.PIPE, stderr=errors, timeout=180)
        errors.seek(0)
        diagnostic = errors.read(256 * 1024)
    raw = result.stdout
    count, remainder = divmod(len(raw), media.PIXELS)
    positions = [lo + int(Decimal(position.decode("ascii")) * 1000)
                 for position in POSITIONS.findall(diagnostic)]
    if result.returncode or remainder or not 0 < count <= 1 + (hi - lo) * media.FPS // 1000:
        raise ValueError(f"invalid X-31 window video at {media.seconds(lo)}")
    if len(positions) != count or any(left >= right for left, right in zip(positions, positions[1:])):
        raise ValueError(f"incomplete or nonmonotonic X-31 frame timestamps at {media.seconds(lo)}")
    return [(stamp, raw[index * media.PIXELS:(index + 1) * media.PIXELS])
            for index, stamp in enumerate(positions)]


def read_frames(source, lo, hi, scratch):
    frames = decode_window(source, lo, hi, scratch, trim=True)
    if any(not lo <= stamp < hi for stamp, _ in frames):
        raise ValueError(f"trimmed frames exceed the half-open window at {media.seconds(lo)}")
    return frames


def contact_digest(frames, lo, hi):
    target = [lo + (hi - lo) * index // 8 for index in (1, 3, 5, 7)]
    selected = [min(frames, key=lambda frame: abs(frame[0] - time))[1] for time in target]
    return sha256(media.contact_sheet(selected)).hexdigest()


def audit(root, prior_root, scratch):
    checks = {"nasa": [0, 30, 60, 240, 360, 450], "noaa": [0, 240], "mit": [30, 300],
              "veritasium": [30, 810], "kurzgesagt": [30, 210], "3blue1brown": [30, 300]}
    receipts = []
    for source_id, timestamps in checks.items():
        manifest, source = media.source_manifest(root / source_id / "source.json", intake=True)
        prior = prior_root / f"x31-publisher-{source_id}-observe-01/evidence/projection.json"
        projected = media.read_json(prior)["windows"] if prior.is_file() else None
        for seconds in timestamps:
            lo, hi = 1000 * seconds, 1000 * seconds + 30_000
            base = decode_window(source, lo, hi, scratch, trim=False)
            corrected = read_frames(source, lo, hi, scratch)
            inside = [frame for frame in base if lo <= frame[0] < hi]
            if inside != corrected:
                raise ValueError(f"timestamp or pixel drift inside {source_id} [{lo},{hi})")
            sheet = contact_digest(corrected, lo, hi)
            if projected is not None:
                row = projected[lo // media.WINDOW_MS]
                if row["status"] == "ready" and row["contact"]["sha256"] != sheet:
                    raise ValueError(f"contact differs from sealed {source_id} {row['id']}")
            excluded = [stamp for stamp, _ in base if not lo <= stamp < hi]
            if source_id == "nasa" and seconds in (30, 240, 360, 450):
                if excluded != [hi] or (len(base), len(corrected)) != (241, 240):
                    raise ValueError(f"unexpected NASA boundary defect at {lo}")
            receipts.append({"source_id": source_id, "source_sha256": manifest["media_sha256"],
                             "start_ms": lo, "end_ms": hi, "original_frames": len(base),
                             "original_first_ms": base[0][0], "original_last_ms": base[-1][0],
                             "trimmed_frames": len(corrected), "trimmed_first_ms": corrected[0][0],
                             "trimmed_last_ms": corrected[-1][0], "excluded_ms": excluded,
                             "in_span_rgb_and_timestamps_equal": True, "contact_sha256": sheet,
                             "checked_against_sealed_contact": bool(projected and row["status"] == "ready")})
    return receipts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    operations = parser.add_subparsers(dest="command", required=True)
    stage = operations.add_parser("stage")
    stage.add_argument("manifest", type=Path)
    stage.add_argument("destination", type=Path)
    stage.add_argument("--end-ms", type=int)
    checks = operations.add_parser("audit")
    checks.add_argument("sources", type=Path)
    checks.add_argument("attempts", type=Path)
    checks.add_argument("scratch", type=Path)
    checks.add_argument("receipt", type=Path)
    options = parser.parse_args()
    if options.command == "stage":
        media.read_frames = read_frames
        result = media.stage(options.manifest, options.destination, intake=True, end_ms=options.end_ms)
        print(media.wire({"episode": result["episode"], "source_sha256": result["media_sha256"],
                          "windows_enrolled": len(result["windows"]),
                          "windows_available": sum(row["status"] == "ready" for row in result["windows"])}).decode(), end="")
    else:
        rows = audit(options.sources, options.attempts, options.scratch)
        media.seal(options.receipt, media.wire({"adapter_sha256": media.digest(Path(__file__)), "windows": rows}))
        print(media.wire({"windows": len(rows), "with_endpoint_tick": sum(bool(row["excluded_ms"]) for row in rows)}).decode(), end="")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"X-31 projection: {error}")
