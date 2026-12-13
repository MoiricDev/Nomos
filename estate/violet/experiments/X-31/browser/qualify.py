#!/usr/bin/env python3
"""Verify the 12-second browser probe and seal its measured audio and frame receipt."""
import argparse
from array import array
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import re
from statistics import median
import sys
import wave

RATE = 16_000
PACKETS = re.compile(r"\bn:(\d+) pts:(\d+).*?\bnb_samples:(\d+)\b")


def checked_voice(directory, anchors):
    clocks = [a["unix_ms"] - a["media_ms"] for a in anchors if 1400 <= a["media_ms"] <= 10600]
    stamps = sorted(a["media_ms"] for a in anchors if 1400 <= a["media_ms"] <= 10600)
    if (len(clocks) < 15 or stamps[0] > 2000 or stamps[-1] < 10000
            or max(y-x for x, y in zip(stamps, stamps[1:])) > 1000):
        raise ValueError("insufficient browser media clock observations")
    origin = median(clocks)
    residual = max(abs(value - origin) for value in clocks)
    if residual > 75:
        raise ValueError("browser media clock was not coherent during the audio interval")
    packets = list(PACKETS.findall((directory / "audio-packets.log").read_text()))
    raw = (directory / "audio.pcm").read_bytes()
    packet_starts = []
    sample_offset = 0
    for index, (sequence, pts, count) in enumerate(packets):
        if index != int(sequence) or int(count) <= 0:
            raise ValueError("incomplete Pulse monitor packet sequence")
        packet_starts.append((int(pts), sample_offset))
        sample_offset += int(count)
    if not packet_starts or 2*sample_offset != len(raw):
        raise ValueError("logged Pulse packets differ from recorded PCM")
    start, stop = [min(range(len(packet_starts)), key=lambda i: abs(packet_starts[i][0]/16-origin-t))
                   for t in (2000, 10000)]
    left, first = packet_starts[start]
    right, after = packet_starts[stop]
    lo, hi = left/16-origin, right/16-origin
    if abs(lo-2000) > 60 or abs(hi-10000) > 60 or first >= after:
        raise ValueError("insufficient audio packet coverage")
    between = packet_starts[start:stop+1]
    drift = max(abs((b-a) - (y-x))/16 for (a, x), (b, y) in zip(between, between[1:]))
    if drift > 10:
        raise ValueError("Pulse monitor audio clock has a gap")
    data = raw[2*first:2*after]
    pcm = array("h")
    pcm.frombytes(data)
    if sys.byteorder != "little":
        pcm.byteswap()
    rms = math.sqrt(sum(value*value for value in pcm)/len(pcm))
    nonzero = sum(value != 0 for value in pcm)
    if rms < 100 or nonzero < len(pcm)//2:
        raise ValueError("the isolated Pulse monitor did not capture audible output")
    return data, {
        "estimated_media_interval_ms": [round(lo, 3), round(hi, 3)],
        "player_anchor_count": len(clocks),
        "max_player_clock_residual_ms": round(residual, 3),
        "max_adjacent_audio_timestamp_correction_ms": round(drift, 3),
        "pulse_wallclock_pts_16khz": [left, right],
        "sample_rate_hz": RATE, "sample_count": len(pcm),
        "nonzero_samples": nonzero, "rms_pcm16": round(rms, 2),
    }


def audible_playback(sample, episode):
    return (sample["id"] == episode and not sample["ad"] and sample["state"] == 1
            and sample["rate"] == 1 and sample["ready"] >= 2
            and not (sample["paused"] or sample["seeking"] or sample["muted"]))


def qualify(directory, commit):
    source = json.loads((directory / "browser-source.json").read_bytes())
    episode = source["episode"]
    terminal = source["terminal_player"]
    route = source["sink_inputs_at_end"]
    if (source["status"] != "awaiting_qualification_checks" or source["requested_end_ms"] != 12000
            or not audible_playback(terminal, episode) or terminal["media_ms"] < 12000
            or source["episode_duration_ms"] <= 12000 or not route
            or not all(row["owned_chrome_process_group"] and row["binary"] == "chrome" for row in route)):
        raise ValueError("did not observe the intended short interval through the isolated Chrome sink")
    rows = [json.loads(line) for line in (directory / "timeline.jsonl").read_text().splitlines()]
    browser_audio_anchors = [a for row in rows for a in [row["sample"], *row["anchors"]]
                             if audible_playback(a, episode)]
    interrupted = [event for row in rows for event in row["events"]
                   if 1400 <= event["media_ms"] <= 10600 and event["event"] in {
                       "pause", "waiting", "seeking", "ratechange", "error"}]
    if interrupted:
        raise ValueError("playback interrupted inside the sampled audio interval")
    frames = [frame for row in rows for frame in row["frames"]]
    observed = [f for f in frames if "file" in f]
    for frame in observed:
        path = directory / frame["file"]
        data = path.read_bytes()
        if (sha256(data).hexdigest() != frame["sha256"]
                or not data.startswith(b"\x89PNG\r\n\x1a\n")
                or data[16:24] != b"\x00\x00\x01\x00"*2
                or not 0 <= frame["observed_ms"] - frame["target"] <= 110):
            raise ValueError("rendered frame failed its digest, dimensions or media timing check")
    clip = sorted((f for f in observed if f["kind"] == "clip"), key=lambda f: f["order"])
    dates = [frame["observed_ms"] for frame in clip]
    if (len(clip) != 16 or not all(0 < b-a <= 200 for a, b in zip(dates, dates[1:]))
            or len({f["sha256"] for f in clip}) < 2):
        raise ValueError("did not observe 16 ordered rendered clip frames")
    pcm, audio = checked_voice(directory, browser_audio_anchors)
    with (directory / "qualification.wav").open("xb") as stream, wave.open(stream, "wb") as out:
        out.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        out.writeframes(pcm)
    files = ("browser-source.json", "timeline.jsonl", "audio-packets.log", "audio.pcm", "qualification.wav")
    result = {
        "status": "qualified_short_browser_observation", "whole_episode": False,
        "candidate_evaluated": False, "episode": episode, "source_url": source["source_url"],
        "git_commit": commit, "episode_duration_ms": source["episode_duration_ms"],
        "requested_observation_ms": [0, 12000], "terminal_observation_ms": terminal["media_ms"],
        "frames": frames, "audio": audio,
        "files_sha256": {name:sha256((directory / name).read_bytes()).hexdigest() for name in files},
    }
    with (directory / "qualification.json").open("x") as stream:
        json.dump(result, stream, indent=2, sort_keys=True, allow_nan=False)
        stream.write("\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("commit")
    args = parser.parse_args()
    os.umask(0o077)
    if not re.fullmatch("[0-9a-f]{40}", args.commit):
        parser.error("provide the capture harness Git commit ID")
    qualify(args.directory, args.commit)
