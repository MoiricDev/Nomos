#!/usr/bin/env python3
"""Enforce official clip cutoffs and project question-blind X-30 media artifacts."""

import argparse
from collections import Counter
from fractions import Fraction
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import wave

X30 = Path(__file__).resolve().parents[2] / "X-30" / "media"
sys.path.insert(0, str(X30))
from media import (AUDIO_MS, WINDOW_MS, artifact, contact_sheet, digest, probe, read_frames, seal,
                   short_audio, verify, wire)


MAX_DURATION_MS = 120_000
FFPROBE = ("ffprobe", "-hide_banner", "-v", "error", "-threads", "1")


def frames(source):
    data = subprocess.check_output([
        *FFPROBE, "-protocol_whitelist", "file,pipe", "-select_streams", "V:0", "-show_streams", "-show_frames",
        "-show_entries", "stream=time_base,start_pts:frame=best_effort_timestamp", "-of", "json", str(source),
    ], timeout=90)
    result = json.loads(data)
    [stream] = result["streams"]
    values = [int(row["best_effort_timestamp"]) for row in result["frames"]]
    if not values or values[0] != stream["start_pts"] or any(a >= b for a, b in zip(values, values[1:])):
        raise ValueError("video has no strictly increasing presentation clock starting at the first frame")
    return values, Fraction(stream["time_base"])


def trim(source, destination, cut, expected_frames, full_ms):
    if cut == -1:
        return source, full_ms, {"mode": "uncut", "cut_frame": cut, "projected_end_ms": full_ms}
    positions, base = frames(source)
    if len(positions) != expected_frames or not 0 < cut < len(positions):
        raise ValueError("decoded frame roster differs from cutoff contract")
    end = (positions[cut] - positions[0]) * base
    floor_ms = int(end * 1000)
    if not 0 < floor_ms <= full_ms:
        raise ValueError("cutoff falls outside of the media clock")
    subprocess.run([
        "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-threads", "1", "-filter_threads", "1",
        "-protocol_whitelist", "file,pipe", "-i", str(source), "-map", "0:V:0", "-map", "0:a:0",
        "-vf", f"trim=end_frame={cut},setpts=PTS-STARTPTS",
        "-af", f"atrim=end={floor_ms / 1000:.3f},asetpts=PTS-STARTPTS",
        "-fps_mode", "passthrough", "-c:v", "libx264", "-threads:v", "2", "-preset", "ultrafast", "-qp", "0",
        "-c:a", "pcm_s16le", str(destination),
    ], check=True, capture_output=True, timeout=180)
    retained, _ = frames(destination)
    if len(retained) != cut:
        raise ValueError("physically trimmed clip has an unexpected frame count")
    return destination, floor_ms, {"mode": "exclusive_frame_id", "cut_frame": cut, "retained_video_frames": cut,
                                  "first_disallowed_pts": positions[cut], "first_frame_pts": positions[0],
                                  "video_time_base": str(base), "projected_end_ms": floor_ms,
                                  "trimmed_media_sha256": digest(destination)}


def project_window(source, location, start, end):
    location.mkdir(mode=0o700)
    raw = read_frames(source, start, end, location)
    selected = [min(raw, key=lambda row: abs(row[0] - (start + (end - start) * i // 8))) for i in (1, 3, 5, 7)]
    image = location / "contact.png"
    seal(image, contact_sheet([pixels for _, pixels in selected]))
    audio = []
    for index, low in enumerate(range(start, end, AUDIO_MS)):
        high = min(low + AUDIO_MS, end)
        data = short_audio(source, low, high)
        sound = location / f"speech-{index}.wav"
        with sound.open("xb") as handle, wave.open(handle, "wb") as output:
            output.setparams((1, 2, 16_000, 0, "NONE", "not compressed"))
            output.writeframes(data)
        sound.chmod(0o400)
        audio.append(artifact(sound, start_ms=low, end_ms=high, frames=len(data) // 2))
    return {"id": location.name, "start_ms": start, "end_ms": end,
            "contact": artifact(image, sample_ms=[stamp for stamp, _ in selected]), "audio": audio}


def project(row, available, evidence, scratch):
    source_id = row["source_id"]
    item, root = available[source_id]
    result = {"source_id": source_id, "cut_frame": row["cut_frame"], "status": "unavailable"}
    if item["status"] != "ready":
        return result | {"reason": f'acquisition: {item["reason"]}'}
    source = root / f"{source_id}.mp4"
    try:
        verify(source, item["sha256"])
        streams, full_ms = probe(source)
        if not 0 < full_ms <= MAX_DURATION_MS:
            raise ValueError("source duration exceeds the projected range")
        if row["cut_frame"] >= 0:
            starts = [streams["format"]["start_time"], *[s["start_time"] for s in streams["streams"]
                                                        if s["codec_type"] in ("video", "audio")]]
            if any(Fraction(start) != 0 for start in starts):
                raise ValueError("cutoff requires aligned zero-origin video and audio clocks")
        with TemporaryDirectory(dir=scratch, prefix=f"{source_id}-") as work:
            clean, duration, cut = trim(source, Path(work) / "trimmed.mkv", row["cut_frame"], row["num_frames"], full_ms)
            projected = []
            place = evidence / source_id
            place.mkdir(mode=0o700)
            for index, start in enumerate(range(0, duration, WINDOW_MS)):
                end = min(start + WINDOW_MS, duration)
                projected.append(project_window(clean, place / f"w{index:04d}", start, end))
        verify(source, item["sha256"])
        return result | {"status": "ready", "acquired_sha256": item["sha256"], "full_duration_ms": full_ms,
                         "cutoff": cut, "windows": projected,
                         "stream_codecs": [r["codec_name"] for r in streams["streams"]]}
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        detail = getattr(error, "stderr", b"") or b""
        return result | {"reason": f"{type(error).__name__}: {error} {detail.decode(errors='replace')}"[:1800]}


def sources(root, roster_sha, split):
    result = {}
    for name in (split, f"{split}-retry"):
        location = root / name
        path = location / "acquisition.json"
        if not path.is_file():
            continue
        receipt = json.loads(path.read_bytes())
        if receipt["roster_sha256"] != roster_sha:
            raise ValueError("acquisition differs from the frozen roster")
        for item in receipt["rows"]:
            source_id = item["source_id"]
            if item["split"] != split or (source_id in result and result[source_id][0]["status"] == "ready"):
                raise ValueError("incompatible overlapping acquisition receipts")
            result[source_id] = (item, location)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("roster", type=Path)
    parser.add_argument("source", type=Path)
    parser.add_argument("split", choices=("development", "held"))
    parser.add_argument("start", type=int)
    parser.add_argument("stop", type=int)
    args = parser.parse_args()
    evidence = Path(os.environ["VIOLET_X30_ARTIFACTS"])
    scratch = Path(os.environ["VIOLET_X30_SCRATCH"])
    roster_sha = digest(args.roster)
    rows = [row for row in json.loads(args.roster.read_bytes())["rows"] if row["split"] == args.split]
    if not 0 <= args.start < args.stop <= len(rows) or args.stop - args.start > 16:
        raise ValueError("enroll at most sixteen frozen sources per worker batch")
    available = sources(args.source, roster_sha, args.split)
    if set(available) != {row["source_id"] for row in rows}:
        raise ValueError("incomplete source acquisition accounting")
    rows = rows[args.start:args.stop]
    outcomes = []
    for row in rows:
        outcome = project(row, available, evidence, scratch)
        outcomes.append(outcome)
        print(row["source_id"], outcome["status"], outcome.get("reason", ""), flush=True)
    seal(evidence / "projection.json", wire({"roster_sha256": roster_sha, "split": args.split, "rows": outcomes,
                                              "ffmpeg_version": subprocess.check_output(["ffmpeg", "-version"],
                                                                                        text=True).splitlines()[0],
                                              "projector_sha256": digest(Path(__file__)),
                                              "x30_projection_sha256": digest(X30 / "media.py")}))
    print(dict(Counter(row["status"] for row in outcomes)))


if __name__ == "__main__":
    main()
