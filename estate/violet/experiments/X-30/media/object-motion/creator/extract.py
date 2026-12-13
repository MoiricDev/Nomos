"""Extract two 31-sample, source-bound windows without materializing an episode."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess

WIDTH, HEIGHT, FRAMES = 1280, 720, 31
STRIDE = WIDTH * HEIGHT * 3
SOURCE_SHA = "dfd4a607f64cdf29a67f5650a5c2fc8c131681330d654992da988a761848c237"
WINDOWS = (("case-000", "176.5", 3), ("case-001", "179.0", 1))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if sha256(args.source.read_bytes()).hexdigest() != SOURCE_SHA:
        raise ValueError("source SHA-256 differs from the archived film")
    clips = []
    for ident, start, stride in WINDOWS:
        result = subprocess.run(
            ["ffmpeg", "-hide_banner", "-nostdin", "-loglevel", "info", "-threads", "1", "-filter_threads", "1",
             "-protocol_whitelist", "file,pipe", "-ss", start, "-copyts", "-noautorotate", "-i", str(args.source),
             "-map", "0:v:0", "-an", "-sn", "-dn", "-vf", f"select=not(mod(n\\,{stride})),showinfo",
             "-threads", "1", "-c:v", "rawvideo", "-pix_fmt", "rgb24", "-fps_mode", "passthrough",
             "-frames:v", str(FRAMES), "-f", "rawvideo", "-"], check=True, capture_output=True, timeout=35)
        diagnostic = result.stderr.decode()
        if "config in time_base: 1/1000" not in diagnostic:
            raise ValueError("unexpected source PTS time base")
        entries = re.findall(r"n:\s*([0-9]+) pts:\s*([0-9]+).*?s:1280x720", diagnostic)
        pts = [int(value) for _, value in entries[:FRAMES]]
        if (len(result.stdout) != FRAMES * STRIDE or len(pts) != FRAMES
                or [int(n) for n, _ in entries[:FRAMES]] != list(range(FRAMES))
                or not (0 <= pts[0] - int(float(start) * 1000) <= 34)
                or any(abs((b - a) - (1001 * stride / 30)) > 2 for a, b in zip(pts, pts[1:]))):
            raise ValueError(f"source decode is incomplete or chronology changed: {ident}")
        with (args.output / f"{ident}.rgb").open("xb") as stream:
            stream.write(result.stdout)
        views = memoryview(result.stdout)
        clip = {"id": ident, "source_start_ms": int(float(start) * 1000), "native_stride": stride,
                "rgb_sha256": sha256(views).hexdigest(),
                "frames": [{"ordinal": i, "pts_ms": pts[i], "sha256": sha256(views[i*STRIDE:(i+1)*STRIDE]).hexdigest()}
                           for i in range(FRAMES)]}
        clips.append(clip)
    result = {"schema": "violet-creator-window-source-v1", "source_sha256": SOURCE_SHA, "width": WIDTH,
              "height": HEIGHT, "checkpoints": [0, 10, 20, 30], "cases": clips}
    with (args.output / "windows.json").open("x") as stream:
        json.dump(result, stream, indent=2, sort_keys=True)
        stream.write("\n")
    print(sha256((args.output / "windows.json").read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
