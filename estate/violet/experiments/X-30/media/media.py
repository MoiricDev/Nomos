#!/usr/bin/env python3
"""Stage a source-bound chronological video projection and inspect its window timeline."""

import argparse
from decimal import Decimal, ROUND_CEILING
from hashlib import file_digest, sha256
from html import escape
import json
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit
import wave
import zlib

EPISODES = {
    "DxL2HoqLbyA": "Veritasium · The Most Misunderstood Concept in Physics",
    "pP44EPBMb8A": "Kurzgesagt · How to Build a Dyson Sphere",
    "kYB8IZa5AuE": "3Blue1Brown · Linear Transformations and Matrices",
}
WINDOW_MS = 30_000
AUDIO_MS = 10_000
WIDTH, HEIGHT, FPS = 256, 256, 8
PIXELS = WIDTH * HEIGHT * 3
MAX_DURATION_MS = 120 * 60 * 1000
YOUTUBE_ID = re.compile(r"[A-Za-z0-9_-]{11}")
NEXTGQA_ID = re.compile(r"nextgqa-[0-9]{1,11}")


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def wire(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"),
                       allow_nan=False) + "\n").encode()


def seal(path, contents):
    with path.open("xb") as stream:
        stream.write(contents)
    path.chmod(0o400)


def read_json(path):
    return json.loads(path.read_bytes())


def verify(path, expected):
    if path.is_symlink() or not path.is_file() or digest(path) != expected:
        raise ValueError(f"input changed or unavailable: {path.name}")


def input_path(root, name):
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,120}", name):
        raise ValueError("an artifact needs a single restricted basename")
    path = root / name
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected a regular artifact: {name}")
    return path


def validate_source(document, synthetic=False, intake=False):
    if set(document) != {"id", "media", "media_sha256", "source_url", "authorization"}:
        raise ValueError("source manifest requires identity, media, hash, URL and authorization")
    episode = document["id"]
    if not isinstance(episode, str):
        raise ValueError("episode identity must be text")
    allowed = {"synthetic-x30"} if synthetic else EPISODES
    if intake:
        known_episode = YOUTUBE_ID.fullmatch(episode) or NEXTGQA_ID.fullmatch(episode)
    else:
        known_episode = episode in allowed
    if not known_episode:
        raise ValueError("unknown episode")
    if not isinstance(document["authorization"], str) or not document["authorization"].strip():
        raise ValueError("provide the source's authorization in the private manifest")
    if not synthetic:
        if not isinstance(document["source_url"], str):
            raise ValueError("provide the creator source URL")
        url = urlsplit(document["source_url"])
        if url.scheme != "https" or not url.hostname or url.username is not None:
            raise ValueError("provide the creator source URL")


def register_source(episode, media, source_url, authorization, output):
    if media.parent.resolve() != output.parent.resolve():
        raise ValueError("the source and its manifest must share a directory")
    source = input_path(media.parent, media.name)
    document = {"id": episode, "media": source.name, "media_sha256": digest(source),
                "source_url": source_url, "authorization": authorization}
    validate_source(document, intake=True)
    probe(source)
    seal(output, wire(document))


def source_manifest(path, synthetic=False, intake=False):
    document = read_json(path)
    validate_source(document, synthetic, intake)
    source = input_path(path.resolve().parent, document["media"])
    verify(source, document["media_sha256"])
    return document, source


def seconds(ms):
    return f"{ms // 1000}.{ms % 1000:03d}"


def probe(source):
    output = subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", "-protocol_whitelist", "file,pipe", str(source)],
        timeout=60,
    )
    value = json.loads(output)
    for media_type in ("video", "audio"):
        if not any(stream["codec_type"] == media_type
                   and not stream.get("disposition", {}).get("attached_pic", 0)
                   for stream in value["streams"]):
            raise ValueError(f"full episode requires a {media_type} stream")
    duration = Decimal(value["format"]["duration"]) * 1000
    end = int(duration.to_integral_value(rounding=ROUND_CEILING))
    if not 0 < end <= MAX_DURATION_MS:
        raise ValueError("invalid duration for a full episode")
    return value, end


def read_frames(source, lo, hi, scratch):
    scale = (f"fps={FPS},scale={WIDTH}:{HEIGHT}:force_original_aspect_ratio=decrease,"
             f"pad={WIDTH}:{HEIGHT}:(ow-iw)/2:(oh-ih)/2:color=black,showinfo")
    args = ["ffmpeg", "-nostdin", "-hide_banner", "-threads", "1", "-filter_threads", "1",
            "-ss", seconds(lo), "-t", seconds(hi-lo), "-protocol_whitelist", "file,pipe", "-i", str(source),
            "-map", "0:V:0", "-vf", scale, "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    with tempfile.TemporaryFile(dir=scratch) as errors:
        result = subprocess.run(args, stdout=subprocess.PIPE, stderr=errors, timeout=180)
        errors.seek(0)
        diagnostic = errors.read(256 * 1024).decode(errors="replace")
    raw = result.stdout
    if result.returncode or len(raw) % PIXELS or len(raw) // PIXELS > 1 + (hi-lo) * FPS // 1000:
        raise ValueError(f"invalid window video at {seconds(lo)}: {diagnostic[-600:]}")
    # showinfo timestamps describe the sampled output timeline after the input seek.
    positions = re.findall(r"\bn:\s*\d+\s+pts:\s*-?\d+\s+pts_time:(-?\d+(?:\.\d+)?)", diagnostic)
    frames = [
        (lo + int(Decimal(position) * 1000), raw[i*PIXELS:(i+1)*PIXELS])
        for i, position in enumerate(positions)
    ]
    if len(frames) != len(raw) // PIXELS or not frames or any(
            not lo <= stamp < hi for stamp, _ in frames):
        raise ValueError(f"decoding cannot establish a complete bounded frame projection at {seconds(lo)}")
    if any(a[0] >= b[0] for a, b in zip(frames, frames[1:])):
        raise ValueError("frame time must increase")
    return frames


def chunk(tag, payload):
    return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", zlib.crc32(tag + payload))


def contact_sheet(stills):
    width, height = WIDTH * 2, HEIGHT * 2
    data = bytearray()
    for row in range(height):
        top = 0 if row < HEIGHT else 2
        start = (row % HEIGHT) * WIDTH * 3
        end = start + WIDTH * 3
        data += b"\x00" + stills[top][start:end] + stills[top+1][start:end]
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(data)) + chunk(b"IEND", b""))


def short_audio(source, lo, hi):
    needed = (hi - lo) * 16
    result = subprocess.run(
        ["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-threads", "1",
         "-ss", seconds(lo), "-t", seconds(hi-lo), "-protocol_whitelist", "file,pipe", "-i", str(source), "-map", "0:a:0",
         "-ar", "16000", "-ac", "1", "-f", "s16le", "-"],
        capture_output=True, timeout=90, check=True,
    )
    data = result.stdout
    if len(data) % 2 or not data or len(data) > needed * 2 + 256:
        raise ValueError(f"invalid audio at {seconds(lo)}")
    return data[:needed * 2]


def artifact(path, **fields):
    return {"file": path.name, "sha256": digest(path), "bytes": path.stat().st_size, **fields}


def project_window(source, stage_dir, lo, hi):
    frames = read_frames(source, lo, hi, stage_dir)
    selected = [min(frames, key=lambda v: abs(v[0] - (lo + (hi-lo)*i//8))) for i in (1, 3, 5, 7)]
    contact = stage_dir / "contact.png"
    seal(contact, contact_sheet([row for _, row in selected]))
    video = None
    if len(frames) >= 16:
        center = min(range(len(frames) - 15),
                     key=lambda n: abs(frames[n][0] + frames[n+15][0] - lo - hi))
        clip = frames[center:center+16]
        raw = stage_dir / "clip.rgb"
        seal(raw, b"".join(frame for _, frame in clip))
        video = artifact(raw, width=WIDTH, height=HEIGHT, sample_ms=[stamp for stamp, _ in clip])
    audio = []
    for offset, start in enumerate(range(lo, hi, AUDIO_MS)):
        stop = min(start + AUDIO_MS, hi)
        path = stage_dir / f"sound-{offset}.wav"
        samples = short_audio(source, start, stop)
        with path.open("xb") as sound, wave.open(sound, "wb") as writer:
            writer.setparams((1, 2, 16_000, 0, "NONE", "not compressed"))
            writer.writeframes(samples)
        path.chmod(0o400)
        audio.append(artifact(path, start_ms=start, end_ms=stop, samples=len(samples)//2))
    return {
        "contact": artifact(contact, sample_ms=[stamp for stamp, _ in selected]),
        "clip": video,
        "audio": audio,
    }


def stage(manifest, destination, synthetic=False, intake=False, *, end_ms=None):
    doc, source = source_manifest(manifest, synthetic, intake)
    streams, source_duration = probe(source)
    if end_ms is not None and (not intake or type(end_ms) is not int or not 0 < end_ms <= source_duration):
        raise ValueError("an intake end must lie within the playable source duration")
    duration = source_duration if end_ms is None else end_ms
    destination.mkdir(mode=0o700)
    windows = []
    for index, start in enumerate(range(0, duration, WINDOW_MS)):
        end = min(start + WINDOW_MS, duration)
        name = f"w{index:04d}"
        directory = destination / name
        directory.mkdir(mode=0o700)
        try:
            projection = {"status": "ready", **project_window(source, directory, start, end)}
        except (ValueError, OSError, subprocess.SubprocessError) as error:
            projection = {"status": "unavailable", "reason": str(error)[:1400]}
        windows.append({"id": name, "start_ms": start, "end_ms": end, **projection})
        seal(directory / "projection.json", wire(windows[-1]))
    verify(source, doc["media_sha256"])
    result = {
        "episode": doc["id"], "synthetic": synthetic, "media_sha256": doc["media_sha256"],
        "source_url": doc["source_url"], "duration_ms": duration, "window_ms": WINDOW_MS,
        "audio_step_ms": AUDIO_MS, "streams": streams["streams"], "windows": windows,
        "ffmpeg_version": subprocess.check_output(["ffmpeg", "-version"], text=True).splitlines()[0],
        "pipeline_sha256": digest(Path(__file__)),
    }
    if intake:
        result["intake_only"] = True
    if end_ms is not None:
        result["source_duration_ms"] = source_duration
    seal(destination / "manifest.json", wire(result))
    return result


def read_projection(directory):
    path = directory / "manifest.json"
    data = read_json(path)
    if "source_duration_ms" in data and (
        data.get("intake_only") is not True or type(data["source_duration_ms"]) is not int
        or not 0 < data["duration_ms"] <= data["source_duration_ms"] <= MAX_DURATION_MS
    ):
        raise ValueError("projection end is outside the intake source duration")
    periods = [(i, min(i+WINDOW_MS, data["duration_ms"])) for i in range(0, data["duration_ms"], WINDOW_MS)]
    if [(w["start_ms"], w["end_ms"]) for w in data["windows"]] != periods:
        raise ValueError("projection does not cover the declared episode timeline")
    for index, row in enumerate(data["windows"]):
        name = f"w{index:04d}"
        window = directory / name
        if row["id"] != name or window.is_symlink() or read_json(window / "projection.json") != row:
            raise ValueError("chronological projection drift")
        if row["status"] == "ready":
            artifacts = [row["contact"], *row["audio"]]
            if row["clip"]:
                artifacts.append(row["clip"])
            lo, hi = periods[index]
            chunks = [(t, min(t+AUDIO_MS, hi)) for t in range(lo, hi, AUDIO_MS)]
            if [(item["start_ms"], item["end_ms"]) for item in row["audio"]] != chunks:
                raise ValueError("audio segments differ from the window timeline")
            if len(row["contact"]["sample_ms"]) != 4 or (
                    row["clip"] and len(row["clip"]["sample_ms"]) != 16):
                raise ValueError("image or movie sampling count differs")
            for item in artifacts:
                file = input_path(window, item["file"])
                verify(file, item["sha256"])
                if file.stat().st_size != item["bytes"]:
                    raise ValueError("projected file length differs")
                if any(not lo <= stamp < hi for stamp in item.get("sample_ms", [])):
                    raise ValueError("projected samples lie outside the enrolled window")
                if "samples" in item:
                    with wave.open(str(file), "rb") as sound:
                        if ((sound.getnchannels(), sound.getsampwidth(), sound.getframerate()) != (1, 2, 16_000)
                                or sound.getnframes() != item["samples"]
                                or not 0 < item["samples"] <= 16 * (item["end_ms"]-item["start_ms"])):
                            raise ValueError("audio metadata differs from the projected WAV")
    return data


def make_fixture(destination):
    destination.mkdir(mode=0o700)
    ffmpeg = ["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-threads", "1"]
    statements = [
        "The square on the left is red. The square on the right is blue.",
        "The left square has changed to green.",
    ]
    with tempfile.TemporaryDirectory(dir=destination) as work:
        scratch = Path(work)
        for index, line in enumerate(statements):
            audio = scratch / f"speech{index}.wav"
            subprocess.run(["espeak-ng", "-s", "125", "-w", str(audio), line], timeout=30, check=True)
        source = destination / "synthetic-x30.mkv"
        filters = (
            "drawbox=x=28:y=48:w=62:h=62:color=red:t=fill:enable='lt(t,30)',"
            "drawbox=x=28:y=48:w=62:h=62:color=green:t=fill:enable='gte(t,30)',"
            "drawbox=x=180:y=48:w=62:h=62:color=blue:t=fill,"
            "drawbox=x=104:y=22:w=12:h=12:color=yellow:t=fill:enable='lt(t,15)+between(t,30,32.5)',"
            "drawbox=x=130:y=22:w=12:h=12:color=yellow:t=fill:enable='between(t,15,30)+gt(t,32.5)'"
        )
        subprocess.run(
            [*ffmpeg, "-f", "lavfi", "-i", f"color=black:s=256x144:r={FPS}:d=35",
             "-i", str(scratch / "speech0.wav"), "-i", str(scratch / "speech1.wav"),
             "-vf", filters, "-filter_complex",
             "[2:a]adelay=30000:all=1[right];[1:a][right]amix=inputs=2:duration=longest,apad=whole_dur=35[a]",
             "-map", "0:v", "-map", "[a]", "-t", "35", "-c:v", "ffv1", "-c:a", "pcm_s16le",
             str(source)], timeout=90, check=True)
    source.chmod(0o400)
    seal(destination / "source.json", wire({
        "id": "synthetic-x30", "media": source.name, "media_sha256": digest(source),
        "source_url": "local:violet-x30-fixture", "authorization": "Generated by Violet from its own fixture.",
    }))


def hhmm(ms):
    seconds = ms // 1000
    return f"{seconds//60:02d}:{seconds%60:02d}"


def timeline(directory, diagnostics, output, state_path=None, control_path=None):
    projection = read_projection(directory)
    known = read_json(diagnostics) if diagnostics else {}
    events = known.get("windows", {})
    state = read_json(state_path) if state_path else {}
    checks = read_json(control_path) if control_path else {}
    verified = {row["window"]: row for row in checks.get("measurements", [])}
    if (known and (known["episode"] != projection["episode"] or
                   known["projection_sha256"] != digest(directory / "manifest.json")) or
            state and (not diagnostics or state["observations_sha256"] != digest(diagnostics)) or
            checks and checks["fixture"] != projection["media_sha256"]):
        raise ValueError("timeline inputs refer to different projections")
    scope = "Full source projection"
    name = EPISODES.get(projection["episode"], projection["episode"])
    if projection["synthetic"]:
        name = "Synthetic audiovisual qualification"
        scope = "Synthetic fixture. The public episodes use separate source manifests."
    if projection.get("intake_only"):
        scope = "Publisher-file intake demonstration. No benchmark scores."
    lines = [f"# {name}", "", f"**{scope}**", "", "Model reports remain provisional.", ""]
    for window in projection["windows"]:
        status, name = window["status"], window["id"]
        row = events.get(name, {})
        lines.extend([f"## {hhmm(window['start_ms'])}–{hhmm(window['end_ms'])}", "",
                      f"- Projection **{status}**"])
        if status == "unavailable":
            lines.append(f"- Decode detail · {escape(window['reason'])}")
        if row:
            lines.append(f'- Audio reports · {len(row["speech_segments"])}/{len(window.get("audio", []))} segments')
        for key, label in (("speech", "Speech proposal"), ("vision", "Vision proposal")):
            if row.get(key):
                clean = " ".join(row[key].splitlines())
                lines.append(f"- {label} · {escape(clean)}")
        if temporal := row.get("temporal"):
            cosine = temporal["mean_embedding_cosine"]
            if cosine is not None:
                lines.append(f"- Ordered and reversed clip embeddings · cosine {cosine:.6f}")
        if state_row := state.get("windows", {}).get(name):
            lines.append(f'- Model claims · {len(state_row["proposals"])} proposals awaiting review')
        if name in verified:
            for side, value in verified[name]["accepted_changes"].items():
                lines.append(f"- Independently verified fixture change · {side} is {value}")
        lines.append("")
    seal(output, "\n".join(lines).encode())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    command = parser.add_subparsers(dest="mode", required=True)
    fixture = command.add_parser("fixture")
    fixture.add_argument("destination", type=Path)
    register = command.add_parser("register")
    register.add_argument("episode")
    register.add_argument("media", type=Path)
    register.add_argument("source_url")
    register.add_argument("authorization")
    register.add_argument("manifest", type=Path)
    project = command.add_parser("stage")
    project.add_argument("manifest", type=Path)
    project.add_argument("destination", type=Path)
    cohort = project.add_mutually_exclusive_group()
    cohort.add_argument("--synthetic", action="store_true")
    cohort.add_argument("--intake", action="store_true")
    project.add_argument("--end-ms", type=int)
    inspect = command.add_parser("timeline")
    inspect.add_argument("directory", type=Path)
    inspect.add_argument("output", type=Path)
    inspect.add_argument("--diagnostics", type=Path)
    inspect.add_argument("--state", type=Path)
    inspect.add_argument("--control", type=Path)
    args = parser.parse_args()
    if args.mode == "fixture":
        make_fixture(args.destination)
    elif args.mode == "register":
        register_source(args.episode, args.media, args.source_url, args.authorization, args.manifest)
    elif args.mode == "stage":
        report = stage(args.manifest, args.destination, args.synthetic, args.intake, end_ms=args.end_ms)
        print(wire({"episode": report["episode"], "source_sha256": report["media_sha256"],
                    "windows_enrolled": len(report["windows"]),
                    "windows_available": sum(w["status"] == "ready" for w in report["windows"])}).decode(), end="")
    else:
        timeline(args.directory, args.diagnostics, args.output, args.state, args.control)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
