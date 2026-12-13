#!/usr/bin/env python3
"""Extend X-32's timed SONAR speech observation without creating visual assets."""

import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import wave

from compare import FILMS, require
from inference import inference
from media import AUDIO_MS, digest, read_json, seal, short_audio, source_manifest, wire


def observe(source_dir, start, end, scratch_root):
    source_info, source_path = source_manifest(source_dir / "source.json", intake=True)
    film = FILMS[source_info["id"]]
    require(source_info["media_sha256"] == film["media_sha256"]
            and source_info["source_url"] == film["source_url"], "unexpected source edition")
    require(0 <= start < end <= film["duration_ms"] and end - start <= 300000
            and start % AUDIO_MS == end % AUDIO_MS == 0, "invalid speech observation range")
    reports = []
    with TemporaryDirectory(dir=scratch_root, prefix="speech-") as directory:
        scratch = Path(directory)
        requests = []
        for lo in range(start, end, AUDIO_MS):
            hi = lo + AUDIO_MS
            name = f"speech-{lo:07d}"
            path = scratch / f"{name}.wav"
            samples = short_audio(source_path, lo, hi)
            with path.open("xb") as sound, wave.open(sound, "wb") as writer:
                writer.setparams((1, 2, 16_000, 0, "NONE", "not compressed"))
                writer.writeframes(samples)
            path.chmod(0o400)
            audio_pin = digest(path)
            requests.append({"id": name, "file": str(path), "sha256": audio_pin})
            reports.append({"id": name, "start_ms": lo, "end_ms": hi, "audio_sha256": audio_pin})
        encoded = inference("speech_encoder", requests, scratch / "encode")
        require(len(encoded) == len(requests) and all("vector" in row for row in encoded),
                "speech encoder did not complete the scheduled ranges")
        decoded = inference("speech_decoder", encoded, scratch / "decode")
        require([row["id"] for row in decoded] == [row["id"] for row in reports],
                "speech decoding did not complete the scheduled ranges")
        for report, row in zip(reports, decoded, strict=True):
            report["text"] = row["text"]
        receipt = {
            "schema": "violet-x32-speech-observation-v1",
            "source_id": source_info["id"],
            "media_sha256": film["media_sha256"],
            "range_ms": [start, end],
            "reports": reports,
            "encoder": read_json(scratch / "encode/receipt.json"),
            "decoder": read_json(scratch / "decode/receipt.json"),
            "ffmpeg_version": subprocess.check_output(
                ["ffmpeg", "-version"], text=True, timeout=10).splitlines()[0],
        }
        return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source_dir", type=Path)
    parser.add_argument("start_ms", type=int)
    parser.add_argument("end_ms", type=int)
    parser.add_argument("scratch", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    receipt = observe(args.source_dir, args.start_ms, args.end_ms, args.scratch)
    seal(args.output, wire(receipt))


if __name__ == "__main__":
    main()
